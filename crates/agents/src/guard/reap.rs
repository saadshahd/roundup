use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::{Kill, Reading};

const GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reaped {
    pub kills: Vec<(u32, Kill)>,
    pub over: Vec<(String, usize)>,
}

#[derive(Default)]
pub struct Reaper {
    termed: HashMap<(u32, u64), (String, Instant)>,
    counts: HashMap<String, usize>,
    busy: bool,
}

impl Reaper {
    pub fn reap(&mut self, readings: &[Reading], live: &HashSet<String>, now: Instant) -> Reaped {
        self.busy = readings
            .iter()
            .any(|r| r.agent.as_ref().is_some_and(|agent| !live.contains(agent)));
        let running: HashSet<&str> = readings
            .iter()
            .filter(|r| r.protected && !r.orphan)
            .filter_map(|r| r.agent.as_deref())
            .collect();
        let left: Vec<(&Reading, &str)> = readings
            .iter()
            .filter_map(|r| Some((r, r.agent.as_deref()?)))
            .filter(|(r, agent)| {
                !live.contains(*agent) && (r.orphan || (!r.protected && !running.contains(agent)))
            })
            .collect();
        let keys: HashSet<(u32, u64)> = left.iter().map(|(r, _)| (r.pid, r.start)).collect();
        self.termed.retain(|key, _| keys.contains(key));
        let mut signals = Vec::new();
        for (r, agent) in left {
            match self.termed.get(&(r.pid, r.start)) {
                None => {
                    self.termed
                        .insert((r.pid, r.start), (agent.to_owned(), now));
                    *self.counts.entry(agent.to_owned()).or_default() += 1;
                    signals.push((r.pid, Kill::Term));
                }
                Some((_, at)) if now.duration_since(*at) >= GRACE => {
                    signals.push((r.pid, Kill::Force));
                }
                Some(_) => {}
            }
        }
        let open: HashSet<&str> = self.termed.values().map(|(a, _)| a.as_str()).collect();
        let mut over: Vec<(String, usize)> = self
            .counts
            .iter()
            .filter(|(agent, _)| !open.contains(agent.as_str()))
            .map(|(agent, n)| (agent.clone(), *n))
            .collect();
        over.sort();
        for (agent, _) in &over {
            self.counts.remove(agent);
        }
        Reaped {
            kills: signals,
            over,
        }
    }

    pub fn busy(&self) -> bool {
        self.busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::tests::{GB, reading};

    #[test]
    fn amg10_an_ended_agents_processes_get_term_then_kill() {
        let live: HashSet<String> = ["2".to_owned()].into();
        let readings = [
            reading(10, Some("1"), GB, "sh"),
            reading(11, Some("1"), GB, "sleep"),
            reading(20, Some("2"), GB, "sh"),
            reading(30, Some("3"), GB, "sleep"),
            reading(31, Some("3"), GB, "claude"),
            reading(40, None, GB, "zsh"),
        ];
        let mut reaper = Reaper::default();
        let t0 = Instant::now();
        let first = reaper.reap(&readings, &live, t0);
        assert_eq!(first.kills, vec![(10, Kill::Term), (11, Kill::Term)]);
        assert!(first.over.is_empty());
        let early = reaper.reap(&readings, &live, t0 + GRACE / 2);
        assert!(early.kills.is_empty(), "no KILL before the grace");
        let late = reaper.reap(&readings[1..], &live, t0 + GRACE);
        assert_eq!(late.kills, vec![(11, Kill::Force)]);
        let gone = reaper.reap(&readings[2..], &live, t0 + GRACE * 2);
        assert_eq!(
            gone,
            Reaped {
                kills: vec![],
                over: vec![("1".to_owned(), 2)]
            },
            "one count per Agent, once"
        );
        assert_eq!(
            reaper.reap(&readings[2..], &live, t0 + GRACE * 3),
            Reaped::default()
        );
    }

    #[test]
    fn amg12_an_orphans_claude_is_ended_and_any_other_claude_is_kept() {
        let orphan = |pid, agent, name| Reading {
            orphan: true,
            ..reading(pid, Some(agent), GB, name)
        };
        let live: HashSet<String> = ["2".to_owned()].into();
        let readings = [
            orphan(10, "1", "claude"),
            orphan(11, "1", "node"),
            reading(12, Some("1"), GB, "claude"),
            orphan(20, "2", "claude"),
            reading(30, Some("3"), GB, "claude"),
            reading(31, Some("3"), GB, "node"),
        ];
        let mut reaper = Reaper::default();
        let t0 = Instant::now();
        let first = reaper.reap(&readings, &live, t0);
        assert_eq!(first.kills, vec![(10, Kill::Term), (11, Kill::Term)]);
        let late = reaper.reap(&readings, &live, t0 + GRACE);
        assert_eq!(late.kills, vec![(10, Kill::Force), (11, Kill::Force)]);
    }

    #[test]
    fn amg10_a_reused_pid_is_termed_afresh() {
        let mut reaper = Reaper::default();
        let t0 = Instant::now();
        let first = [reading(10, Some("1"), GB, "sleep")];
        reaper.reap(&first, &HashSet::new(), t0);
        let reused = [Reading {
            start: 2,
            ..reading(10, Some("1"), GB, "sleep")
        }];
        let again = reaper.reap(&reused, &HashSet::new(), t0 + GRACE);
        assert_eq!(again.kills, vec![(10, Kill::Term)]);
    }
}
