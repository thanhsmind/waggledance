use waggledance_core::config::RouteProvider;

pub fn pick(
    policy: &[RouteProvider],
    availability: &[String],
    excluded: &[String],
) -> Option<(String, String)> {
    let mut ranked: Vec<(usize, &RouteProvider)> = policy
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.enabled
                && !p.provider.is_empty()
                && availability.iter().any(|a| a == &p.provider)
                && !excluded.iter().any(|e| e == &p.provider)
        })
        .collect();
    ranked.sort_by(|(ai, a), (bi, b)| {
        let rank = |i: usize, p: &RouteProvider| p.order.map_or(i as u64, u64::from);
        rank(*ai, a)
            .cmp(&rank(*bi, b))
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| a.cost_per_run_usd.total_cmp(&b.cost_per_run_usd))
            .then_with(|| ai.cmp(bi))
    });
    ranked.first().map(|(i, p)| {
        (
            p.provider.clone(),
            format!(
                "policy entry {} of {}: score {}, cost_per_run_usd {}",
                i + 1,
                policy.len(),
                p.score,
                p.cost_per_run_usd
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(provider: &str, score: f64, cost: f64) -> RouteProvider {
        RouteProvider {
            provider: provider.into(),
            score,
            cost_per_run_usd: cost,
            ..Default::default()
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn policy_order_wins_over_score() {
        let policy = [entry("a", 0.1, 9.0), entry("b", 0.9, 0.1)];
        let (picked, _) = pick(&policy, &names(&["a", "b"]), &[]).unwrap();
        assert_eq!(picked, "a");
    }

    #[test]
    fn unavailable_disabled_and_excluded_providers_are_skipped() {
        let mut off = entry("a", 1.0, 0.0);
        off.enabled = false;
        let policy = [
            off,
            entry("b", 1.0, 0.0),
            entry("c", 1.0, 0.0),
            entry("d", 1.0, 0.0),
        ];
        let (picked, _) = pick(&policy, &names(&["a", "c", "d"]), &names(&["c"])).unwrap();
        assert_eq!(picked, "d");
        assert!(pick(&policy, &names(&["a", "b"]), &names(&["b"])).is_none());
    }

    #[test]
    fn a_shared_order_is_broken_by_score_then_cost() {
        let mut a = entry("a", 0.5, 1.0);
        let mut b = entry("b", 0.9, 5.0);
        let mut c = entry("c", 0.9, 2.0);
        for p in [&mut a, &mut b, &mut c] {
            p.order = Some(1);
        }
        let all = names(&["a", "b", "c"]);
        let policy = [a, b, c];
        assert_eq!(pick(&policy, &all, &[]).unwrap().0, "c");
        assert_eq!(pick(&policy, &all, &names(&["c"])).unwrap().0, "b");
        assert_eq!(pick(&policy, &all, &names(&["c", "b"])).unwrap().0, "a");
    }

    #[test]
    fn an_empty_policy_picks_nothing() {
        assert!(pick(&[], &names(&["a"]), &[]).is_none());
    }
}
