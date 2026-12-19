use anyhow::{Context, Result};
use std::io::Read;
use std::path::Path;

use waggledance_core::domain::{reply_event_id, ReplyEvent, ReplyKind};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::Engine;

const RECIPIENT: &str = "wd";
const ROUTE_RECIPIENT: &str = "route";
const ROUTE_TEXT_LIMIT: usize = 4000;
const LEADER_KINDS: [&str; 4] = ["result", "question", "progress", "error"];
const ROUTE_KINDS: [&str; 2] = ["question", "result"];
const DONE_PARTS: [&str; 4] = ["Done", "Proof", "Left", "Where"];

#[derive(Debug)]
enum MailOutcome {
    Wd(i64),
    Route { event_id: String, accepted: bool },
}

#[cfg(test)]
impl MailOutcome {
    fn seq(self) -> i64 {
        match self {
            MailOutcome::Wd(seq) => seq,
            MailOutcome::Route { .. } => panic!("expected wd seq"),
        }
    }
}

pub fn run(action: crate::cli::MailAction) -> Result<()> {
    match action {
        crate::cli::MailAction::Send {
            to,
            corr,
            kind,
            body_file,
        } => {
            let body = read_body(body_file.as_deref())?;
            let engine = crate::runtime::build_engine()?;
            match send(&engine, &to, &corr, &kind, &body, &now_rfc3339())? {
                Ok(MailOutcome::Wd(seq)) => {
                    println!("{}", serde_json::json!({ "seq": seq }));
                    Ok(())
                }
                Ok(MailOutcome::Route { event_id, accepted }) => {
                    println!(
                        "{}",
                        serde_json::json!({ "event_id": event_id, "accepted": accepted })
                    );
                    Ok(())
                }
                Err(problems) => {
                    for problem in problems {
                        eprintln!("error: {problem}");
                    }
                    std::process::exit(2);
                }
            }
        }
    }
}

fn read_body(file: Option<&Path>) -> Result<String> {
    match file {
        Some(path) => {
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
        }
        None => {
            let mut body = String::new();
            std::io::stdin()
                .read_to_string(&mut body)
                .context("reading the body from stdin")?;
            Ok(body)
        }
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((idx, _)) => text[..idx].to_string(),
        None => text.to_string(),
    }
}

