use super::*;

const WEEK: i64 = 7 * 24 * 60 * 60;
const FIVE_H: i64 = 5 * 60 * 60;

fn ord() -> Vec<String> {
    vec!["e".into()]
}

fn cand(model: &str, tier: Tier, pct: f64, weight: f64, burn: f64, passes: u32) -> Candidate {
    Candidate {
        engine: "e".into(),
        model: model.into(),
        effort: "high".into(),
        tier,
        headroom: QuotaHeadroom {
            remaining_pct: pct,
            resets_at: i64::from(passes) + pct as i64,
            cost_weight: weight,
        },
        burn_ratio: burn,
        windows: Vec::new(),
        exhausted_until: None,
        last_resort: false,
        outcomes: Outcomes { passes, runs: 10 },
    }
}

fn with_windows(mut c: Candidate, windows: Vec<Window>) -> Candidate {
    c.windows = windows;
    c
}

fn long_at(remaining_pct: f64, time_left_frac: f64, now: i64) -> Window {
    Window {
        used_pct: 100.0 - remaining_pct,
        resets_at: now + (WEEK as f64 * time_left_frac).round() as i64,
        window_secs: WEEK,
    }
}

fn short_w(used_pct: f64, resets_at: i64) -> Window {
    Window {
        used_pct,
        resets_at,
        window_secs: FIVE_H,
    }
}

#[test]
fn ar2_a_window_burning_faster_than_its_elapsed_share_raises_the_burn_ratio() {
    let w = Window {
        used_pct: 60.0,
        resets_at: 1_000 + WEEK / 2,
        window_secs: WEEK,
    };
    let r = Reading::from_windows(&[w], 1_000, 2.0);
    assert!((r.headroom.remaining_pct - 40.0).abs() < 1e-9);
    assert!((r.burn_ratio - 1.2).abs() < 1e-9);
    assert!((r.surplus(1_000).unwrap() - (-0.1)).abs() < 1e-9);
    assert_eq!(r.headroom.resets_at, 1_000 + WEEK / 2);
    assert_eq!(r.burst(1_000), None);
    assert_eq!(
        Reading::from_windows(&[], 1_000, 2.0),
        Reading::unknown(2.0)
    );
}

#[test]
fn ar5_past_reset_window_is_neutral_zero_surplus() {
    let w = Window {
        used_pct: 99.0,
        resets_at: 500,
        window_secs: WEEK,
    };
    let n = w.normalized(500);
    assert_eq!(
        (n.used_pct, n.remaining_frac, n.time_left_frac, n.surplus),
        (0.0, 1.0, 1.0, 0.0)
    );
    let r = Reading::from_windows(&[w], 501, 1.0);
    assert_eq!(r.headroom.remaining_pct, 100.0);
    assert_eq!(r.surplus(501), Some(0.0));
}

#[test]
fn ar2_short_window_gates_burst_without_corrupting_long_window_surplus() {
    let long = Window {
        used_pct: 20.0,
        resets_at: WEEK / 2,
        window_secs: WEEK,
    };
    let short = short_w(96.0, FIVE_H / 2);
    let r = Reading::from_windows(&[long, short], 0, 2.0);
    assert!((r.headroom.remaining_pct - 80.0).abs() < 1e-9);
    assert_eq!(r.window_secs, WEEK);
    assert!((r.surplus(0).unwrap() - 0.3).abs() < 1e-9);
    assert!((r.burn_ratio - 1.0).abs() < 1e-9);
    assert_eq!(r.burst(0), Some((4.0, FIVE_H / 2)));

    let pool = [
        with_windows(
            on("a", "a1", Tier::Subscription, 80.0, 8),
            vec![long, short],
        ),
        with_windows(
            on("b", "b1", Tier::Subscription, 50.0, 8),
            vec![long_at(50.0, 0.4, 0)],
        ),
    ];
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &pool, 0)
            .unwrap()
            .index,
        1
    );
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["a"]), &pool[..1], 0),
        Err(Conflict {
            earliest_resets_at: Some(FIVE_H / 2)
        })
    );
}

