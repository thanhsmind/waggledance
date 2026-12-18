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
}