fn send(
    engine: &Engine,
    to: &str,
    corr: &str,
    kind: &str,
    body: &str,
    now: &str,
) -> Result<Result<MailOutcome, Vec<String>>> {
    let mut problems = Vec::new();
    if to == ROUTE_RECIPIENT {
        if !ROUTE_KINDS.contains(&kind) {
            problems.push(format!(
                "kind `{kind}` is not accepted for --to route; accepted kinds: {}",
                ROUTE_KINDS.join(", ")
            ));
        }
        let run = engine.get_run(corr)?;
        let route_id = match run.as_ref() {
            Some(_) => engine.run_reply_route(corr)?,
            None => None,
        };
        if route_id.is_none() {
            problems.push(format!("run {corr} has no reply route"));
        }
        if body.trim().is_empty() {
            problems.push("the body is empty".to_string());
        } else if kind == "result" {
            let missing = missing_parts(body);
            if !missing.is_empty() {
                problems.push(format!(
                    "the result body is missing the done-report parts: {}",
                    missing.join(", ")
                ));
            }
        }
        return match (run, route_id) {
            (Some(run), Some(route_id)) if problems.is_empty() => {
                let (reply_kind, status, discriminator) = match kind {
                    "question" => (ReplyKind::NeedsInput, "working", Some(body)),
                    _ => (ReplyKind::Completed, "done", None),
                };
                let event_id = reply_event_id(corr, reply_kind, discriminator);
                let event = ReplyEvent {
                    event_id: event_id.clone(),
                    route_id,
                    project_id: run.project_id,
                    run_id: corr.to_string(),
                    kind: reply_kind,
                    status: status.to_string(),
                    text: truncate_chars(body, ROUTE_TEXT_LIMIT),
                    created_at: now.to_string(),
                };
                let accepted = engine.accept_reply_event(&event, now)?;
                engine.touch_run_signal(corr, now)?;
                Ok(Ok(MailOutcome::Route { event_id, accepted }))
            }
            _ => Ok(Err(problems)),
        };
    }

    if to != RECIPIENT {
        problems.push(format!(
            "recipient `{to}` is not accepted; accepted recipients: {RECIPIENT}, {ROUTE_RECIPIENT}"
        ));
    }
    if !LEADER_KINDS.contains(&kind) {
        problems.push(format!(
            "kind `{kind}` is not one a leader may send; accepted kinds: {}",
            LEADER_KINDS.join(", ")
        ));
    }
    let project = engine.project_for_corr(corr)?;
    if project.is_none() {
        problems.push(format!("no run found for corr `{corr}`"));
    }
    if body.trim().is_empty() {
        problems.push("the body is empty".to_string());
    } else if kind == "result" {
        let missing = missing_parts(body);
        if !missing.is_empty() {
            problems.push(format!(
                "the result body is missing the done-report parts: {}",
                missing.join(", ")
            ));
        }
    }
    match project {
        Some(project) if problems.is_empty() => {
            let seq = engine.insert_inbox_message(RECIPIENT, corr, &project, kind, body, now)?;
            engine.mark_task_mail(corr, now)?;
            engine.touch_run_signal(corr, now)?;
            if kind == "result" {
                let mut leaders: Vec<String> = engine
                    .get_task(corr)?
                    .and_then(|t| t.leader_id)
                    .into_iter()
                    .collect();
                for record in engine.runs_for_corr(corr)? {
                    let open =
                        matches!(record.run.status.as_str(), "queued" | "working" | "blocked");
                    let started = record.run.pane_id.strip_prefix("paseo:");
                    if let (true, Some(id)) = (open, started) {
                        if id != "pending" && !leaders.iter().any(|l| l == id) {
                            leaders.push(id.to_string());
                        }
                    }
                }
                let family: Vec<String> = engine
                    .runs_for_corr(corr)?
                    .into_iter()
                    .map(|r| r.run.id)
                    .collect();
                let mut waiting: Vec<String> = Vec::new();
                for other in engine.list_open_runs()? {
                    if family.contains(&other.run.id)
                        || !matches!(other.run.status.as_str(), "working" | "blocked")
                    {
                        continue;
                    }
                    let Some(id) = other.run.pane_id.strip_prefix("paseo:") else {
                        continue;
                    };
                    let mut corrs = vec![other.run.id.as_str()];
                    if let Some(request) = other.request_id.as_deref() {
                        corrs.push(request);
                        if let Some((head, _)) = request.split_once(':') {
                            corrs.push(head);
                        }
                    }
                    let reported = corrs.into_iter().try_fold(false, |seen, c| {
                        Ok::<_, anyhow::Error>(
                            seen || engine.result_mail_since(c, &other.run.created_at)?,
                        )
                    })?;
                    if !reported {
                        waiting.push(id.to_string());
                    }
                }
                for leader in leaders {
                    if !waiting.contains(&leader) {
                        engine.release_hold(&leader)?;
                    }
                }
            }
            Ok(Ok(MailOutcome::Wd(seq)))
        }
        _ => Ok(Err(problems)),
    }
}

fn part_header(line: &str) -> Option<(usize, &str)> {
    let heading = line.trim_start().starts_with('#');
    let stripped = line.trim_start_matches([' ', '\t', '#', '-', '*']);
    DONE_PARTS.iter().enumerate().find_map(|(i, word)| {
        let head = stripped.get(..word.len())?;
        if !head.eq_ignore_ascii_case(word) {
            return None;
        }
        let rest = &stripped[word.len()..];
        match rest.strip_prefix(':') {
            Some(inline) => Some((i, inline)),
            None if heading && rest.trim().is_empty() => Some((i, "")),
            None => None,
        }
    })
}