#[test]
fn ar2_scout_applies_five_percent_floor_to_short_window() {
    let ok = [with_windows(
        on("a", "a1", Tier::Subscription, 80.0, 8),
        vec![long_at(80.0, 0.5, 0), short_w(80.0, FIVE_H / 2)],
    )];
    assert!(auto_route(WorkClass::Scout, &order_of(&["a"]), &ok, 0).is_ok());

    let spent = [with_windows(
        on("a", "a1", Tier::Subscription, 80.0, 8),
        vec![long_at(80.0, 0.5, 0), short_w(95.0, FIVE_H / 2)],
    )];
    assert!(auto_route(WorkClass::Scout, &order_of(&["a"]), &spent, 0).is_err());
}

#[test]
fn ar1_the_pass_rate_is_passes_plus_two_over_runs_plus_three() {
    let o = Outcomes {
        passes: 7,
        runs: 12,
    };
    assert!((o.pass_rate() - 9.0 / 15.0).abs() < 1e-12);
    assert!((Outcomes::default().pass_rate() - 2.0 / 3.0).abs() < 1e-12);
}

#[test]
fn ar1_auto_picks_inside_band_by_order_pass_rate_then_cost() {
    let pool = [
        Candidate {
            engine: "z".into(),
            ..cand("z", Tier::Subscription, 100.0, 0.5, 1.0, 10)
        },
        cand("big", Tier::Subscription, 80.0, 5.0, 1.0, 9),
        cand("mid", Tier::Subscription, 80.0, 2.0, 1.0, 9),
        cand("bad", Tier::Subscription, 80.0, 0.5, 1.0, 0),
    ];
    let order = vec!["e".to_owned(), "z".to_owned()];
    let routed = auto_route(WorkClass::JobBuild, &order, &pool, 0).unwrap();
    assert_eq!(routed.index, 2);
    assert!(routed.route_reason.contains("mid"));
    assert!(!routed.route_reason.contains('$'));
    assert!(!routed.route_reason.contains('%'));
}

#[test]
fn ar1_three_pool_surplus_tie_band_is_transitive() {
    let a = with_windows(
        on("a", "a1", Tier::Subscription, 82.0, 8),
        vec![long_at(82.0, 0.50, 0)],
    );
    let b = with_windows(
        on("b", "b1", Tier::Subscription, 86.0, 8),
        vec![long_at(86.0, 0.50, 0)],
    );
    let c = with_windows(
        on("c", "c1", Tier::Subscription, 90.0, 8),
        vec![long_at(90.0, 0.50, 0)],
    );
    let order = order_of(&["a", "b", "c"]);
    for perm in [
        [a.clone(), b.clone(), c.clone()],
        [c.clone(), b.clone(), a.clone()],
        [b.clone(), a.clone(), c.clone()],
    ] {
        let pick = auto_route(WorkClass::Fix, &order, &perm, 0).unwrap();
        assert_eq!(perm[pick.index].engine, "b");
    }
}

#[test]
fn ar1_auto_paces_across_engines_by_long_window_reset_surplus() {
    let pool = [
        with_windows(
            on("a", "a1", Tier::Subscription, 40.0, 8),
            vec![long_at(40.0, 0.50, 0)],
        ),
        with_windows(
            on("b", "b1", Tier::Subscription, 75.0, 8),
            vec![long_at(75.0, 0.40, 0)],
        ),
    ];
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &pool, 0)
            .unwrap()
            .index,
        1
    );

    let close = [
        with_windows(
            on("a", "a1", Tier::Subscription, 50.0, 8),
            vec![long_at(50.0, 0.18, 0)],
        ),
        with_windows(
            on("b", "b1", Tier::Subscription, 55.0, 8),
            vec![long_at(55.0, 0.20, 0)],
        ),
    ];
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &close, 0)
            .unwrap()
            .index,
        0
    );
}

