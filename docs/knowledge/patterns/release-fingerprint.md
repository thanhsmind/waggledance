---
type: bee.pattern
title: cargo xtask release-check refuses a changed shipped surface under an unchanged version, and waggledance version prints its own source hash
description: "Practice: release-fingerprint.json records the version and a sha256 of the shipped source surface. cargo xtask release-check hashes the committed tree at HEAD and fails when the surface changed but the version did not, or when the versions disagree. cargo xtask release-check --update records. waggledance version prints a source line hashed from the git-tracked working-tree files when the binary was built, so two builds that both say the same version can be told apart."
timestamp: 2026-12-11
bee:
  id: release-fingerprint
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/xtask/src/main.rs, crates/xtask/src/fingerprint.rs, crates/waggledance/build.rs, crates/waggledance/src/cli.rs, .github/workflows/release.yml, release-fingerprint.json]
  sources: [docs/history/fleet-run-hygiene/CONTEXT.md, docs/history/fleet-run-hygiene/plan.md]
  polarity: practice
  signature: the shipped surface changed under an unchanged version
---

# cargo xtask release-check refuses a changed shipped surface under an unchanged version, and waggledance version prints its own source hash

Read when: `cargo xtask release-check` fails, you are about to bump the version, or two builds report the same version and you must tell which one holds the change.

Locked by fleet-run-hygiene D4-D6 (`docs/history/fleet-run-hygiene/CONTEXT.md`). The version string alone cannot tell two builds apart, which is the trap in [the-binary-you-ran-is-not-the-one-you-built](the-binary-you-ran-is-not-the-one-you-built.md).

## The surface

One algorithm, sha256 over sorted path-and-bytes pairs of what ships: the workspace `Cargo.toml` and `Cargo.lock`, each crate's `Cargo.toml`, `build.rs` and `src/`, and every file those sources pull in with `include_str!` or `include_bytes!` from outside them. Includes are found by scanning, never by a hand list, so a new embedded file joins the surface on its own. Paths with a `tests` or `testdata` segment are out, the dev-only `xtask` crate is out, and docs are out unless a source includes them into the binary. The rules live in `fingerprint.rs`; read them there.

## HEAD versus the working tree

`release-check` hashes the committed tree at HEAD, through `git ls-tree` and `git cat-file`, never the working tree. An uncommitted edit therefore cannot change the answer. The check never looks at `git status`, so a dirty tree passes whenever HEAD passes; what it vouches for is HEAD, not the checkout. The binary's own `build.rs` does the opposite on purpose: it lists files with `git ls-files` and hashes their working-tree bytes with the same function. On a clean tree the two are equal, and an uncommitted edit to a tracked file makes the binary's hash differ. A file git does not track is left out of both, so a new untracked source file changes neither hash; commit or `git add` it first. Without git, `build.rs` falls back to walking `crates/`.

## The bump flow

The check fails in two cases: the recorded version equals `Cargo.toml`'s but the hash differs, or the versions disagree. In order:

1. Commit the code change.
2. Bump the version in the workspace `Cargo.toml`, rebuild so `Cargo.lock` picks up the new crate versions, and commit both. A bump that leaves `Cargo.lock` behind changes the surface again on the next build.
3. Run `cargo xtask release-check --update`.
4. Commit `release-fingerprint.json`.

`--update` refuses to record a new hash under a version that is already recorded, so a change cannot be quietly re-stamped without a bump. The refusal is the safety, not a bug to work around.

## Why a test sits beside the workflow

`release.yml` runs the check before it builds, so a release path owned by the owner refuses a changed surface. CI has never run in this fork ([ci-has-never-run-in-this-fork](ci-has-never-run-in-this-fork.md)), so the workflow alone would catch nothing. A workspace test asserts the recorded version equals the workspace version, which makes the local test run catch a bump that forgot to re-record. It cannot catch an unbumped code change; only `release-check` does, so run it before a release.

## The version source line

`waggledance version` prints the version and then a `source` line carrying the build's own fingerprint. That line is the content check: compare it across builds, or against the hash `release-check` computes at HEAD, instead of trusting the version string.

## Pointers

- `crates/xtask/src/main.rs` — `release_check`, the record file name, the version test.
- `crates/xtask/src/fingerprint.rs` — `shipped`, `include_targets`, `surface`, `digest`; `build.rs` includes this file by path so both sides share one function.
- `crates/waggledance/build.rs` — computes the working-tree hash into the `WAGGLEDANCE_SOURCE_FINGERPRINT` build variable.
- `crates/waggledance/src/cli.rs` — the `Command::Version` arm that prints the source line.
- `.github/workflows/release.yml` — the `Release check` step.
- `release-fingerprint.json` — the recorded version, hash and file list.