fn missing_parts(body: &str) -> Vec<&'static str> {
    let mut filled = [false; DONE_PARTS.len()];
    let mut current: Option<usize> = None;
    for line in body.lines() {
        match part_header(line) {
            Some((i, inline)) => {
                current = Some(i);
                filled[i] |= !inline.trim().is_empty();
            }
            None => {
                if let Some(i) = current {
                    filled[i] |= !line.trim().is_empty();
                }
            }
        }
    }
    DONE_PARTS
        .iter()
        .zip(filled)
        .filter(|(_, ok)| !ok)
        .map(|(word, _)| *word)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::domain::{Project, Run};
    use waggledance_core::{Config, SqliteStore};

    const NOW: &str = "2026-10-22T10:00:00Z";
    const FULL: &str =
        "Done: shipped the fix\nProof: cargo test green\nLeft: nothing\nWhere: commit abc123\n";

    fn engine() -> Engine {
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        for id in ["proj-1", "proj-2"] {
            engine
                .store
                .upsert_project(&Project {
                    id: id.into(),
                    name: id.into(),
                    root_path: std::env::temp_dir().join(id),
                    created_at: NOW.into(),
                    last_seen_at: NOW.into(),
                    orchestration_enabled: true,
                })
                .unwrap();
        }
        engine
    }

    fn run_at(engine: &Engine, id: &str, project: &str, request_id: &str, at: &str) {
        let run = Run {
            id: id.into(),
            project_id: project.into(),
            pane_id: "paseo:leader".into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: String::new(),
            status: "working".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        engine
            .insert_run_with_request(&run, None, Some(request_id), Some("openclaw:wd"))
            .unwrap();
    }

    fn refused<T: std::fmt::Debug>(out: Result<Result<T, Vec<String>>>) -> String {
        out.unwrap().expect_err("mail should be refused").join("\n")
    }

    #[test]
    fn a_valid_result_inserts_one_row_and_returns_its_seq() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        let seq = send(&e, "wd", "c-7", "result", FULL, NOW)
            .unwrap()
            .unwrap()
            .seq();
        let msg = e.next_inbox_message("wd").unwrap().unwrap();
        assert_eq!(msg.seq, seq);
        assert_eq!(msg.project_id, "proj-1");
        assert_eq!(msg.kind, "result");
        assert_eq!(msg.corr, "c-7");
        assert_eq!(msg.body, FULL);
    }

    #[test]
    fn every_accepted_mail_stamps_the_tasks_last_mail_and_a_refused_one_does_not() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        e.insert_task("c-7", "proj-1", "2026-10-22T09:00:00Z")
            .unwrap();
        refused(send(&e, "wd", "c-7", "result", "Done: x\n", NOW));
        assert_eq!(e.get_task("c-7").unwrap().unwrap().last_mail_at, None);

        for (kind, at) in [
            ("question", "2026-10-22T10:01:00Z"),
            ("progress", "2026-10-22T10:02:00Z"),
            ("error", "2026-10-22T10:03:00Z"),
            ("result", "2026-10-22T10:04:00Z"),
        ] {
            send(&e, "wd", "c-7", kind, FULL, at)
                .unwrap()
                .unwrap()
                .seq();
            let t = e.get_task("c-7").unwrap().unwrap();
            assert_eq!(t.last_mail_at.as_deref(), Some(at), "{kind}");
            assert_eq!(t.changed_at, at, "{kind}");
        }
    }

    fn run_in(engine: &Engine, id: &str, pane: &str, status: &str, request_id: &str) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: pane.into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: String::new(),
            status: status.into(),
            created_at: NOW.into(),
            updated_at: NOW.into(),
        };
        engine
            .insert_run_with_request(&run, None, Some(request_id), None)
            .unwrap();
    }

    #[test]
    fn a_result_mail_releases_the_hold_of_open_run_leaders_of_a_corr_without_a_task_row() {
        let e = engine();
        run_in(&e, "r-old", "paseo:lead-old", "working", "c-9");
        run_in(&e, "r-blocked", "paseo:lead-blocked", "blocked", "c-9:b");
        run_in(&e, "r-done", "paseo:lead-done", "done", "c-9:d");
        run_in(&e, "r-pending", "paseo:pending", "queued", "c-9:p");
        for leader in ["lead-old", "lead-blocked", "lead-done", "lead-x", "pending"] {
            e.set_hold(leader, "waiting", Some(30), NOW).unwrap();
        }
        send(&e, "wd", "c-9", "progress", FULL, NOW)
            .unwrap()
            .unwrap()
            .seq();
        for leader in ["lead-old", "lead-blocked", "lead-done", "lead-x"] {
            assert!(e.live_hold(leader, NOW).unwrap().is_some(), "{leader}");
        }
        send(&e, "wd", "c-9", "result", FULL, NOW)
            .unwrap()
            .unwrap()
            .seq();
        assert!(e.live_hold("lead-old", NOW).unwrap().is_none());
        assert!(e.live_hold("lead-blocked", NOW).unwrap().is_none());
        assert!(e.live_hold("lead-done", NOW).unwrap().is_some());
        assert!(e.live_hold("lead-x", NOW).unwrap().is_some());
        assert!(e.live_hold("pending", NOW).unwrap().is_some());
    }

    #[test]
    fn a_result_mail_clears_the_hold_of_the_tasks_leader_and_other_kinds_do_not() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        e.insert_task("c-7", "proj-1", NOW).unwrap();
        e.mark_task_delivered("c-7", "lead-1", NOW).unwrap();
        e.set_hold("lead-1", "waiting", Some(30), NOW).unwrap();
        e.set_hold("lead-2", "other", Some(30), NOW).unwrap();
        send(&e, "wd", "c-7", "progress", FULL, NOW)
            .unwrap()
            .unwrap()
            .seq();
        assert!(e.live_hold("lead-1", NOW).unwrap().is_some());
        send(&e, "wd", "c-7", "result", FULL, NOW)
            .unwrap()
            .unwrap()
            .seq();
        assert!(e.live_hold("lead-1", NOW).unwrap().is_none());
        assert!(e.live_hold("lead-2", NOW).unwrap().is_some());
    }

    #[test]
    fn a_result_missing_proof_and_where_names_both_and_writes_nothing() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        let why = refused(send(
            &e,
            "wd",
            "c-7",
            "result",
            "Done: x\nLeft: none\n",
            NOW,
        ));
        assert!(why.contains("Proof") && why.contains("Where"), "{why}");
        assert!(!why.contains("Done,") && !why.contains("Left"), "{why}");
        assert!(e.next_inbox_message("wd").unwrap().is_none());
    }

    #[test]
    fn a_part_header_with_nothing_under_it_counts_as_missing() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        let body = "## Done\n- shipped\n## Proof\n\n## Left\nnone\n## Where\nmain\n";
        let why = refused(send(&e, "wd", "c-7", "result", body, NOW));
        assert!(why.contains("Proof") && !why.contains("Where"), "{why}");
    }

    #[test]
    fn markdown_headings_and_bullets_satisfy_the_grammar() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        let body = "# done\nshipped\n  - PROOF: tests green\n* left: none\n### Where\ncommit abc\n";
        assert!(send(&e, "wd", "c-7", "result", body, NOW).unwrap().is_ok());
    }

    #[test]
    fn an_unknown_kind_names_the_accepted_kinds() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        let why = refused(send(&e, "wd", "c-7", "board", "hi", NOW));
        assert!(why.contains("result, question, progress, error"), "{why}");
        assert!(e.next_inbox_message("wd").unwrap().is_none());
    }

    #[test]
    fn an_unknown_corr_is_named() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", NOW);
        let why = refused(send(&e, "wd", "c-8", "question", "which db?", NOW));
        assert!(why.contains("`c-8`"), "{why}");
        assert!(e.next_inbox_message("wd").unwrap().is_none());
    }

    #[test]
    fn a_recipient_other_than_wd_is_refused_with_every_other_problem() {
        let e = engine();
        let why = refused(send(&e, "bob", "c-9", "nope", "x", NOW));
        assert!(
            why.contains("`bob`") && why.contains("`nope`") && why.contains("`c-9`"),
            "{why}"
        );
    }

    #[test]
    fn the_corr_resolves_through_the_newest_run_sharing_its_prefix() {
        let e = engine();
        run_at(&e, "r1", "proj-1", "c-7", "2026-10-22T09:00:00Z");
        run_at(&e, "r2", "proj-2", "c-7:redo", "2026-10-22T09:30:00Z");
        run_at(&e, "r3", "proj-1", "c-77", "2026-10-22T09:45:00Z");
        send(&e, "wd", "c-7", "progress", "half way", NOW)
            .unwrap()
            .unwrap()
            .seq();
        assert_eq!(
            e.next_inbox_message("wd").unwrap().unwrap().project_id,
            "proj-2"
        );
    }

    #[test]
    fn route_mail_on_unrouted_run_is_refused() {
        let e = engine();
        run_at(&e, "r-plain", "proj-1", "c-plain", NOW);
        let why = refused(send(&e, "route", "r-plain", "question", "which db?", NOW));
        assert!(why.contains("run r-plain has no reply route"), "{why}");
        let why_missing = refused(send(&e, "route", "r-missing", "question", "hi", NOW));
        assert!(
            why_missing.contains("run r-missing has no reply route"),
            "{why_missing}"
        );
    }

    #[test]
    fn route_mail_question_and_result_accept_events_and_replay_is_false() {
        let e = engine();
        run_at(&e, "r-routed", "proj-1", "c-routed", NOW);
        let route_a = waggledance_core::domain::RouteId::parse("dot-a").unwrap();
        assert!(e.set_run_reply_route("r-routed", &route_a).unwrap());

        let q = send(&e, "route", "r-routed", "question", "which port?", NOW)
            .unwrap()
            .unwrap();
        match q {
            MailOutcome::Route { event_id, accepted } => {
                assert!(event_id.starts_with("r-routed:needs_input:"));
                assert!(accepted);
            }
            MailOutcome::Wd(_) => panic!("expected route outcome"),
        }

        let r1 = send(&e, "route", "r-routed", "result", FULL, NOW)
            .unwrap()
            .unwrap();
        match r1 {
            MailOutcome::Route { event_id, accepted } => {
                assert_eq!(event_id, "r-routed:completed");
                assert!(accepted);
            }
            MailOutcome::Wd(_) => panic!("expected route outcome"),
        }

        let r2 = send(&e, "route", "r-routed", "result", FULL, NOW)
            .unwrap()
            .unwrap();
        match r2 {
            MailOutcome::Route { event_id, accepted } => {
                assert_eq!(event_id, "r-routed:completed");
                assert!(!accepted);
            }
            MailOutcome::Wd(_) => panic!("expected route outcome"),
        }

        let events = e.reply_events_for_run("r-routed").unwrap();
        assert_eq!(events.len(), 2);
        let needs_input = events
            .iter()
            .find(|ev| ev.event.kind == ReplyKind::NeedsInput)
            .unwrap();
        assert_eq!(needs_input.event.status, "working");
        let completed = events
            .iter()
            .find(|ev| ev.event.kind == ReplyKind::Completed)
            .unwrap();
        assert_eq!(completed.event.status, "done");
    }

    fn insert_run(engine: &Engine, id: &str, corr: Option<&str>, caller: Option<&str>) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:leader".into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: String::new(),
            status: "working".into(),
            created_at: NOW.into(),
            updated_at: NOW.into(),
        };
        engine
            .insert_run_with_request(&run, None, corr, caller)
            .unwrap();
    }

    #[test]
    fn route_mail_from_dot_a_and_dot_b_runs_stays_on_each_runs_route() {
        let e = engine();
        for (run_id, route) in [("r-dot-a", "dot-a"), ("r-dot-b", "dot-b")] {
            insert_run(&e, run_id, None, None);
            let route = waggledance_core::domain::RouteId::parse(route).unwrap();
            assert!(e.set_run_reply_route(run_id, &route).unwrap());
        }
        for run_id in ["r-dot-a", "r-dot-b"] {
            send(&e, "route", run_id, "question", "which port?", NOW)
                .unwrap()
                .unwrap();
            send(&e, "route", run_id, "result", FULL, NOW)
                .unwrap()
                .unwrap();
        }

        for (run_id, own) in [("r-dot-a", "dot-a"), ("r-dot-b", "dot-b")] {
            let events = e.reply_events_for_run(run_id).unwrap();
            assert_eq!(events.len(), 2, "{run_id}: {events:?}");
            assert!(
                events
                    .iter()
                    .all(|ev| ev.event.route_id == own && ev.event.run_id == run_id),
                "{run_id}: {events:?}"
            );
        }
        assert_eq!(e.reply_delivery_counts().unwrap(), (4, 0, 0, 0));
        assert!(e.next_inbox_message("wd").unwrap().is_none());
    }

    #[test]
    fn mail_on_telegram_board_paseo_caller_and_tokenless_runs_yields_no_reply_events() {
        use waggledance_core::domain::TaskOrigin;
        let e = engine();
        run_at(&e, "r-tg", "proj-1", "t-tg", NOW);
        e.insert_task_with_origin("t-tg", "proj-1", NOW, Some(TaskOrigin::Telegram))
            .unwrap();
        run_at(&e, "r-board", "proj-1", "t-board", NOW);
        e.insert_task_with_origin("t-board", "proj-1", NOW, Some(TaskOrigin::Board))
            .unwrap();
        insert_run(&e, "r-paseo", Some("req-paseo"), Some("agent-7"));
        insert_run(&e, "r-cron", None, None);

        for corr in ["t-tg", "t-board"] {
            send(&e, "wd", corr, "question", "which db?", NOW)
                .unwrap()
                .unwrap()
                .seq();
            send(&e, "wd", corr, "result", FULL, NOW)
                .unwrap()
                .unwrap()
                .seq();
        }
        for run_id in ["r-tg", "r-board", "r-paseo", "r-cron"] {
            for (kind, body) in [("question", "which db?"), ("result", FULL)] {
                let why = refused(send(&e, "route", run_id, kind, body, NOW));
                assert!(
                    why.contains(&format!("run {run_id} has no reply route")),
                    "{run_id}: {why}"
                );
            }
            assert!(
                e.reply_events_for_run(run_id).unwrap().is_empty(),
                "{run_id}"
            );
        }
        assert_eq!(e.reply_delivery_counts().unwrap(), (0, 0, 0, 0));
        let mut wd_mail = 0;
        while let Some(msg) = e.next_inbox_message("wd").unwrap() {
            e.ack_inbox_message(msg.seq, NOW).unwrap();
            wd_mail += 1;
        }
        assert_eq!(wd_mail, 4);
    }
}