#[test]
fn ar7_opus_uses_min_surplus_of_all_and_opus_windows() {
    let opus = with_windows(
        on("claude-code", "opus", Tier::Subscription, 80.0, 8),
        vec![
            long_at(80.0, 0.50, 0),
            long_at(40.0, 0.50, 0),
            short_w(10.0, FIVE_H / 2),
        ],
    );
    let sonnet = with_windows(
        on("claude-code", "sonnet", Tier::Subscription, 80.0, 8),
        vec![long_at(80.0, 0.50, 0)],
    );
    assert!((candidate_surplus(&opus, 0) - (-0.10)).abs() < 1e-3);
    let pick = auto_route(
        WorkClass::Fix,
        &order_of(&["claude-code"]),
        &[opus, sonnet],
        0,
    )
    .unwrap();
    assert_eq!(pick.index, 1);
}

#[test]
fn ar7_per_group_pools_pace_independently_by_surplus() {
    let pool = [
        with_windows(
            on("agy", "claude-sonnet-5", Tier::Subscription, 40.0, 8),
            vec![long_at(40.0, 0.35, 0)],
        ),
        with_windows(
            on("agy", "gemini-4-neon-high", Tier::Subscription, 85.0, 8),
            vec![long_at(85.0, 0.40, 0)],
        ),
    ];
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["agy"]), &pool, 0)
            .unwrap()
            .index,
        1
    );
}

#[test]
fn ar8_unread_earlier_keeps_slot_and_later_does_not_hijack() {
    let earlier = [
        on("a", "a1", Tier::Unread, 100.0, 8),
        with_windows(
            on("b", "b1", Tier::Subscription, 90.0, 8),
            vec![long_at(90.0, 0.40, 0)],
        ),
    ];
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &earlier, 0)
            .unwrap()
            .index,
        0
    );

    let later = [
        with_windows(
            on("a", "a1", Tier::Subscription, 30.0, 8),
            vec![long_at(30.0, 0.50, 0)],
        ),
        on("b", "b1", Tier::Unread, 100.0, 8),
    ];
    assert_eq!(
        auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &later, 0)
            .unwrap()
            .index,
        0
    );
}

#[test]
fn ar2_conflict_reports_max_blocking_reset_per_candidate_and_min_across_candidates() {
    let both_blocked = with_windows(
        on("a", "a1", Tier::Subscription, 0.0, 8),
        vec![
            short_w(99.0, 10_000),
            Window {
                used_pct: 100.0,
                resets_at: 500_000,
                window_secs: WEEK,
            },
        ],
    );
    let mut exhausted = with_windows(
        on("b", "b1", Tier::Subscription, 80.0, 8),
        vec![short_w(99.0, 5_000)],
    );
    exhausted.exhausted_until = Some(200_000);
    let bad_pass = with_windows(
        on("c", "c1", Tier::Subscription, 0.0, 0),
        vec![Window {
            used_pct: 100.0,
            resets_at: 1_000,
            window_secs: WEEK,
        }],
    );
    assert_eq!(
        auto_route(
            WorkClass::Fix,
            &order_of(&["a", "b", "c"]),
            &[both_blocked, exhausted, bad_pass],
            0
        ),
        Err(Conflict {
            earliest_resets_at: Some(200_000)
        })
    );
}

#[test]
fn ar2_a_scout_leaves_a_frontier_pool_below_its_reserve_floor() {
    let pool = [
        cand("frontier", Tier::Subscription, 20.0, 5.0, 1.0, 10),
        cand("cheap", Tier::Subscription, 90.0, 1.0, 1.0, 6),
    ];
    assert_eq!(
        auto_route(WorkClass::Scout, &ord(), &pool, 0)
            .unwrap()
            .index,
        1
    );
}

#[test]
fn ar2_a_door_may_use_the_reserve_a_scout_may_not() {
    let pool = [cand("frontier", Tier::Subscription, 20.0, 5.0, 1.0, 10)];
    assert_eq!(
        auto_route(WorkClass::Door, &ord(), &pool, 0).unwrap().index,
        0
    );
    assert!(auto_route(WorkClass::Scout, &ord(), &pool, 0).is_err());
}

