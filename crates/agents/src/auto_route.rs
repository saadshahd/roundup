#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkClass {
    Door,
    Scout,
    JobBuild,
    Fix,
}

impl WorkClass {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Door => "door",
            Self::Scout => "scout",
            Self::JobBuild => "job_build",
            Self::Fix => "fix",
        }
    }

    fn reserve_floor(self) -> f64 {
        match self {
            Self::Door => 0.0,
            Self::Fix => 0.05,
            Self::JobBuild => 0.3,
            Self::Scout => 0.4,
        }
    }

    fn min_pass_rate(self) -> f64 {
        match self {
            Self::Door | Self::Fix => 0.5,
            _ => 0.4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct QuotaHeadroom {
    pub remaining_pct: f64,
    pub resets_at: i64,
    pub cost_weight: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Window {
    pub used_pct: f64,
    pub resets_at: i64,
    pub window_secs: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    pub headroom: QuotaHeadroom,
    pub burn_ratio: f64,
    pub read_at: Option<i64>,
    pub window_secs: i64,
}

impl Reading {
    pub(crate) fn unknown(cost_weight: f64) -> Self {
        Self {
            headroom: QuotaHeadroom {
                remaining_pct: 100.0,
                resets_at: i64::MAX,
                cost_weight,
            },
            burn_ratio: 1.0,
            read_at: None,
            window_secs: 0,
        }
    }

    pub(crate) fn read_at(self, now: i64) -> Self {
        Self {
            read_at: Some(now),
            ..self
        }
    }

    pub(crate) fn from_windows(windows: &[Window], now: i64, cost_weight: f64) -> Self {
        let mut reading = Self::unknown(cost_weight);
        let mut worst_used = 0.0_f64;
        let mut earliest_reset = i64::MAX;
        for w in windows {
            let used = w.used_pct.clamp(0.0, 100.0);
            let elapsed = if w.window_secs > 0 {
                1.0 - ((w.resets_at - now) as f64 / w.window_secs as f64).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let burn = used / 100.0 / elapsed.max(0.05);
            reading.burn_ratio = reading.burn_ratio.max(burn);
            if used >= worst_used {
                worst_used = used;
                earliest_reset = w.resets_at;
                reading.window_secs = w.window_secs;
            }
        }
        reading.headroom.remaining_pct = 100.0 - worst_used;
        reading.headroom.resets_at = earliest_reset;
        reading
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tier {
    Subscription,
    Unread,
    Free,
    PayAsYouGo,
    Local,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Outcomes {
    pub passes: u32,
    pub runs: u32,
}

impl Outcomes {
    pub(crate) fn pass_rate(self) -> f64 {
        (f64::from(self.passes) + 2.0) / (f64::from(self.runs) + 3.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Candidate {
    pub engine: String,
    pub model: String,
    pub effort: String,
    pub tier: Tier,
    pub headroom: QuotaHeadroom,
    pub burn_ratio: f64,
    pub outcomes: Outcomes,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Routed {
    pub index: usize,
    pub route_reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Conflict {
    pub earliest_resets_at: Option<i64>,
}

const ALPHA: f64 = 1.0;
const BETA: f64 = 1.0;

fn score(candidate: &Candidate) -> f64 {
    let h = candidate.headroom.remaining_pct / 100.0;
    let paced = (h / candidate.burn_ratio.max(1.0)).clamp(0.0, 1.0);
    candidate.outcomes.pass_rate() * paced.powf(ALPHA)
        / candidate.headroom.cost_weight.max(f64::EPSILON).powf(BETA)
}

fn eligible(class: WorkClass, candidate: &Candidate) -> bool {
    candidate.headroom.remaining_pct / 100.0 > class.reserve_floor()
        && candidate.outcomes.pass_rate() >= class.min_pass_rate()
}

pub(crate) fn auto_route(class: WorkClass, candidates: &[Candidate]) -> Result<Routed, Conflict> {
    for tier in [
        Tier::Subscription,
        Tier::Unread,
        Tier::Free,
        Tier::PayAsYouGo,
        Tier::Local,
    ] {
        let best = candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.tier == tier && eligible(class, c))
            .reduce(|best, next| {
                if score(next.1).total_cmp(&score(best.1)).is_gt() {
                    next
                } else {
                    best
                }
            });
        if let Some((index, c)) = best {
            let why = match tier {
                Tier::Free => "every plan is out, so a free model",
                Tier::Unread => "no limit reading yet, so after every engine with one",
                _ => "highest pass rate with headroom, cheapest tier",
            };
            let route_reason = format!("{} {} {}: {why}", c.engine, c.model, c.effort);
            return Ok(Routed {
                index,
                route_reason,
            });
        }
    }
    Err(Conflict {
        earliest_resets_at: candidates.iter().map(|c| c.headroom.resets_at).min(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            outcomes: Outcomes { passes, runs: 10 },
        }
    }

    #[test]
    fn ar2_a_window_burning_faster_than_its_elapsed_share_raises_the_burn_ratio() {
        let w = Window {
            used_pct: 60.0,
            resets_at: 1_000 + 500,
            window_secs: 1_000,
        };
        let r = Reading::from_windows(&[w], 1_000, 2.0);
        assert!((r.headroom.remaining_pct - 40.0).abs() < 1e-9);
        assert!((r.burn_ratio - 1.2).abs() < 1e-9);
        assert_eq!(r.headroom.resets_at, 1_500);
        assert_eq!(
            Reading::from_windows(&[], 1_000, 2.0),
            Reading::unknown(2.0)
        );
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
    fn ar1_auto_picks_the_highest_scoring_eligible_candidate() {
        let pool = [
            cand("big", Tier::Subscription, 80.0, 5.0, 1.0, 9),
            cand("mid", Tier::Subscription, 80.0, 2.0, 1.0, 8),
            cand("bad", Tier::Subscription, 80.0, 0.5, 1.0, 0),
        ];
        let routed = auto_route(WorkClass::JobBuild, &pool).unwrap();
        assert_eq!(routed.index, 1);
        assert!(routed.route_reason.contains("mid"));
        assert!(!routed.route_reason.contains('$'));
        assert!(!routed.route_reason.contains('%'));
    }

    #[test]
    fn ar2_a_scout_leaves_a_frontier_pool_below_its_reserve_floor() {
        let pool = [
            cand("frontier", Tier::Subscription, 20.0, 5.0, 1.0, 10),
            cand("cheap", Tier::Subscription, 90.0, 1.0, 1.0, 6),
        ];
        assert_eq!(auto_route(WorkClass::Scout, &pool).unwrap().index, 1);
    }

    #[test]
    fn ar2_a_door_may_use_the_reserve_a_scout_may_not() {
        let pool = [cand("frontier", Tier::Subscription, 20.0, 5.0, 1.0, 10)];
        assert_eq!(auto_route(WorkClass::Door, &pool).unwrap().index, 0);
        assert!(auto_route(WorkClass::Scout, &pool).is_err());
    }

    #[test]
    fn ar2_a_burning_pool_scores_lower_than_a_paced_one() {
        let pool = [
            cand("burning", Tier::Subscription, 80.0, 1.0, 3.0, 8),
            cand("paced", Tier::Subscription, 80.0, 1.0, 1.0, 8),
        ];
        assert_eq!(auto_route(WorkClass::Fix, &pool).unwrap().index, 1);
    }

    #[test]
    fn ar2_no_candidate_falls_back_then_conflicts_with_the_earliest_reset() {
        let pool = [
            cand("sub", Tier::Subscription, 10.0, 1.0, 1.0, 8),
            cand("api", Tier::PayAsYouGo, 100.0, 9.0, 1.0, 8),
            cand("local", Tier::Local, 100.0, 0.1, 1.0, 8),
        ];
        assert_eq!(auto_route(WorkClass::Scout, &pool).unwrap().index, 1);
        assert_eq!(
            auto_route(WorkClass::Scout, &pool[..1]),
            Err(Conflict {
                earliest_resets_at: Some(18)
            })
        );
        assert_eq!(
            auto_route(WorkClass::Scout, &[pool[0].clone(), pool[2].clone()])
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
        assert_eq!(auto_route(WorkClass::JobBuild, &pool).unwrap().index, 0);
    }

    #[test]
    fn ar4_auto_route_is_deterministic_and_under_one_millisecond() {
        let pool = [
            cand("a", Tier::Subscription, 80.0, 2.0, 1.0, 8),
            cand("b", Tier::Subscription, 60.0, 1.0, 1.0, 7),
        ];
        let first = auto_route(WorkClass::JobBuild, &pool);
        let start = std::time::Instant::now();
        let again = auto_route(WorkClass::JobBuild, &pool);
        assert!(start.elapsed() < std::time::Duration::from_millis(1));
        assert_eq!(first, again);
    }

    #[test]
    fn ar9_a_free_model_is_not_picked_while_a_plan_model_has_headroom() {
        let pool = [
            cand("free", Tier::Free, 100.0, 0.1, 1.0, 10),
            cand("plan", Tier::Subscription, 30.0, 5.0, 1.0, 6),
        ];
        assert_eq!(auto_route(WorkClass::Fix, &pool).unwrap().index, 1);
    }

    #[test]
    fn ar9_a_free_model_is_picked_when_every_plan_is_out() {
        let pool = [
            cand("plan", Tier::Subscription, 0.0, 5.0, 1.0, 10),
            cand("free", Tier::Free, 100.0, 0.1, 1.0, 6),
            cand("api", Tier::PayAsYouGo, 100.0, 9.0, 1.0, 10),
        ];
        let routed = auto_route(WorkClass::Fix, &pool).unwrap();
        assert_eq!(routed.index, 1);
        assert!(routed.route_reason.contains("every plan is out"));
    }

    #[test]
    fn ar9_the_door_goes_to_a_plan_model_not_a_free_one() {
        let pool = [
            cand("free", Tier::Free, 100.0, 0.1, 1.0, 10),
            cand("plan", Tier::Subscription, 20.0, 5.0, 1.0, 6),
        ];
        assert_eq!(auto_route(WorkClass::Door, &pool).unwrap().index, 1);
    }

    #[test]
    fn ar9_the_scoring_rule_is_unchanged_within_a_tier() {
        let pool = [
            cand("a", Tier::Free, 80.0, 5.0, 1.0, 9),
            cand("b", Tier::Free, 80.0, 2.0, 1.0, 8),
        ];
        assert_eq!(auto_route(WorkClass::JobBuild, &pool).unwrap().index, 1);
    }

    #[test]
    fn ar8_an_engine_with_no_reading_sorts_after_every_engine_with_one() {
        let pool = [
            cand("unread", Tier::Unread, 100.0, 0.1, 1.0, 10),
            cand("read", Tier::Subscription, 30.0, 5.0, 1.0, 6),
        ];
        assert_eq!(auto_route(WorkClass::Fix, &pool).unwrap().index, 1);
        assert_eq!(auto_route(WorkClass::Fix, &pool[..1]).unwrap().index, 0);
    }
}
