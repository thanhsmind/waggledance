# Knowledge upkeep 2026-12-09 — Plan

**Lane:** small (docs-only)
**Context:** CONTEXT.md D1–D3

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | The board drops a blocked run only when an open permission row holds its corr | read | crates/waggledance/src/board.rs:250 | `.filter(\|(_, corr)\| !permissions.iter().any(\|p\| p.corr == *corr))` |
| 2 | The file store is dropped by migration 14, not the last migration | read | crates/waggledance-core/src/repository.rs:1440 | `(14, migration_14_drop_file_store),` |
| 3 | The batched legacy purge is gone from the code | ran | git log -S reclaim_legacy_index | `c26c1ea Remove the central file store from the core crate and drop its tables` |
| 4 | Only owner-only items carry an owner `Anh cần làm` paragraph | read | docs/history/wd-self-triage/CONTEXT.md:40 | `paragraph is written only for a D2 item` |
| 5 | blm-1 broke two whole-shell and one shell-prefix assertion | read | .bee/cells/archive/board-live-morph/blm-1.json:30 | `fixed two whole-shell literal assertions and one shell-prefix substring` |

## Cells

```json
[
  {
    "id": "kup-3",
    "title": "Correct five knowledge concepts that drifted from their sources",
    "feature": "knowledge-upkeep-2026-12-09",
    "lane": "small",
    "role": "docs",
    "slice": 1,
    "files": [
      "docs/knowledge/patterns/supervisor-board.md",
      "docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md",
      "docs/knowledge/patterns/a-private-index-commit-leaves-the-shared-one-lying.md",
      "docs/knowledge/patterns/assertions-that-pin-literal-adjacency.md",
      "docs/knowledge/patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Revise in place, grounded only in each concept's own bee.sources and bee.anchors as cited by the 2026-12-09 upkeep readers: supervisor-board drops the unsourced timing and widens the blocked-run row to board.rs:250; owner-briefs states the wd-self-triage D3 rule, gains sources and a Read when line, cuts the missing checker and the unsourced lint anecdote; private-index repoints its source at docs/history/term-workspace-unify/plan.md, names git reset -q -- <paths> as the refresh, cuts unsourced numbers and the heredoc claim; literal-adjacency splits the three assertions as blm-1 records them and marks the unreproducible corpus count; fts5-delete names migration 14, cuts the removed batched purge and the unsourced rejected alternative.",
    "verify": ".bee/bin/bee knowledge check --strict && .bee/bin/bee knowledge index --check",
    "deps": [],
    "decisions": [],
    "read_first": [],
    "must_haves": {
      "truths": [
        "Every changed claim in the five concepts is backed by a line of its own bee.sources or bee.anchors",
        "No concept keeps a claim whose source cannot be read again unless it is marked unverified",
        "bee knowledge check --strict and bee knowledge index --check pass"
      ],
      "artifacts": [
        {
          "path": "docs/knowledge/patterns/supervisor-board.md",
          "substantive": "revised in place, headline first"
        },
        {
          "path": "docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md",
          "substantive": "revised in place, headline first"
        },
        {
          "path": "docs/knowledge/patterns/a-private-index-commit-leaves-the-shared-one-lying.md",
          "substantive": "revised in place, headline first"
        },
        {
          "path": "docs/knowledge/patterns/assertions-that-pin-literal-adjacency.md",
          "substantive": "revised in place, headline first"
        },
        {
          "path": "docs/knowledge/patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md",
          "substantive": "revised in place, headline first"
        }
      ],
      "key_links": [
        "Concepts cite the board.rs, repository.rs, wd-self-triage and blm-1 lines named in Load-bearing claims"
      ],
      "prohibitions": [
        "No edit outside docs/knowledge/ and this history folder",
        "No appended correction section",
        "No hand edit of generated index.md"
      ],
      "open_choices": [
        "Exact wording of each corrected sentence"
      ]
    }
  },
  {
    "id": "kup-4",
    "title": "Check the five revised concepts against their cited sources",
    "feature": "knowledge-upkeep-2026-12-09",
    "lane": "small",
    "role": "test",
    "slice": 1,
    "files": [
      "docs/knowledge/patterns/supervisor-board.md",
      "docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md",
      "docs/knowledge/patterns/a-private-index-commit-leaves-the-shared-one-lying.md",
      "docs/knowledge/patterns/assertions-that-pin-literal-adjacency.md",
      "docs/knowledge/patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Read-only parity and pointer check of kup-3: for each of the five revised concepts, confirm every new or changed claim matches the cited source line, every path in bee.sources and bee.anchors and every relative link exists, and nothing outside docs/knowledge changed. Report held or a list of failures with file:line.",
    "verify": ".bee/bin/bee knowledge check --strict && .bee/bin/bee knowledge index --check",
    "deps": [
      "kup-3"
    ],
    "decisions": [],
    "read_first": [],
    "must_haves": {
      "truths": [
        "Each changed claim in kup-3's files matches its cited source line",
        "Every bee.sources path, bee.anchors path and relative link in the five concepts resolves"
      ],
      "artifacts": [
        {
          "path": "docs/knowledge/patterns/supervisor-board.md",
          "substantive": "checked read-only"
        },
        {
          "path": "docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md",
          "substantive": "checked read-only"
        },
        {
          "path": "docs/knowledge/patterns/a-private-index-commit-leaves-the-shared-one-lying.md",
          "substantive": "checked read-only"
        },
        {
          "path": "docs/knowledge/patterns/assertions-that-pin-literal-adjacency.md",
          "substantive": "checked read-only"
        },
        {
          "path": "docs/knowledge/patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md",
          "substantive": "checked read-only"
        }
      ],
      "key_links": [
        "Reports held or failures with file:line"
      ],
      "prohibitions": [
        "Never edits any file"
      ],
      "open_choices": []
    }
  }
]
```

| Cell | Role | Files | Proof |
|------|------|-------|-------|
| kup-3 | docs | the five concepts named in CONTEXT.md | `bee knowledge check --strict` and `bee knowledge index --check` pass |
| kup-4 | test | none (read-only) | every changed claim matches its cited source line; every source, anchor and link resolves |

### kup-3 corrections

- `patterns/supervisor-board.md`: replace "answers in tens of milliseconds" with the 3 s hook bound (CONTEXT D3 of supervisor-board); widen the blocked-run ask to any blocked run whose corr has no open permission row (board.rs:250).
- `areas/owner-briefs/owner-briefs-for-every-open-work-item.md`: headline and What it is state wd-self-triage D3 (owner brief only for owner-only items, every other item `audience: internal`); add `bee.sources`, a `Read when:` line; cut the missing checker path and the unsourced lint anecdote.
- `patterns/a-private-index-commit-leaves-the-shared-one-lying.md`: source repointed to `docs/history/term-workspace-unify/plan.md`; refresh step names `git reset -q -- <paths>`; unsourced diff counts and the heredoc claim cut.
- `patterns/assertions-that-pin-literal-adjacency.md`: the three blm-1 assertions split as blm-1.json:30 records them; the 78-proposal corpus count marked unverified.
- `patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md`: drop is migration 14, not the last entry; batched purge was removed in c26c1ea; the rejected alternative has no source and is cut.