#[test]
fn ar2_no_candidate_falls_back_then_conflicts_with_the_earliest_reset() {
    let pool = [
        cand("sub", Tier::Subscription, 10.0, 1.0, 1.0, 8),
        cand("api", Tier::PayAsYouGo, 100.0, 9.0, 1.0, 8),
        cand("local", Tier::Local, 100.0, 0.1, 1.0, 8),
    ];
    assert_eq!(
        auto_route(WorkClass::Scout, &ord(), &pool, 0)
            .unwrap()
            .index,
        1
    );
    assert_eq!(
        auto_route(WorkClass::Scout, &ord(), &pool[..1], 0),
        Err(Conflict {
            earliest_resets_at: Some(18)
        })
    );
    assert_eq!(
        auto_route(
            WorkClass::Scout,
            &ord(),
            &[pool[0].clone(), pool[2].clone()],
            0,
        )
        .unwrap()
        .index,
        1
    );
}

#[test]
fn ar11_equal_scores_do_not_pick_the_last_listed_model() {
    let pool = [
        cand("first", Tier::Subscription, 80.0, 2.0, 1.0, 8),
        cand("last", Tier::Subscription, 80.0, 2.0, 1.0, 8),
    ];
    assert_eq!(
        auto_route(WorkClass::JobBuild, &ord(), &pool, 0)
            .unwrap()
            .index,
        0
    );
}

#[test]
fn ar4_auto_route_is_deterministic_and_under_one_millisecond() {
    let pool = [
        cand("a", Tier::Subscription, 80.0, 2.0, 1.0, 8),
        cand("b", Tier::Subscription, 60.0, 1.0, 1.0, 7),
    ];
    let first = auto_route(WorkClass::JobBuild, &ord(), &pool, 0);
    let started = std::time::Instant::now();
    let again = auto_route(WorkClass::JobBuild, &ord(), &pool, 0);
    assert!(started.elapsed() < std::time::Duration::from_millis(1));
    assert_eq!(first, again);
}

