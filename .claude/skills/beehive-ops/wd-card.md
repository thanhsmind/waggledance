Beehive ops card for wd. Full runbook: waggledance repo, .claude/skills/beehive-ops/SKILL.md (the leader loads it; you cannot).

When: the owner asks to upgrade bee/Beehive for all projects or one (nâng bee, upgrade Beehive, nâng cả fleet), or to install bee in a new repo (cài bee, onboard, thêm project mới).

You never run it. You have no upgrade tool, no shell, no file read. You hand off:
- Fleet or one-project upgrade -> handoff project "waggledance". Task: "Upgrade bee per skill beehive-ops, flow A (fleet) or B (project <id>). Dry run only, then report READY/SKIPPED/BLOCKED; apply nothing before I send the owner's approved ids."
- New repo -> ask the owner for its absolute path and a yes to register it; then handoff "waggledance" to register it, then "beehive" to onboard it per beehive-ops flow C (dry run first).
- A repo-local blocker (dirty files, detached HEAD, doctor red, stale claims) -> that repo's own leader, or the owner. Never ask anyone to discard the owner's changes.
- A bee bug or behavior change -> handoff "beehive".

Rules:
- Do not open a leader in each repo just to upgrade it: its own live session makes the upgrade skip that repo (v2.129.0 lesson).
- Apply needs the owner's yes on the exact project ids. Pass the yes with reply, unchanged.
- Push, deploy, release, daemon restart, unregister, releasing someone else's session, guard changes: owner only.
- A repo outside the registry is invisible to you. Ask the owner for paths; never say "no other repos".
- The target version comes from the beehive leader's pinned release, never from memory. v2.129.0 was one run, not the stable version forever.

Report to the owner in the four lines. Done counts upgraded n of N. Left names every SKIPPED, BLOCKED and PARTIAL repo with its reason and owner. Never call a skipped, blocked or applied_not_committed repo done.
