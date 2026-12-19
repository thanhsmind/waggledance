# wg-37t: position-first vs score-first ranking for a policy with no `order` (WD-09, D11)

This is a sandbox comparison and does not change anything. The current policy stays as it is until the owner decides (audit f6be6e78). `routing::pick` and its `rank` closure are unchanged. `routing::tests::policy_order_wins_over_score` is unchanged and still passes.

## How the two options are driven

Both options run through the real `routing::pick`, in `crates/waggledance/src/routing.rs`, module `no_order_comparison`:

- **Option A (current: list position first).** The policy has no `order`, so `pick` ranks by list position, then score, then cost.
- **Option B (benchmark score first).** This option exists only inside the tests. `score_first` copies the same policy and sets each entry's `order` to its dense descending-score rank, so equal scores share an `order` and `pick` breaks the tie by cost.
- `chain` calls `pick` again and again, excluding each provider it has already picked. This gives the whole fallback order that a run would walk through if every provider it tried failed. `failed` providers are excluded from the start. Unavailable providers are left out of `availability`.

## Per-scenario table

| # | Policy (provider: score, cost; no `order`) | Availability / failure | A order | B order | Differs? | Test |
|---|---|---|---|---|---|---|
| 1 | p20: 0.2 · p70: 0.7 · p90: 0.9 · p50: 0.5 (cost 1 each) | all up | p20, p70, p90, p50 | p90, p70, p50, p20 | yes | `a_list_out_of_score_order_ranks_differently_under_each_option` |
| 2 | p90: 0.9 · p70: 0.7 · p50: 0.5 · p20: 0.2 (already in score order) | all up | p90, p70, p50, p20 | p90, p70, p50, p20 | no | `a_list_already_in_score_order_ranks_the_same_under_both_options` |
| 3 | dear: 0.7, 3.0 · top: 0.9, 1.0 · cheap: 0.7, 1.0 | all up | dear, top, cheap | top, cheap, dear | yes (in B the tie falls to cost) | `a_score_tie_keeps_list_position_under_a_and_falls_to_cost_under_b` |
| 4 | scenario 1 with p90 disabled | all up | p20, p70, p50 | p70, p50, p20 | yes | `a_disabled_provider_is_skipped_under_both_options` |
| 5a | scenario 1 | each option's first pick fails (A: p20, B: p90) | p70, p90, p50 | p70, p50, p20 | yes (same next pick, then the chains split) | `when_the_first_ranked_provider_fails_each_option_falls_back_along_its_own_chain` |
| 5b | scenario 1 | p90 unavailable | p20, p70, p50 | p70, p50, p20 | yes | `when_the_best_scored_provider_is_unavailable_the_chains_still_differ` |

The two options agree only when the operator's list is already in score order (scenario 2). A disabled or unavailable provider is skipped the same way in both. The options differ only in how they rank the providers that remain.

## Option A: list position first (current)

Pros
- Predictable. The operator's list is the contract: the provider written first is tried first.
- Matches `routing::tests::policy_order_wins_over_score`, the knowledge doc (`docs/knowledge/areas/goal-verification.md`, Provider routing) and wg-34t's recorded finding.
- A score change can never silently reorder delivery.
- Score and cost still count wherever the operator sets a shared `order`.

Cons
- A stale list ignores newer benchmarks. With no `order`, score and cost never affect the ranking (scenarios 1, 3 and 4).
- The phrase "with benchmark score" in D11 does almost nothing unless the operator also sets `order`.

## Option B: benchmark score first

Pros
- Follows the benchmark automatically. A better-scored provider is tried first without anyone editing the list (scenarios 1, 4 and 5).
- Cost becomes a real tie-breaker between providers with equal scores (scenario 3).

Cons
- A score change silently reorders delivery, with no edit to the policy that a reviewer would see.
- Equal scores fall to cost, so the cheapest provider can win over the one the operator listed first (scenario 3).
- It needs scores that can be trusted. No real benchmark exists yet: the scores are fixed policy inputs (wg-34t Limits).

## What switching to B would touch

- The `rank` closure in `routing::pick` (`crates/waggledance/src/routing.rs`). When `order` is unset, rank by score instead of list position.
- `routing::tests::policy_order_wins_over_score` would be inverted: it would pick `b`.
- In `delivery.rs`, wg-34t's scenario 2 (`benchmark_without_an_order_ranks_list_position_before_score`) and its `expected_order` derivation.
- `docs/knowledge/areas/goal-verification.md` (Provider routing), which documents list position first.
- The `no_order_comparison` tests here: the A column would become the B column.

## Decision

None. The current policy (A, list position first) is unchanged. The owner decides between A and B.