#[test]
fn ar9_a_free_model_is_picked_when_every_plan_is_out() {
    let pool = [
        cand("plan", Tier::Subscription, 0.0, 5.0, 1.0, 10),
        cand("free", Tier::Free, 100.0, 0.1, 1.0, 6),
        cand("api", Tier::PayAsYouGo, 100.0, 9.0, 1.0, 10),
    ];
    let routed = auto_route(WorkClass::Fix, &ord(), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
    assert!(routed.route_reason.contains("every plan is out"));
}

#[test]
fn ar9_the_scoring_rule_is_unchanged_within_a_tier() {
    let pool = [
        cand("a", Tier::Free, 80.0, 5.0, 1.0, 9),
        cand("b", Tier::Free, 80.0, 2.0, 1.0, 8),
    ];
    assert_eq!(
        auto_route(WorkClass::JobBuild, &ord(), &pool, 0)
            .unwrap()
            .index,
        1
    );
}

#[test]
fn ar8_an_engine_with_no_reading_keeps_its_place_in_the_order() {
    let pool = [
        on("a", "a1", Tier::Unread, 100.0, 6),
        on("b", "b1", Tier::Subscription, 90.0, 10),
    ];
    let routed = auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 0);
    let routed = auto_route(WorkClass::Fix, &order_of(&["b", "a"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
}

fn on(engine: &str, model: &str, tier: Tier, pct: f64, passes: u32) -> Candidate {
    Candidate {
        engine: engine.into(),
        ..cand(model, tier, pct, 1.0, 1.0, passes)
    }
}

fn last_resort(mut c: Candidate) -> Candidate {
    c.last_resort = true;
    c
}

fn order_of(engines: &[&str]) -> Vec<String> {
    engines.iter().map(|e| (*e).to_owned()).collect()
}

#[test]
fn ar12_the_first_engine_in_the_order_that_has_limit_left_wins() {
    let pool = [
        on("b", "b1", Tier::Subscription, 30.0, 6),
        on("a", "a1", Tier::Subscription, 90.0, 10),
        on("c", "c1", Tier::Subscription, 100.0, 10),
    ];
    let routed = auto_route(WorkClass::Fix, &order_of(&["b", "a", "c"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 0);
    let routed = auto_route(WorkClass::Fix, &order_of(&["c", "a", "b"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 2);
}

#[test]
fn ar12_an_engine_that_is_out_is_skipped_for_the_next() {
    let pool = [
        on("a", "a1", Tier::Subscription, 0.0, 10),
        on("b", "b1", Tier::Subscription, 20.0, 5),
    ];
    let routed = auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
    let pool = [
        on("a", "a1", Tier::Subscription, 20.0, 10),
        on("b", "b1", Tier::Subscription, 90.0, 10),
    ];
    let routed = auto_route(WorkClass::Scout, &order_of(&["a", "b"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
}

#[test]
fn ar9_an_opencode_paid_model_is_not_picked_while_another_engine_can_start() {
    let pool = [
        last_resort(on("opencode", "paid", Tier::Subscription, 100.0, 10)),
        on("a", "a1", Tier::Subscription, 25.0, 6),
    ];
    let routed = auto_route(WorkClass::Fix, &order_of(&["a", "opencode"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
}

#[test]
fn ar9_a_free_model_is_not_picked_while_another_engine_can_start() {
    let pool = [
        last_resort(on("opencode", "free", Tier::Free, 100.0, 10)),
        on("a", "a1", Tier::Subscription, 25.0, 6),
    ];
    let routed = auto_route(WorkClass::Fix, &order_of(&["a", "opencode"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
}

#[test]
fn ar9_opencode_is_picked_when_every_other_engine_is_out_paid_before_free() {
    let pool = [
        last_resort(on("opencode", "free", Tier::Free, 100.0, 10)),
        last_resort(on("opencode", "paid", Tier::Subscription, 100.0, 6)),
        on("a", "a1", Tier::Subscription, 0.0, 10),
    ];
    let order = order_of(&["a", "opencode"]);
    let routed = auto_route(WorkClass::Fix, &order, &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
    assert!(routed.route_reason.contains("last in your order"));
    assert_eq!(
        auto_route(WorkClass::Fix, &order, &pool[2..], 0)
            .unwrap_err()
            .earliest_resets_at,
        Some(10)
    );
    let free_only = [pool[0].clone(), pool[2].clone()];
    assert_eq!(
        auto_route(WorkClass::Fix, &order, &free_only, 0)
            .unwrap()
            .index,
        0
    );
}

#[test]
fn ar9_the_door_goes_to_another_engine_not_opencode() {
    let pool = [
        last_resort(on("opencode", "paid", Tier::Subscription, 100.0, 10)),
        on("a", "a1", Tier::Subscription, 3.0, 6),
    ];
    let routed = auto_route(WorkClass::Door, &order_of(&["a", "opencode"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
}

#[test]
fn ar1_a_later_engine_with_more_left_or_a_higher_pass_rate_does_not_jump_ahead() {
    let pool = [
        on("b", "b1", Tier::Subscription, 100.0, 10),
        on("a", "a1", Tier::Subscription, 30.0, 6),
    ];
    let routed = auto_route(WorkClass::Fix, &order_of(&["a", "b"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 1);
}

#[test]
fn ar2_a_pool_used_faster_than_its_window_is_not_skipped_for_that() {
    let pool = [
        on("a", "a1", Tier::Subscription, 80.0, 8),
        on("b", "b1", Tier::Subscription, 90.0, 10),
    ];
    let burning = Candidate {
        burn_ratio: 4.0,
        ..pool[0].clone()
    };
    let pool = [burning, pool[1].clone()];
    let routed = auto_route(WorkClass::Scout, &order_of(&["a", "b"]), &pool, 0).unwrap();
    assert_eq!(routed.index, 0);
}
