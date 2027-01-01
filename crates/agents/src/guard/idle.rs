use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use contracts::guard::Program;

use super::marks::Proc;
use super::{Kill, Reading};

const GRACE: Duration = Duration::from_secs(2);
const REFUSED_AFTER: Duration = Duration::from_secs(1);
const SHARE_PERCENT: u64 = 2;

pub struct Tree {
    pub agent: String,
    pub root: u32,
    pub start: u64,
    pub procs: Vec<(u32, String)>,
    pub browser: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Listen,
    Established,
}

pub struct Socket {
    pub pids: Vec<u32>,
    pub port: u16,
    pub state: State,
}

pub struct Helper {
    pub program: Program,
    pub root: u32,
    pub start: u64,
    pub connected: bool,
    pub cpu: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Helped {
    Stopped(Program),
    Refused(Vec<Program>),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub kills: Vec<(u32, Kill)>,
    pub helped: Vec<Helped>,
    pub pending: bool,
}

fn is_browser(p: &Proc) -> bool {
    let lower = |text: &str| text.to_lowercase().contains("chrom");
    lower(&p.name)
        || p.exe
            .as_deref()
            .is_some_and(|e| lower(&e.to_string_lossy()))
}

pub fn left_trees(
    procs: &[Proc],
    readings: &[Reading],
    live: &HashSet<String>,
    programs: &HashSet<u32>,
    leads_session: impl Fn(u32) -> bool,
) -> Vec<Tree> {
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    let mut children: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in procs {
        if let Some(parent) = p.parent {
            children.entry(parent).or_default().push(p);
        }
    }
    let under_program = |pid: u32| {
        let mut at = by_pid.get(&pid).and_then(|p| p.parent);
        for _ in 0..procs.len() {
            match at {
                Some(parent) if programs.contains(&parent) => return true,
                Some(parent) => at = by_pid.get(&parent).and_then(|p| p.parent),
                None => return false,
            }
        }
        false
    };
    let candidates: HashMap<u32, &str> = readings
        .iter()
        .filter(|r| !programs.contains(&r.pid))
        .filter_map(|r| Some((r.pid, r.agent.as_deref()?)))
        .filter(|(_, agent)| live.contains(*agent))
        .filter(|(pid, _)| !under_program(*pid) || leads_session(*pid))
        .collect();
    let mut trees = Vec::new();
    for (pid, agent) in &candidates {
        let Some(root) = by_pid.get(pid) else {
            continue;
        };
        if root
            .parent
            .is_some_and(|parent| candidates.contains_key(&parent))
        {
            continue;
        }
        let mut members = vec![*root];
        let mut seen: HashSet<u32> = HashSet::from([root.pid]);
        let mut next = 0;
        while let Some(member) = members.get(next).copied() {
            next += 1;
            for below in children.get(&member.pid).into_iter().flatten() {
                if seen.insert(below.pid) {
                    members.push(below);
                }
            }
        }
        if members.iter().any(|p| programs.contains(&p.pid)) {
            continue;
        }
        trees.push(Tree {
            agent: (*agent).to_owned(),
            root: root.pid,
            start: root.start,
            browser: members.iter().any(|p| is_browser(p)),
            procs: members.iter().map(|p| (p.pid, p.name.clone())).collect(),
        });
    }
    trees.sort_by_key(|tree| tree.root);
    trees
}

pub fn helper(tree: Tree, sockets: &[Socket], cpu: u64, user: String) -> Option<Helper> {
    let mut pids: Vec<u32> = tree.procs.iter().map(|(pid, _)| *pid).collect();
    pids.sort_unstable();
    let listening: Vec<&Socket> = sockets
        .iter()
        .filter(|s| s.state == State::Listen && s.pids.iter().any(|pid| pids.contains(pid)))
        .collect();
    let first = listening.iter().min_by_key(|s| s.port);
    if !tree.browser && first.is_none() {
        return None;
    }
    let name = first
        .and_then(|s| {
            tree.procs
                .iter()
                .find(|(pid, _)| s.pids.contains(pid))
                .map(|(_, name)| name.clone())
        })
        .or_else(|| tree.procs.first().map(|(_, name)| name.clone()))
        .unwrap_or_default();
    let connected = sockets
        .iter()
        .any(|s| s.state == State::Established && listening.iter().any(|l| l.port == s.port));
    Some(Helper {
        program: Program {
            name,
            port: first.map(|s| s.port),
            user,
            agent: tree.agent,
            pids,
        },
        root: tree.root,
        start: tree.start,
        connected,
        cpu,
    })
}

struct Watch {
    pids: Vec<u32>,
    cpu: u64,
    at: Instant,
    since: Instant,
}

struct Ending {
    program: Program,
    termed: Instant,
    forced: Option<Instant>,
    refused: bool,
}

pub struct Idle {
    window: Duration,
    last: Option<Instant>,
    watching: HashMap<(u32, u64), Watch>,
    ending: HashMap<(u32, u64), Ending>,
}

impl Idle {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            last: None,
            watching: HashMap::new(),
            ending: HashMap::new(),
        }
    }

    pub fn due(&self, now: Instant) -> bool {
        self.last
            .is_none_or(|at| now.duration_since(at) >= self.window / 10)
    }

    pub fn step(
        &mut self,
        helpers: Option<Vec<Helper>>,
        running: &HashSet<u32>,
        now: Instant,
    ) -> Verdict {
        let mut verdict = Verdict::default();
        if let Some(helpers) = helpers {
            self.last = Some(now);
            self.watch(helpers, now, &mut verdict);
        }
        self.settle(running, now, &mut verdict);
        verdict.pending = self.ending.values().any(|e| !e.refused);
        verdict
    }

    fn watch(&mut self, helpers: Vec<Helper>, now: Instant, verdict: &mut Verdict) {
        let keys: HashSet<(u32, u64)> = helpers.iter().map(|h| (h.root, h.start)).collect();
        self.watching.retain(|key, _| keys.contains(key));
        for h in helpers {
            let key = (h.root, h.start);
            if self.ending.contains_key(&key) {
                continue;
            }
            let watch = self.watching.entry(key).or_insert_with(|| Watch {
                pids: h.program.pids.clone(),
                cpu: h.cpu,
                at: now,
                since: now,
            });
            let wall = u64::try_from(now.duration_since(watch.at).as_millis()).unwrap_or(u64::MAX);
            let grew = h.cpu.saturating_sub(watch.cpu);
            let busy = h.connected
                || watch.pids != h.program.pids
                || grew.saturating_mul(100) >= wall.saturating_mul(SHARE_PERCENT);
            if wall > 0 && busy {
                watch.since = now;
            }
            watch.pids.clone_from(&h.program.pids);
            watch.cpu = h.cpu;
            watch.at = now;
            if now.duration_since(watch.since) >= self.window {
                self.watching.remove(&key);
                verdict
                    .kills
                    .extend(h.program.pids.iter().map(|pid| (*pid, Kill::Term)));
                self.ending.insert(
                    key,
                    Ending {
                        program: h.program,
                        termed: now,
                        forced: None,
                        refused: false,
                    },
                );
            }
        }
    }

    fn settle(&mut self, running: &HashSet<u32>, now: Instant, verdict: &mut Verdict) {
        let mut changed = false;
        let mut done = Vec::new();
        for (key, ending) in &mut self.ending {
            ending.program.pids.retain(|pid| running.contains(pid));
            if ending.program.pids.is_empty() {
                done.push(*key);
                continue;
            }
            match ending.forced {
                None if now.duration_since(ending.termed) >= GRACE => {
                    verdict
                        .kills
                        .extend(ending.program.pids.iter().map(|pid| (*pid, Kill::Force)));
                    ending.forced = Some(now);
                }
                Some(at) if !ending.refused && now.duration_since(at) >= REFUSED_AFTER => {
                    ending.refused = true;
                    changed = true;
                }
                _ => {}
            }
        }
        for key in done {
            if let Some(ending) = self.ending.remove(&key) {
                if ending.refused {
                    changed = true;
                } else {
                    verdict.helped.push(Helped::Stopped(ending.program));
                }
            }
        }
        if changed {
            let mut refused: Vec<(&(u32, u64), &Ending)> =
                self.ending.iter().filter(|(_, e)| e.refused).collect();
            refused.sort_by_key(|(key, _)| **key);
            verdict.helped.push(Helped::Refused(
                refused
                    .into_iter()
                    .map(|(_, e)| e.program.clone())
                    .collect(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const MIN: Duration = Duration::from_secs(60);

    fn proc(pid: u32, parent: u32, name: &str) -> Proc {
        Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: name.into(),
            memory: 1,
            exe: Some(PathBuf::from(format!("/bin/{name}"))),
            args: vec![],
            age: 1000,
        }
    }

    fn reading(pid: u32, agent: &str, name: &str) -> Reading {
        Reading {
            pid,
            start: 1,
            agent: Some(agent.into()),
            memory: 1,
            name: name.into(),
            protected: name == "claude",
            orphan: false,
        }
    }

    fn listen(pid: u32, port: u16) -> Socket {
        Socket {
            pids: vec![pid],
            port,
            state: State::Listen,
        }
    }

    struct World {
        procs: Vec<Proc>,
        readings: Vec<Reading>,
        sockets: Vec<Socket>,
    }

    fn world(minute: u64) -> World {
        let mut procs = vec![
            proc(99, 1, "zsh"),
            proc(10, 99, "claude"),
            proc(11, 10, "sh"),
            proc(12, 11, "vite"),
            proc(20, 1, "agent-browser"),
            proc(21, 20, "Google Chrome for Testing"),
            proc(30, 1, "node"),
            proc(40, 1, "python"),
            proc(50, 1, "ruby"),
            proc(60, 1, "Google Chrome"),
            proc(70, 1, "node"),
            proc(80, 1, "node"),
            proc(90, 1, "sleep"),
            proc(100, 1, "serve"),
            proc(110, 1, "opencode"),
            proc(111, 110, "serve"),
            proc(112, 1, "serve"),
        ];
        if minute == 5 {
            procs.push(proc(51, 50, "ruby"));
        }
        let mut readings = vec![
            reading(99, "1", "zsh"),
            reading(10, "1", "claude"),
            reading(11, "1", "sh"),
            reading(12, "1", "vite"),
            reading(20, "1", "agent-browser"),
            reading(21, "1", "Google Chrome for Testing"),
            reading(30, "1", "node"),
            reading(40, "1", "python"),
            reading(50, "1", "ruby"),
            reading(80, "2", "node"),
            reading(90, "1", "sleep"),
            reading(100, "1", "serve"),
            reading(110, "3", "opencode"),
            reading(111, "3", "serve"),
            reading(112, "3", "serve"),
        ];
        if minute == 5 {
            readings.push(reading(51, "1", "ruby"));
        }
        let mut sockets = vec![
            listen(12, 3000),
            listen(20, 9222),
            listen(30, 4000),
            listen(40, 5000),
            listen(50, 6000),
            listen(60, 7000),
            listen(70, 8000),
            listen(80, 8100),
            listen(100, 8200),
            listen(110, 8300),
            listen(111, 8400),
            listen(112, 8500),
        ];
        sockets.push(Socket {
            pids: vec![30],
            port: 4000,
            state: State::Established,
        });
        World {
            procs,
            readings,
            sockets,
        }
    }

    fn evaluate(minute: u64) -> Vec<Helper> {
        let w = world(minute);
        let live = HashSet::from(["1".to_owned(), "3".to_owned()]);
        let programs = HashSet::from([10, 110]);
        left_trees(&w.procs, &w.readings, &live, &programs, |_| false)
            .into_iter()
            .filter_map(|tree| {
                let cpu = match tree.root {
                    40 => minute * MIN.as_millis() as u64 / 10,
                    _ => 5,
                };
                helper(tree, &w.sockets, cpu, "me".into())
            })
            .collect()
    }

    #[test]
    fn amg13_an_idle_helper_is_stopped_and_nothing_else() {
        let t0 = Instant::now();
        let mut idle = Idle::new(10 * MIN);
        let mut running: HashSet<u32> = [20, 21, 30, 40, 50, 51, 100, 110, 111, 112].into();
        let mut ended = Vec::new();
        for minute in 0..=10u32 {
            let now = t0 + MIN * minute;
            assert!(idle.due(now), "one evaluation a minute");
            let verdict = idle.step(Some(evaluate(u64::from(minute))), &running, now);
            ended.extend(verdict.kills);
            if minute < 10 {
                assert!(ended.is_empty(), "nothing ends before the window passes");
                assert!(!idle.due(now + MIN / 2));
            }
        }
        let names = |helpers: Vec<Helper>| -> Vec<String> {
            helpers.into_iter().map(|h| h.program.name).collect()
        };
        assert_eq!(
            names(evaluate(0)),
            ["agent-browser", "node", "python", "ruby", "serve", "serve"]
        );
        ended.sort_by_key(|kill| kill.0);
        assert_eq!(
            ended,
            vec![
                (20, Kill::Term),
                (21, Kill::Term),
                (100, Kill::Term),
                (112, Kill::Term)
            ],
            "only the idle helpers, the detached listener of a non-claude program among them: a connected one, a busy one, a changing one, a user's, another Daemon's, an ended Agent's, one holding nothing and the program tree are kept"
        );
        let now = t0 + MIN * 10;
        running.remove(&100);
        running.remove(&112);
        let early = idle.step(None, &running, now + GRACE / 2);
        assert_eq!(early.kills, vec![], "no SIGKILL before the grace");
        assert!(early.pending);
        assert!(
            matches!(
                early.helped.as_slice(),
                [Helped::Stopped(_), Helped::Stopped(_)]
            ),
            "a helper gone after SIGTERM is stopped"
        );
        let late = idle.step(None, &running, now + GRACE);
        let mut forced = late.kills;
        forced.sort_by_key(|kill| kill.0);
        assert_eq!(forced, vec![(20, Kill::Force), (21, Kill::Force)]);
        let refused = idle.step(None, &running, now + GRACE + REFUSED_AFTER);
        let Some(Helped::Refused(list)) = refused.helped.into_iter().next() else {
            panic!("a program that outlives SIGKILL is refused");
        };
        assert_eq!(list.len(), 1);
        assert_eq!(
            (
                list[0].name.as_str(),
                list[0].port,
                list[0].agent.as_str(),
                list[0].pids.clone()
            ),
            ("agent-browser", Some(9222), "1", vec![20, 21])
        );
        assert!(!refused.pending);
        let quiet = idle.step(None, &running, now + 10 * GRACE);
        assert_eq!(quiet, Verdict::default(), "the refusal is reported once");
        running.clear();
        let gone = idle.step(None, &running, now + 20 * GRACE);
        assert_eq!(gone.helped, vec![Helped::Refused(vec![])]);
    }
}
