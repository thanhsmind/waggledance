#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Continuation {
    Resume,
    Steer,
    Handoff,
    Recover,
    Fresh,
}

impl Continuation {
    pub fn as_str(self) -> &'static str {
        match self {
            Continuation::Resume => "resume",
            Continuation::Steer => "steer",
            Continuation::Handoff => "handoff",
            Continuation::Recover => "recover",
            Continuation::Fresh => "fresh",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Facts<'a> {
    pub follow_up_of: Option<&'a str>,
    pub steer: bool,
    pub handoff: bool,
    pub profile: Option<&'a str>,
    pub previous_status: Option<&'a str>,
    pub previous_verification: Option<&'a str>,
    pub session_alive: bool,
    pub context_exhausted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub continuation: Continuation,
    pub reason: String,
}

pub fn is_reviewer(profile: Option<&str>) -> bool {
    profile.is_some_and(|p| p.to_ascii_lowercase().contains("review"))
}

fn choice(continuation: Continuation, reason: impl Into<String>) -> Choice {
    Choice {
        continuation,
        reason: reason.into(),
    }
}

pub fn choose(facts: &Facts) -> Choice {
    if is_reviewer(facts.profile) {
        return choice(
            Continuation::Fresh,
            "a reviewer profile always starts a fresh session",
        );
    }
    let Some(of) = facts.follow_up_of else {
        return choice(Continuation::Fresh, "no earlier run is named");
    };
    if facts.handoff {
        return choice(
            Continuation::Handoff,
            format!("handoff of run {of} was asked for"),
        );
    }
    if facts.steer {
        return choice(
            Continuation::Steer,
            format!("steer note for run {of}; a steer never opens a session"),
        );
    }
    if facts.context_exhausted {
        return choice(
            Continuation::Handoff,
            format!("the session of run {of} is out of context"),
        );
    }
    if facts.session_alive {
        return choice(
            Continuation::Resume,
            format!("the session of run {of} is alive"),
        );
    }
    let state = match (facts.previous_status, facts.previous_verification) {
        (Some(status), Some(verification)) => format!("{status}, {verification}"),
        (Some(status), None) => status.to_string(),
        (None, Some(verification)) => verification.to_string(),
        (None, None) => "state unknown".to_string(),
    };
    choice(
        Continuation::Recover,
        format!("the session of run {of} is gone ({state})"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base<'a>() -> Facts<'a> {
        Facts {
            follow_up_of: Some("run-1"),
            session_alive: true,
            ..Facts::default()
        }
    }

    #[test]
    fn choose_picks_the_continuation_each_fact_set_calls_for() {
        let cases: Vec<(&str, Facts, Continuation)> = vec![
            ("no earlier run", Facts::default(), Continuation::Fresh),
            (
                "no earlier run, live session ignored",
                Facts {
                    session_alive: true,
                    ..Facts::default()
                },
                Continuation::Fresh,
            ),
            ("live session", base(), Continuation::Resume),
            (
                "live session and steer",
                Facts {
                    steer: true,
                    ..base()
                },
                Continuation::Steer,
            ),
            (
                "dead session and steer",
                Facts {
                    steer: true,
                    session_alive: false,
                    ..base()
                },
                Continuation::Steer,
            ),
            (
                "dead session",
                Facts {
                    session_alive: false,
                    previous_status: Some("timeout"),
                    previous_verification: Some("unverified"),
                    ..base()
                },
                Continuation::Recover,
            ),
            (
                "handoff asked",
                Facts {
                    handoff: true,
                    ..base()
                },
                Continuation::Handoff,
            ),
            (
                "handoff beats a live session",
                Facts {
                    handoff: true,
                    session_alive: true,
                    ..base()
                },
                Continuation::Handoff,
            ),
            (
                "context exhausted",
                Facts {
                    context_exhausted: true,
                    ..base()
                },
                Continuation::Handoff,
            ),
            (
                "reviewer with a live session",
                Facts {
                    profile: Some("reviewer"),
                    ..base()
                },
                Continuation::Fresh,
            ),
            (
                "review profile asked for a handoff",
                Facts {
                    profile: Some("Code-Review"),
                    handoff: true,
                    ..base()
                },
                Continuation::Fresh,
            ),
            (
                "reviewer steer",
                Facts {
                    profile: Some("review"),
                    steer: true,
                    ..base()
                },
                Continuation::Fresh,
            ),
            (
                "worker profile",
                Facts {
                    profile: Some("worker"),
                    ..base()
                },
                Continuation::Resume,
            ),
        ];
        for (name, facts, want) in cases {
            assert_eq!(choose(&facts).continuation, want, "{name}");
        }
    }

    #[test]
    fn every_choice_carries_a_reason() {
        let facts = [
            Facts::default(),
            base(),
            Facts {
                session_alive: false,
                ..base()
            },
            Facts {
                handoff: true,
                ..base()
            },
        ];
        for f in &facts {
            assert!(!choose(f).reason.is_empty(), "{f:?}");
        }
        let gone = choose(&Facts {
            session_alive: false,
            previous_status: Some("timeout"),
            previous_verification: Some("unverified"),
            ..base()
        });
        assert!(gone.reason.contains("run-1"), "{}", gone.reason);
        assert!(
            gone.reason.contains("timeout, unverified"),
            "{}",
            gone.reason
        );
    }

    #[test]
    fn an_interrupted_run_whose_session_lives_resumes() {
        for status in ["timeout", "blocked", "working", "lost"] {
            let got = choose(&Facts {
                previous_status: Some(status),
                previous_verification: Some("unverified"),
                ..base()
            });
            assert_eq!(got.continuation, Continuation::Resume, "{status}");
        }
    }

    #[test]
    fn a_steer_into_a_live_pane_mid_task_is_a_steer() {
        let got = choose(&Facts {
            steer: true,
            previous_status: Some("working"),
            ..base()
        });
        assert_eq!(got.continuation, Continuation::Steer);
        assert!(got.reason.contains("run-1"), "{}", got.reason);
    }

    #[test]
    fn a_dead_session_with_unfinished_criteria_recovers_or_hands_off() {
        for (status, verification) in [
            ("timeout", "unverified"),
            ("lost", "unverified"),
            ("done", "rejected"),
            ("done", "unverified"),
        ] {
            let dead = Facts {
                session_alive: false,
                previous_status: Some(status),
                previous_verification: Some(verification),
                ..base()
            };
            assert_eq!(
                choose(&dead).continuation,
                Continuation::Recover,
                "{status} {verification}"
            );
            let exhausted = Facts {
                context_exhausted: true,
                ..dead.clone()
            };
            assert_eq!(
                choose(&exhausted).continuation,
                Continuation::Handoff,
                "{status} {verification}"
            );
            let asked = Facts {
                handoff: true,
                ..dead
            };
            assert_eq!(
                choose(&asked).continuation,
                Continuation::Handoff,
                "{status} {verification}"
            );
        }
    }

    #[test]
    fn a_reviewer_with_a_live_session_is_always_fresh() {
        for profile in ["reviewer", "REVIEW", "bee-reviewer", "code-review"] {
            for facts in [
                base(),
                Facts {
                    steer: true,
                    ..base()
                },
                Facts {
                    handoff: true,
                    ..base()
                },
                Facts {
                    context_exhausted: true,
                    ..base()
                },
            ] {
                let got = choose(&Facts {
                    profile: Some(profile),
                    ..facts
                });
                assert_eq!(got.continuation, Continuation::Fresh, "{profile}");
            }
        }
    }
}
