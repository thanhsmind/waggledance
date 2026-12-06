# beehive-ops-skill — plan

Lane small, docs only, one slice. No code changes; the skill and the wd card
are new files, and nothing runs an upgrade or an onboard.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | wd's tools have no upgrade tool and no shell | read | integrations/wd/src/tools/index.ts:65 | `name: "projects",` … `...createChildrenTools(deps.children),` |
| 2 | A wd memory body is capped at 8192 bytes | read | integrations/wd/src/memory.ts:7 | `export const MAX_BODY = 8192;` |
| 3 | A live bee session skips the project | read | crates/waggledance-core/src/bee_upgrade.rs:202 | `return skipped("live bee session");` |
| 4 | The installed binary's upgrade help has no timeout flag | ran | waggledance bee upgrade --help | `--apply`, `--project <PROJECT>`, `--skillstation`, `--json` |

## Cell summary

- **bos-1 (docs)**: write `.claude/skills/beehive-ops/SKILL.md` (the leader's runbook) and `.claude/skills/beehive-ops/wd-card.md` (wd's memory card, under wd's memory limits). Proof: frontmatter parses, every referenced path exists, and the card saves and reads back through `Memory.save` in a temp home. A second, read-only worker checks the skill's claims against the cited sources.

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| bos-1 | Write the beehive-ops skill and the wd memory card | .claude/skills/beehive-ops/SKILL.md, .claude/skills/beehive-ops/wd-card.md | — | the leader can load beehive-ops; wd can save and read the card | frontmatter, pointers, Memory.save |
| bos-2 | Check the skill and card against code and live help | — | bos-1 | — | herded read-only guard review |

```json
[
  {
    "id": "bos-1",
    "feature": "beehive-ops-skill",
    "title": "Write the beehive-ops skill and the wd memory card",
    "lane": "small",
    "role": "docs",
    "status": "open",
    "deps": [],
    "decisions": ["D1", "D2", "D3", "D4"],
    "files": [".claude/skills/beehive-ops/SKILL.md", ".claude/skills/beehive-ops/wd-card.md"],
    "read_first": ["docs/history/beehive-ops-skill/CONTEXT.md", "docs/knowledge/work/bee-bulk-upgrade/bulk-upgrade.md", "docs/knowledge/patterns/wd-pi-durable-runtime.md"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Write the leader runbook and the wd card per CONTEXT.md D1-D4: flows A/B/C, preflight, live-session rule, verified commands, owner-only actions, report template, v2.129.0 lessons. The card stays under wd's memory limits and names no secret.",
    "verify": "frontmatter parses; every referenced path exists; the card saves and reads back through Memory.save in a temp home",
    "must_haves": {
      "why": "wd must know when to hand bee upgrades and onboarding off and what it must never do, and it reads only its memory.",
      "out_of_scope": ["running an upgrade or onboard", "registering a project", "a wd prompt or loader change", "guard changes"],
      "truths": [
        "the skill names which flow fits which ask and who runs it",
        "every command it names appears in that command's --help today",
        "a skipped, blocked or applied_not_committed repo is never reported as done",
        "the card saves through wd's Memory.save and names no version as stable forever"
      ],
      "artifacts": [
        {"path": ".claude/skills/beehive-ops/SKILL.md", "substantive": "leader runbook"},
        {"path": ".claude/skills/beehive-ops/wd-card.md", "substantive": "wd memory card"}
      ],
      "key_links": ["wd-card.md points at SKILL.md; SKILL.md cites bulk-upgrade.md for the skip order"]
    }
  },
  {
    "id": "bos-2",
    "feature": "beehive-ops-skill",
    "title": "Check the beehive-ops skill and wd card against code and live help",
    "lane": "small",
    "role": "test",
    "status": "open",
    "deps": ["bos-1"],
    "decisions": ["D1", "D2", "D3", "D4"],
    "files": [".claude/skills/beehive-ops/SKILL.md", ".claude/skills/beehive-ops/wd-card.md"],
    "read_first": [".claude/skills/beehive-ops/SKILL.md", ".claude/skills/beehive-ops/wd-card.md"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Read-only parity and pointer check of SKILL.md and wd-card.md against bee_upgrade.rs, bee.rs, the wd tools and live --help output; report P1/P2/P3.",
    "verify": "herded guard review of the frozen head",
    "must_haves": {
      "why": "a skill that names a command or reason the code lacks misleads every later run",
      "out_of_scope": ["editing the skill", "running any upgrade or onboard"],
      "truths": ["every command, flag, path, skip reason, outcome and tool named in the skill exists"],
      "artifacts": [],
      "key_links": ["checks bos-1's two files"]
    }
  }
]
```
