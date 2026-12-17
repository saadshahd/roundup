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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tier {
    Subscription,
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
    for tier in [Tier::Subscription, Tier::PayAsYouGo, Tier::Local] {
        let best = candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.tier == tier && eligible(class, c))
            .max_by(|(_, a), (_, b)| score(a).total_cmp(&score(b)));
        if let Some((index, c)) = best {
            let route_reason = format!(
                "{} {} {}: highest pass rate with headroom, cheapest tier",
                c.engine, c.model, c.effort
            );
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
}
