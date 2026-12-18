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

#[cfg(test)]
mod independent {
    use super::pick;
    use waggledance_core::config::{Config, RouteProvider, RoutingConfig};

    fn p(name: &str, order: Option<u32>, score: f64, cost: f64) -> RouteProvider {
        RouteProvider {
            provider: name.into(),
            order,
            score,
            cost_per_run_usd: cost,
            ..Default::default()
        }
    }

    fn all(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn explicit_order_is_respected_over_listing_position_and_score() {
        let policy = [
            p("x", Some(3), 1.0, 0.0),
            p("y", Some(1), 0.0, 9.0),
            p("z", Some(2), 0.5, 0.0),
        ];
        let up = all(&["x", "y", "z"]);
        assert_eq!(pick(&policy, &up, &[]).unwrap().0, "y");
        assert_eq!(pick(&policy, &up, &all(&["y"])).unwrap().0, "z");
        assert_eq!(pick(&policy, &up, &all(&["y", "z"])).unwrap().0, "x");
    }

    #[test]
    fn a_disabled_provider_is_never_picked_even_when_first_and_best() {
        let mut first = p("x", Some(1), 1.0, 0.0);
        first.enabled = false;
        let policy = [first, p("y", Some(2), 0.1, 5.0)];
        assert_eq!(pick(&policy, &all(&["x", "y"]), &[]).unwrap().0, "y");
        assert!(pick(&policy, &all(&["x", "y"]), &all(&["y"])).is_none());
    }

    #[test]
    fn a_tie_on_order_goes_to_the_higher_score_then_the_lower_cost() {
        let policy = [
            p("cheap", Some(1), 0.7, 1.0),
            p("dear", Some(1), 0.7, 3.0),
            p("top", Some(1), 0.8, 9.0),
        ];
        let up = all(&["cheap", "dear", "top"]);
        assert_eq!(pick(&policy, &up, &[]).unwrap().0, "top");
        assert_eq!(pick(&policy, &up, &all(&["top"])).unwrap().0, "cheap");
    }

    #[test]
    fn after_the_first_provider_fails_the_second_is_picked_with_a_reason() {
        let policy = [p("x", None, 0.5, 1.0), p("y", None, 0.5, 1.0)];
        let up = all(&["x", "y"]);
        assert_eq!(pick(&policy, &up, &[]).unwrap().0, "x");
        let (next, why) = pick(&policy, &up, &all(&["x"])).unwrap();
        assert_eq!(next, "y");
        assert!(why.contains("policy entry 2 of 2"), "{why}");
    }

    #[test]
    fn when_every_policy_provider_failed_nothing_outside_the_policy_is_picked() {
        let policy = [p("x", None, 1.0, 0.0), p("y", None, 1.0, 0.0)];
        let up = all(&["x", "y", "outsider"]);
        assert!(pick(&policy, &up, &all(&["x", "y"])).is_none());
        for excluded in [vec![], all(&["x"]), all(&["y"])] {
            let (chosen, _) = pick(&policy, &up, &excluded).unwrap();
            assert_ne!(chosen, "outsider");
        }
    }

    #[test]
    fn a_config_without_a_routing_section_leaves_routing_off() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.routing, RoutingConfig::default());
        assert!(!config.routing.is_set());
    }
}
