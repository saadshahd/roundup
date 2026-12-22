use super::Measured;
use crate::Error;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub fn parse_footprint(raw: &str) -> Result<u64, Error> {
    let rows: Vec<_> = raw
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("phys_footprint:")
                .or_else(|| line.trim().strip_prefix("phys_footprint "))
        })
        .collect();
    if rows.len() != 1 {
        return Err(Error::Footprint(
            "missing/duplicate phys_footprint ledger".into(),
        ));
    }
    let words: Vec<_> = rows
        .first()
        .map(|row| row.split_whitespace().collect())
        .unwrap_or_default();
    let (number, unit) = match words[..] {
        [bytes] => {
            return bytes
                .parse::<u64>()
                .map_err(|_| Error::Footprint("invalid forced-byte phys_footprint ledger".into()));
        }
        [number, unit] => (number, unit),
        _ => {
            return Err(Error::Footprint(
                "unsupported phys_footprint value/unit".into(),
            ));
        }
    };
    let value: f64 = number
        .parse()
        .map_err(|_| Error::Footprint("invalid phys_footprint number".into()))?;
    let factor = match unit {
        "B" | "bytes" => 1.0,
        "K" | "KB" | "KiB" => 1024.0,
        "M" | "MB" | "MiB" => 1_048_576.0,
        "G" | "GB" | "GiB" => 1_073_741_824.0,
        _ => return Err(Error::Footprint("unsupported footprint unit".into())),
    };
    let bytes = value * factor;
    if !bytes.is_finite() || bytes < 0.0 || bytes >= u64::MAX as f64 || bytes.fract() != 0.0 {
        return Err(Error::Footprint("invalid phys_footprint bytes".into()));
    }
    Ok(bytes as u64)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Interval {
    pub start_s: f64,
    pub end_s: f64,
    pub cpu: BTreeMap<u32, f64>,
    pub idlew: BTreeMap<u32, u64>,
}

type Counters = (BTreeMap<u32, f64>, BTreeMap<u32, u64>);
pub fn parse_top(raw: &str) -> Result<Counters, Error> {
    let mut cpu = BTreeMap::new();
    let mut wakes = BTreeMap::new();
    let mut header = false;
    for line in raw.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.first() == Some(&"PID") {
            if header || fields != ["PID", "COMMAND", "%CPU", "IDLEW"] {
                return Err(Error::Top("unsupported top header/accounting".into()));
            }
            header = true;
        } else if header && !fields.is_empty() {
            let [first, .., cpu_field, wakes_field] = fields[..] else {
                return Err(Error::Top("incomplete top row".into()));
            };
            if fields.len() < 4 {
                return Err(Error::Top("incomplete top row".into()));
            }
            let pid: u32 = first
                .parse()
                .map_err(|_| Error::Top("invalid top PID".into()))?;
            let c: f64 = cpu_field
                .parse()
                .map_err(|_| Error::Top("invalid top CPU".into()))?;
            let w: u64 = wakes_field
                .parse()
                .map_err(|_| Error::Top("invalid top IDLEW interval count".into()))?;
            if !c.is_finite() || c < 0.0 || cpu.insert(pid, c).is_some() {
                return Err(Error::Top(format!("PID {pid}: invalid/duplicate top CPU")));
            }
            wakes.insert(pid, w);
        }
    }
    if !header || cpu.is_empty() {
        return Err(Error::Top("missing top sample/metrics".into()));
    }
    Ok((cpu, wakes))
}

pub(super) fn summarize(
    measured: &[Measured],
    intervals: &[Interval],
    memory: &BTreeMap<u32, u64>,
) -> Result<(f64, BTreeMap<u32, f64>, u64), Error> {
    let ids: BTreeSet<_> = measured.iter().map(|p| p.pid).collect();
    if ids.is_empty()
        || ids.len() != measured.len()
        || memory.keys().copied().collect::<BTreeSet<_>>() != ids
    {
        return Err(Error::Top("missing/duplicate PID footprint".into()));
    }
    let mut elapsed = 0.0;
    let mut cpu = 0.0;
    let mut wakes = BTreeMap::<u32, f64>::new();
    for interval in intervals {
        if !interval.start_s.is_finite()
            || !interval.end_s.is_finite()
            || interval.start_s != elapsed
            || interval.end_s <= interval.start_s
            || interval.end_s - interval.start_s > 2.5
        {
            return Err(Error::Top(
                "top sample gap, non-finite time or invalid interval".into(),
            ));
        }
        if interval.cpu.keys().copied().collect::<BTreeSet<_>>() != ids
            || interval.idlew.keys().copied().collect::<BTreeSet<_>>() != ids
        {
            return Err(Error::Top("top sample missing PID/metric".into()));
        }
        let dt = interval.end_s - interval.start_s;
        for pid in &ids {
            let (Some(&c), Some(&idle)) = (interval.cpu.get(pid), interval.idlew.get(pid)) else {
                return Err(Error::Top("top sample missing PID/metric".into()));
            };
            if !c.is_finite() || c < 0.0 {
                return Err(Error::Top(format!("PID {pid}: invalid CPU")));
            }
            cpu += c * dt;
            *wakes.entry(*pid).or_default() += idle as f64;
        }
        elapsed = interval.end_s;
    }
    if elapsed < 60.0 {
        return Err(Error::Top(
            "incomplete CPU/wake duration (requires 60 seconds after discarded initial sample)"
                .into(),
        ));
    }
    for rate in wakes.values_mut() {
        *rate /= elapsed;
    }
    let bytes = memory
        .values()
        .try_fold(0_u64, |n, v| n.checked_add(*v))
        .ok_or_else(|| Error::Top("footprint sum overflow".into()))?;
    Ok((cpu / elapsed, wakes, bytes))
}

#[derive(Default)]
pub struct TopSamples {
    block: String,
    current: Option<f64>,
    previous: Option<f64>,
    origin: Option<f64>,
    intervals: Vec<Interval>,
}
impl TopSamples {
    pub fn push(&mut self, at_s: f64, line: &str) -> Result<bool, Error> {
        if !at_s.is_finite() || at_s < 0.0 {
            return Err(Error::Top("invalid top receipt time".into()));
        }
        if line.starts_with("Processes:") {
            if let Some(current) = self.current {
                if at_s <= current {
                    return Err(Error::Top("top receipt time did not advance".into()));
                }
                if let Some(previous) = self.previous {
                    let (cpu, idlew) = parse_top(&self.block)?;
                    let origin = *self.origin.get_or_insert(previous);
                    self.intervals.push(Interval {
                        start_s: previous - origin,
                        end_s: current - origin,
                        cpu,
                        idlew,
                    });
                    if current - origin >= 60.0 {
                        return Ok(true);
                    }
                }
                self.previous = Some(current);
            }
            self.current = Some(at_s);
            self.block.clear();
        }
        self.block.push_str(line);
        self.block.push('\n');
        Ok(false)
    }
    pub fn finish(self) -> Result<Vec<Interval>, Error> {
        if self.intervals.last().is_none_or(|i| i.end_s < 60.0) {
            return Err(Error::Top("incomplete top sample duration".into()));
        }
        Ok(self.intervals)
    }
}
