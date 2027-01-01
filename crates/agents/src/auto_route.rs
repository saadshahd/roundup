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

    pub(crate) fn reserve_floor(self) -> f64 {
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

pub(crate) const SHORT_WINDOW_SECS: i64 = 24 * 60 * 60;
pub(crate) const SHORT_FLOOR: f64 = 0.05;
const SURPLUS_TIE_BAND: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormalizedWindow {
    pub used_pct: f64,
    pub remaining_frac: f64,
    pub time_left_frac: f64,
    pub surplus: f64,
    pub resets_at: i64,
    pub window_secs: i64,
    pub is_short: bool,
}

impl Window {
    pub(crate) fn is_short(self) -> bool {
        self.window_secs > 0 && self.window_secs <= SHORT_WINDOW_SECS
    }

    pub(crate) fn normalized(self, now: i64) -> NormalizedWindow {
        if self.resets_at <= now {
            return NormalizedWindow {
                used_pct: 0.0,
                remaining_frac: 1.0,
                time_left_frac: 1.0,
                surplus: 0.0,
                resets_at: self.resets_at,
                window_secs: self.window_secs,
                is_short: self.is_short(),
            };
        }
        let used_pct = self.used_pct.clamp(0.0, 100.0);
        let remaining_frac = (100.0 - used_pct) / 100.0;
        let time_left_frac = if self.window_secs > 0 {
            ((self.resets_at - now) as f64 / self.window_secs as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        NormalizedWindow {
            used_pct,
            remaining_frac,
            time_left_frac,
            surplus: remaining_frac - time_left_frac,
            resets_at: self.resets_at,
            window_secs: self.window_secs,
            is_short: self.is_short(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub headroom: QuotaHeadroom,
    pub burn_ratio: f64,
    pub read_at: Option<i64>,
    pub window_secs: i64,
    pub windows: Vec<Window>,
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
            windows: Vec::new(),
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
        reading.windows = windows.to_vec();
        let mut worst_long: Option<NormalizedWindow> = None;
        let mut worst_short: Option<NormalizedWindow> = None;
        let better_worst = |cur: Option<NormalizedWindow>, next: NormalizedWindow| match cur {
            None => next,
            Some(prev) => {
                if next.used_pct > prev.used_pct
                    || ((next.used_pct - prev.used_pct).abs() < f64::EPSILON
                        && next.resets_at < prev.resets_at)
                {
                    next
                } else {
                    prev
                }
            }
        };
        for w in windows {
            let n = w.normalized(now);
            if n.is_short {
                worst_short = Some(better_worst(worst_short, n));
                continue;
            }
            let elapsed = 1.0 - n.time_left_frac;
            let burn = n.used_pct / 100.0 / elapsed.max(0.05);
            reading.burn_ratio = reading.burn_ratio.max(burn);
            worst_long = Some(better_worst(worst_long, n));
        }
        if let Some(long) = worst_long.or(worst_short) {
            reading.headroom.remaining_pct = long.remaining_frac * 100.0;
            reading.headroom.resets_at = long.resets_at;
            reading.window_secs = long.window_secs;
        }
        reading
    }

    pub(crate) fn shown(&self, now: i64) -> (f64, i64, i64) {
        self.windows
            .iter()
            .map(|w| w.normalized(now))
            .filter(|n| n.is_short && n.remaining_frac <= SHORT_FLOOR)
            .max_by_key(|n| n.resets_at)
            .map_or(
                (
                    self.headroom.remaining_pct,
                    self.headroom.resets_at,
                    self.window_secs,
                ),
                |n| (n.remaining_frac * 100.0, n.resets_at, n.window_secs),
            )
    }

    #[cfg(test)]
    pub(crate) fn surplus(&self, now: i64) -> Option<f64> {
        self.windows
            .iter()
            .map(|w| w.normalized(now))
            .filter(|n| !n.is_short)
            .map(|n| n.surplus)
            .fold(None, |acc: Option<f64>, s| {
                Some(acc.map_or(s, |cur| cur.min(s)))
            })
    }

    #[cfg(test)]
    pub(crate) fn burst(&self, now: i64) -> Option<(f64, i64)> {
        self.windows
            .iter()
            .map(|w| w.normalized(now))
            .filter(|n| n.is_short)
            .reduce(|worst, next| {
                if next.used_pct > worst.used_pct
                    || ((next.used_pct - worst.used_pct).abs() < f64::EPSILON
                        && next.resets_at < worst.resets_at)
                {
                    next
                } else {
                    worst
                }
            })
            .map(|n| (n.remaining_frac * 100.0, n.resets_at))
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
    pub windows: Vec<Window>,
    pub exhausted_until: Option<i64>,
    pub last_resort: bool,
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

pub(crate) fn has_headroom(class: WorkClass, candidate: &Candidate, now: i64) -> bool {
    if candidate.exhausted_until.is_some_and(|until| until > now) {
        return false;
    }
    if candidate.windows.is_empty() {
        return candidate.headroom.remaining_pct / 100.0 > class.reserve_floor();
    }
    let long_floor = class.reserve_floor();
    candidate.windows.iter().all(|w| {
        let n = w.normalized(now);
        let floor = if n.is_short { SHORT_FLOOR } else { long_floor };
        n.remaining_frac > floor
    })
}

pub(crate) fn is_reserved(candidate: &Candidate, now: i64) -> bool {
    if candidate.exhausted_until.is_some_and(|until| until > now) {
        return false;
    }
    if candidate.windows.is_empty() {
        return candidate.headroom.remaining_pct > 0.0;
    }
    candidate
        .windows
        .iter()
        .all(|w| w.normalized(now).remaining_frac > 0.0)
}

pub(crate) fn remaining_pct(candidate: &Candidate, now: i64) -> f64 {
    let min_long = candidate
        .windows
        .iter()
        .map(|w| w.normalized(now))
        .filter(|n| !n.is_short)
        .map(|n| n.remaining_frac * 100.0)
        .fold(None, |acc: Option<f64>, p| {
            Some(acc.map_or(p, |cur| cur.min(p)))
        });
    let min_short = candidate
        .windows
        .iter()
        .map(|w| w.normalized(now))
        .filter(|n| n.is_short)
        .map(|n| n.remaining_frac * 100.0)
        .fold(None, |acc: Option<f64>, p| {
            Some(acc.map_or(p, |cur| cur.min(p)))
        });
    min_long
        .or(min_short)
        .unwrap_or(candidate.headroom.remaining_pct)
}

pub(crate) fn blocking_resets_at(class: WorkClass, candidate: &Candidate, now: i64) -> Option<i64> {
    let mut back: Option<i64> = None;
    let mut bump = |at: i64| {
        back = Some(back.map_or(at, |cur| cur.max(at)));
    };
    if let Some(until) = candidate.exhausted_until.filter(|&until| until > now) {
        bump(until);
    }
    if candidate.windows.is_empty() {
        if candidate.headroom.remaining_pct / 100.0 <= class.reserve_floor() {
            bump(candidate.headroom.resets_at);
        }
    } else {
        let long_floor = class.reserve_floor();
        for w in &candidate.windows {
            let n = w.normalized(now);
            let floor = if n.is_short { SHORT_FLOOR } else { long_floor };
            if n.remaining_frac <= floor {
                bump(n.resets_at);
            }
        }
    }
    back
}

pub(crate) fn earliest_blocker(
    class: WorkClass,
    candidates: &[Candidate],
    now: i64,
) -> Option<(usize, i64)> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.outcomes.pass_rate() >= class.min_pass_rate())
        .filter_map(|(i, c)| blocking_resets_at(class, c, now).map(|at| (i, at)))
        .min_by_key(|(_, at)| *at)
}

pub(crate) fn candidate_surplus(candidate: &Candidate, now: i64) -> f64 {
    let mut min_surplus = f64::INFINITY;
    for w in &candidate.windows {
        let n = w.normalized(now);
        if !n.is_short {
            min_surplus = min_surplus.min(n.surplus);
        }
    }
    if min_surplus.is_finite() {
        min_surplus
    } else {
        0.0
    }
}

fn eligible(class: WorkClass, candidate: &Candidate, now: i64) -> bool {
    has_headroom(class, candidate, now) && candidate.outcomes.pass_rate() >= class.min_pass_rate()
}

fn order_rank(order: &[String], engine: &str) -> usize {
    order
        .iter()
        .position(|e| e == engine)
        .unwrap_or(order.len())
}

fn best_by_score<'a>(
    pool: impl Iterator<Item = (usize, &'a Candidate)>,
) -> Option<(usize, &'a Candidate)> {
    pool.reduce(|best, next| {
        if score(next.1).total_cmp(&score(best.1)).is_gt() {
            next
        } else {
            best
        }
    })
}

fn best_in_band<'a>(
    order: &[String],
    pool: &[(usize, &'a Candidate)],
) -> Option<(usize, &'a Candidate)> {
    pool.iter().copied().min_by(|(ai, a), (bi, b)| {
        order_rank(order, &a.engine)
            .cmp(&order_rank(order, &b.engine))
            .then_with(|| b.outcomes.pass_rate().total_cmp(&a.outcomes.pass_rate()))
            .then_with(|| a.headroom.cost_weight.total_cmp(&b.headroom.cost_weight))
            .then_with(|| ai.cmp(bi))
    })
}

fn best_in_order<'a>(
    order: &[String],
    pool: &[(usize, &'a Candidate)],
) -> Option<(usize, &'a Candidate)> {
    let best_rank = pool
        .iter()
        .map(|(_, c)| order_rank(order, &c.engine))
        .min()?;
    best_by_score(
        pool.iter()
            .copied()
            .filter(|(_, c)| order_rank(order, &c.engine) == best_rank),
    )
}

fn routed(order: &[String], index: usize, c: &Candidate) -> Routed {
    let why = match c.tier {
        Tier::Free => "every plan is out, so a free model",
        Tier::Unread => "no limit reading yet, so it keeps its place in your order",
        _ if c.last_resort && order.len() > 1 => {
            "no other engine can start, so the last in your order"
        }
        Tier::Subscription => "most headroom ahead of its reset",
        Tier::PayAsYouGo | Tier::Local => "every plan is out, so a fallback model",
    };
    Routed {
        index,
        route_reason: format!("{} {} {}: {why}", c.engine, c.model, c.effort),
    }
}

pub(crate) fn auto_route(
    class: WorkClass,
    order: &[String],
    candidates: &[Candidate],
    now: i64,
) -> Result<Routed, Conflict> {
    let eligible_all: Vec<(usize, &Candidate)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| eligible(class, c, now))
        .collect();

    let primary_read: Vec<(usize, &Candidate)> = eligible_all
        .iter()
        .copied()
        .filter(|(_, c)| c.tier == Tier::Subscription && !c.last_resort)
        .collect();
    let best_read = if primary_read.is_empty() {
        None
    } else {
        let max_surplus = primary_read
            .iter()
            .map(|(_, c)| candidate_surplus(c, now))
            .fold(f64::NEG_INFINITY, f64::max);
        let in_band: Vec<(usize, &Candidate)> = primary_read
            .into_iter()
            .filter(|(_, c)| candidate_surplus(c, now) >= max_surplus - SURPLUS_TIE_BAND - 1e-9)
            .collect();
        best_in_band(order, &in_band)
    };

    let primary_unread: Vec<(usize, &Candidate)> = eligible_all
        .iter()
        .copied()
        .filter(|(_, c)| c.tier == Tier::Unread && !c.last_resort)
        .collect();
    let first_unread = best_in_band(order, &primary_unread);

    let chosen = match (best_read, first_unread) {
        (Some(read), Some(unread)) => {
            if order_rank(order, &unread.1.engine) < order_rank(order, &read.1.engine) {
                Some(unread)
            } else {
                Some(read)
            }
        }
        (Some(read), None) => Some(read),
        (None, Some(unread)) => Some(unread),
        (None, None) => None,
    };
    if let Some((index, c)) = chosen {
        return Ok(routed(order, index, c));
    }

    let last_resort_sub: Vec<(usize, &Candidate)> = eligible_all
        .iter()
        .copied()
        .filter(|(_, c)| c.tier == Tier::Subscription && c.last_resort)
        .collect();
    if let Some((index, c)) = best_in_order(order, &last_resort_sub) {
        return Ok(routed(order, index, c));
    }

    let free: Vec<(usize, &Candidate)> = eligible_all
        .iter()
        .copied()
        .filter(|(_, c)| c.tier == Tier::Free)
        .collect();
    if let Some((index, c)) = best_in_order(order, &free) {
        return Ok(routed(order, index, c));
    }

    for tier in [Tier::PayAsYouGo, Tier::Local] {
        if let Some((index, c)) =
            best_by_score(eligible_all.iter().copied().filter(|(_, c)| c.tier == tier))
        {
            return Ok(routed(order, index, c));
        }
    }

    Err(Conflict {
        earliest_resets_at: earliest_blocker(class, candidates, now).map(|(_, at)| at),
    })
}

#[cfg(test)]
#[path = "auto_route_tests.rs"]
mod tests;
