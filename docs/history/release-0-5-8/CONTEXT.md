# release-0-5-8 — Context

**Feature slug:** release-0-5-8
**Date:** 2026-12-11
**Shaping session:** complete
**Scope:** Quick
**Domain types:** RUN

## Feature Boundary

Cut waggledance 0.5.8 from main at 8b6492b so the MCP output budget work (merged at 2630709) and everything else since v0.5.7 ships, then install the release binary on this host and restart the daemon.

## Locked Decisions

| ID | Decision | Rationale (only if it changes implementation) |
|----|----------|-----------------------------------------------|
| D1 | Bump the workspace version 0.5.7 -> 0.5.8, rebuild so Cargo.lock follows, then `cargo xtask release-check --update` and commit `release-fingerprint.json` | the release-fingerprint bump flow; release-check refuses HEAD today |
| D2 | Tag v0.5.8, push main and the tag, run `gh workflow run release.yml --ref v0.5.8` when the tag push starts no run | decision 1a19bd62: tag pushes start no Actions run in this fork |
| D3 | Install the new binary to `~/.local/bin/waggledance`, restart the daemon, and prove the running binary by its `waggledance version` source line | the-binary-you-ran-is-not-the-one-you-built, disguise 3 |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/release-fingerprint.md | unverified | the bump flow and the release-check refusal |
| docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md | unverified | which file the daemon runs and how to prove it |
| docs/knowledge/patterns/ci-has-never-run-in-this-fork.md | unverified | local `bee test` is the only net before the tag |

### Code

| Path | What it decides |
|------|-----------------|
| `Cargo.toml` | the workspace version |
| `release-fingerprint.json` | the recorded version and surface hash |
| `.github/workflows/release.yml` | the release build and its release-check step |
