# release-0-5-8 — plan

Lane: tiny. Decisions: `CONTEXT.md` D1-D3.

architect skipped: a version bump and a fingerprint record; no code changes.
tutorial skipped: no new surface.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | release-check refuses HEAD under 0.5.7 | ran | cargo xtask release-check | `the shipped surface changed under unchanged version 0.5.7` |
| 2 | 35 commits on main since v0.5.7, the MCP budget merge among them | ran | git log v0.5.7..HEAD | `2630709 Merge worktree waggledance--wt--mcp-output-budget` |

## Throughput checkpoint

- Blocking first steps: n/a — gate auto-approved under full bypass.
- Independent workstreams: one; the bump is serial by nature.
- Shared mutable state: Cargo.toml, Cargo.lock, release-fingerprint.json.
- Smallest safe decomposition: rel-1 bump, rel-2 independent check.

## Work

- rel-1 (config): bump to 0.5.8, rebuild for Cargo.lock, record the fingerprint, commit.
- rel-2 (test): independent check of rel-1; no edits.

## Proof

- Cell: `cargo xtask release-check` passes at HEAD.
- Feature: `bee test` in the worktree, then tag, release workflow green, assets
  present, installed binary's source line equals release-check's hash.

## Cells — current slice (preview)

Cell packets for the current slice:

```json
[
  {
    "id": "rel-1",
    "feature": "release-0-5-8",
    "title": "Bump waggledance to 0.5.8 and record the release fingerprint",
    "lane": "tiny",
    "role": "docs",
    "status": "open",
    "deps": [],
    "decisions": ["D1"],
    "files": ["Cargo.toml", "Cargo.lock", "release-fingerprint.json"],
    "read_first": ["docs/history/release-0-5-8/CONTEXT.md", "docs/knowledge/patterns/release-fingerprint.md"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Set the workspace version in Cargo.toml to 0.5.8, run cargo build --profile fast -p waggledance so Cargo.lock follows, commit both, run cargo xtask release-check --update, commit release-fingerprint.json.",
    "verify": "cargo xtask release-check",
    "must_haves": {
      "why": "release-check refuses HEAD under 0.5.7 and the owner asked for a new release.",
      "out_of_scope": ["any source change"],
      "truths": ["Cargo.toml workspace version is 0.5.8", "cargo xtask release-check passes at HEAD"],
      "artifacts": [{"path": "release-fingerprint.json", "substantive": "version 0.5.8 and the HEAD surface hash"}]
    }
  },
  {
    "id": "rel-2",
    "feature": "release-0-5-8",
    "title": "Check the 0.5.8 bump independently",
    "lane": "tiny",
    "role": "test",
    "status": "open",
    "deps": ["rel-1"],
    "decisions": ["D1"],
    "files": ["release-fingerprint.json"],
    "read_first": ["docs/history/release-0-5-8/CONTEXT.md", "docs/knowledge/patterns/release-fingerprint.md"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Without editing, run cargo xtask release-check and cargo test -p xtask, and confirm Cargo.toml, Cargo.lock and release-fingerprint.json all say 0.5.8 for the workspace crates.",
    "verify": "cargo xtask release-check && cargo test -p xtask",
    "must_haves": {
      "why": "a bump never certifies itself.",
      "out_of_scope": ["any edit"],
      "truths": ["release-check passes at HEAD", "the xtask version pin test passes"],
      "artifacts": []
    }
  }
]
```
