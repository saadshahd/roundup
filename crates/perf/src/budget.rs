use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const REGRESSION: f64 = 0.10;

#[derive(Debug, Clone, Deserialize)]
pub struct Budget {
    pub limit: Option<f64>,
    #[serde(default)]
    pub noise: f64,
    #[serde(default)]
    pub baseline: BTreeMap<String, f64>,
    #[serde(default)]
    pub max_load_per_cpu: BTreeMap<String, f64>,
}

pub type Budgets = BTreeMap<String, Budget>;

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub os: String,
    #[serde(default)]
    pub class: Option<crate::machine::Class>,
    pub cpus: usize,
    pub runs: usize,
    pub loads: Vec<f64>,
    pub metrics: BTreeMap<String, f64>,
    pub per_run: BTreeMap<String, Vec<f64>>,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, PartialEq)]
pub enum Miss {
    OverLimit { limit: f64 },
    Regressed { baseline: f64, ceiling: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skipped {
    pub metric: String,
    pub load_per_cpu: f64,
    pub max_load_per_cpu: f64,
}

#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub misses: Vec<(String, Miss)>,
    pub skipped: Vec<Skipped>,
}

fn over_limit(value: f64, budget: &Budget) -> Option<Miss> {
    budget
        .limit
        .filter(|&limit| value > limit)
        .map(|limit| Miss::OverLimit { limit })
}

pub fn judge(value: f64, budget: &Budget, os: &str) -> Option<Miss> {
    if let Some(miss) = over_limit(value, budget) {
        return Some(miss);
    }

    let baseline = *budget.baseline.get(os)?;
    let ceiling = baseline * (1.0 + REGRESSION) + budget.noise;

    (value > ceiling).then_some(Miss::Regressed { baseline, ceiling })
}

pub fn load_per_cpu(loads: &[f64], cpus: usize) -> f64 {
    median(loads) / cpus as f64
}

pub fn judge_all(result: &Report, budgets: &Budgets) -> Result<Outcome, crate::Error> {
    if result.loads.is_empty() {
        return Err(crate::Error::NoLoads);
    }

    if let Some(name) = budgets.keys().find(|name| {
        !result.metrics.contains_key(*name) && !crate::felt::APP_OBSERVED.contains(&name.as_str())
    }) {
        return Err(crate::Error::UnmeasuredBudget(name.clone()));
    }

    let baseline_key = result
        .class
        .as_ref()
        .map_or(result.os.as_str(), |class| class.key.as_str());
    let per_cpu = load_per_cpu(&result.loads, result.cpus);
    let mut misses = Vec::new();
    let mut skipped = Vec::new();

    for (name, value) in &result.metrics {
        let Some(budget) = budgets.get(name) else {
            continue;
        };

        match budget.max_load_per_cpu.get(&result.os) {
            Some(&max) if per_cpu > max => {
                skipped.push(Skipped {
                    metric: name.clone(),
                    load_per_cpu: per_cpu,
                    max_load_per_cpu: max,
                });

                if let Some(miss) = over_limit(*value, budget) {
                    misses.push((name.clone(), miss));
                }
            }
            _ => {
                if let Some(miss) = judge(*value, budget, baseline_key) {
                    misses.push((name.clone(), miss));
                }
            }
        }
    }

    Ok(Outcome { misses, skipped })
}

pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();

    sorted.sort_by(f64::total_cmp);

    let mid = sorted.len() / 2;

    let at = |i: usize| sorted.get(i).copied().unwrap_or(f64::NAN);

    if sorted.len() % 2 == 1 {
        at(mid)
    } else {
        (at(mid.wrapping_sub(1)) + at(mid)) / 2.0
    }
}
