use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::Reading;

const MARK: &str = "ROUNDUP_AGENT=";
const SOCKET: &str = "RUPD_SOCKET=";
pub const PROJECT_DATA: &str = "ROUNDUP_PROJECT_DATA";
pub(super) const HELPER_AGE_SECS: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    Agent(String),
    Other,
    Nobody,
    Hidden,
}

enum Seen {
    Is(Mark),
    Left(String),
}

pub struct Marks {
    sockets: Vec<OsString>,
    project: OsString,
    answers: fn(&Path) -> bool,
    seen: HashMap<(u32, u64), Seen>,
}

impl Marks {
    pub fn new(sockets: Vec<OsString>, project: OsString, answers: fn(&Path) -> bool) -> Self {
        Self {
            sockets,
            project,
            answers,
            seen: HashMap::new(),
        }
    }

    pub fn mark(
        &mut self,
        pid: u32,
        start: u64,
        live: &HashSet<String>,
        read: impl FnOnce() -> Vec<OsString>,
    ) -> Mark {
        let (sockets, project, answers) = (&self.sockets, &self.project, self.answers);
        let seen = self.seen.entry((pid, start)).or_insert_with(|| {
            let environ = read();
            match marker(&environ, sockets) {
                Mark::Other => {
                    left_by(&environ, project, answers).map_or(Seen::Is(Mark::Other), Seen::Left)
                }
                mark => Seen::Is(mark),
            }
        });
        match seen {
            Seen::Is(mark) => mark.clone(),
            Seen::Left(agent) if live.contains(agent) => Mark::Other,
            Seen::Left(agent) => Mark::Agent(agent.clone()),
        }
    }

    pub fn orphan(
        &self,
        pid: u32,
        start: u64,
        live: &HashSet<String>,
        on_rail: impl FnOnce(&str) -> bool,
    ) -> bool {
        match self.seen.get(&(pid, start)) {
            Some(Seen::Left(agent)) => !live.contains(agent) && !on_rail(agent),
            Some(Seen::Is(Mark::Agent(agent))) => !live.contains(agent) && !on_rail(agent),
            Some(Seen::Is(_)) | None => false,
        }
    }

    pub fn knows(&self, pid: u32, start: u64) -> bool {
        self.seen.contains_key(&(pid, start))
    }

    pub fn keep(&mut self, live: &HashSet<(u32, u64)>) {
        self.seen.retain(|key, _| live.contains(key));
    }
}

pub fn marker(environ: &[OsString], sockets: &[OsString]) -> Mark {
    if environ.is_empty() {
        return Mark::Hidden;
    }
    let value = |key: &str| value_of(environ, key);
    match (value(MARK), value(SOCKET)) {
        (Some(agent), Some(socket)) if sockets.iter().any(|own| own == OsStr::new(socket)) => {
            Mark::Agent(agent.to_owned())
        }
        (Some(_), Some(_)) => Mark::Other,
        _ => Mark::Nobody,
    }
}

fn left_by(environ: &[OsString], project: &OsStr, answers: fn(&Path) -> bool) -> Option<String> {
    let agent = value_of(environ, MARK)?;
    let socket = value_of(environ, SOCKET)?;
    let own = project == OsStr::new(value_of(environ, &format!("{PROJECT_DATA}="))?);
    (own && !answers(Path::new(socket))).then(|| agent.to_owned())
}

pub fn launched_for<'a>(environ: &'a [OsString], project: &OsStr) -> Option<&'a str> {
    let own = project == OsStr::new(value_of(environ, &format!("{PROJECT_DATA}="))?);
    value_of(environ, MARK).filter(|_| own)
}

pub fn socket(environ: &[OsString]) -> Option<PathBuf> {
    value_of(environ, SOCKET).map(PathBuf::from)
}

fn value_of<'a>(environ: &'a [OsString], key: &str) -> Option<&'a str> {
    environ
        .iter()
        .find_map(|entry| entry.to_str()?.strip_prefix(key))
}

pub struct Proc {
    pub pid: u32,
    pub parent: Option<u32>,
    pub start: u64,
    pub name: String,
    pub memory: u64,
    pub exe: Option<PathBuf>,
    pub args: Vec<String>,
    pub age: u64,
}

pub fn leftover_helpers(procs: &[Proc], own: u32, mut mark: impl FnMut(&Proc) -> Mark) -> Vec<u32> {
    let mut helpers: Vec<u32> = procs
        .iter()
        .filter(|p| p.pid != own && p.parent == Some(1) && p.age > HELPER_AGE_SECS)
        .filter(|p| is_helper(p) && mark(p) != Mark::Other)
        .map(|p| p.pid)
        .collect();
    if helpers.is_empty() {
        return helpers;
    }
    let mut seen: HashSet<u32> = helpers.iter().copied().collect();
    let mut grew = true;
    while grew {
        grew = false;
        for p in procs {
            if p.pid != own
                && p.parent.is_some_and(|parent| seen.contains(&parent))
                && seen.insert(p.pid)
            {
                helpers.push(p.pid);
                grew = true;
            }
        }
    }
    helpers
}

pub(super) fn is_core(p: &Proc) -> bool {
    p.name.starts_with("herdr-core")
}

pub(super) fn is_helper(p: &Proc) -> bool {
    let exe = p.exe.as_deref().map(|e| e.to_string_lossy());
    p.name == "dns-sd"
        || p.name == "chrome-headless-shell"
        || exe.is_some_and(|e| {
            e.contains("Google Chrome for Testing")
                || e.contains("chrome-for-testing")
                || e.contains("chrome-headless-shell")
                || e.contains("chromium_headless_shell")
        })
}

pub fn read_and_helpers(
    procs: &[Proc],
    own: u32,
    claudes: &HashSet<u32>,
    claude_exe: Option<&Path>,
    orphans: &HashSet<u32>,
    mut mark: impl FnMut(&Proc) -> Mark,
) -> (Vec<Reading>, Vec<u32>) {
    let helpers = leftover_helpers(procs, own, &mut mark);
    let mut readings = read(procs, own, claudes, claude_exe, orphans, mark);
    readings.retain(|r| !helpers.contains(&r.pid));
    (readings, helpers)
}

pub fn read(
    procs: &[Proc],
    own: u32,
    claudes: &HashSet<u32>,
    claude_exe: Option<&Path>,
    orphans: &HashSet<u32>,
    mut mark: impl FnMut(&Proc) -> Mark,
) -> Vec<Reading> {
    let parents: HashMap<u32, Option<u32>> = procs.iter().map(|p| (p.pid, p.parent)).collect();
    let under = |mut pid: u32, top: &dyn Fn(u32) -> bool| {
        for _ in 0..=parents.len() {
            if top(pid) {
                return true;
            }
            match parents.get(&pid) {
                Some(Some(parent)) => pid = *parent,
                _ => return false,
            }
        }
        false
    };
    let marks: HashMap<u32, Mark> = procs
        .iter()
        .filter(|p| !under(p.pid, &|at| at == own))
        .map(|p| (p.pid, mark(p)))
        .collect();
    let mut owner: HashMap<u32, &str> = marks
        .iter()
        .filter_map(|(pid, m)| match m {
            Mark::Agent(agent) => Some((*pid, agent.as_str())),
            Mark::Other | Mark::Nobody | Mark::Hidden => None,
        })
        .collect();
    let marked: Vec<(u32, &str)> = owner.iter().map(|(pid, a)| (*pid, *a)).collect();
    for (pid, agent) in marked {
        let mut line = Vec::new();
        let mut at = parents.get(&pid).copied().flatten();
        let ends = loop {
            match at {
                Some(parent) if parent <= 1 => break true,
                Some(parent) => match marks.get(&parent) {
                    Some(Mark::Hidden) if line.len() < parents.len() => {
                        line.push(parent);
                        at = parents.get(&parent).copied().flatten();
                    }
                    Some(Mark::Agent(above)) => break above == agent,
                    _ => break false,
                },
                None => break false,
            }
        };
        if ends {
            for hidden in line {
                owner.entry(hidden).or_insert(agent);
            }
        }
    }
    procs
        .iter()
        .filter(|p| !is_core(p))
        .filter_map(|p| {
            let agent = owner.get(&p.pid)?;
            Some(Reading {
                pid: p.pid,
                start: p.start,
                agent: Some((*agent).to_owned()),
                memory: p.memory,
                protected: claudes.contains(&p.pid)
                    || p.name == "claude"
                    || claude_exe.is_some_and(|exe| p.exe.as_deref() == Some(exe)),
                orphan: under(p.pid, &|at| {
                    orphans.contains(&at) && owner.get(&at) == Some(agent)
                }),
                name: p.name.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::decide;
    use crate::guard::tests::GB;

    const SOCK: &str = "/d/own.sock";
    const DATA: &str = "/d/projects/app-0123456789abcdef";

    #[test]
    fn amg1_environment_is_read_once_per_pid_and_start_time() {
        let env = |agent: &str| {
            vec![
                OsString::from("A=b"),
                OsString::from(format!("{MARK}{agent}")),
                OsString::from(format!("{SOCKET}{SOCK}")),
            ]
        };
        let mut marks = Marks::new(vec![SOCK.into()], DATA.into(), |_| false);
        let mut reads = 0;
        for _ in 0..3 {
            let got = marks.mark(7, 100, &HashSet::new(), || {
                reads += 1;
                env("45")
            });
            assert_eq!(got, Mark::Agent("45".into()));
        }
        assert_eq!(reads, 1);
        assert_eq!(
            marks.mark(7, 200, &HashSet::new(), || {
                reads += 1;
                env("46")
            }),
            Mark::Agent("46".into())
        );
        assert_eq!(reads, 2);
        assert_eq!(
            marker(
                &[
                    OsString::from("ROUNDUP_AGENT_ID=3"),
                    OsString::from(format!("{SOCKET}{SOCK}"))
                ],
                &[SOCK.into()]
            ),
            Mark::Nobody
        );
    }

    #[test]
    fn amg5_a_daemon_started_by_an_agent_and_its_children_are_unmarked() {
        let proc = |pid, parent, name: &str, memory| Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: name.into(),
            memory,
            exe: None,
            args: vec![],
            age: 0,
        };
        let procs = vec![
            proc(10, 1, "daemon", GB),
            proc(11, 10, "rup", 40 * GB),
            proc(12, 11, "helper", 40 * GB),
            proc(20, 1, "python3", 40 * GB),
        ];
        let got = read(&procs, 10, &HashSet::new(), None, &HashSet::new(), |_| {
            Mark::Agent("N".into())
        });
        assert_eq!(got.iter().map(|r| r.pid).collect::<Vec<_>>(), vec![20]);
        assert_eq!(got[0].agent.as_deref(), Some("N"));
        assert_eq!(decide(&got, 32 * GB, 1), vec![20]);
    }

    #[test]
    fn amg6_another_daemons_agent_is_unmarked() {
        let claude = PathBuf::from("/home/u/.local/share/claude/versions/2.1.323");
        let proc = |pid, name: &str, exe: Option<&PathBuf>| Proc {
            pid,
            parent: Some(1),
            start: 1,
            name: name.into(),
            memory: 40 * GB,
            exe: exe.cloned(),
            args: vec![],
            age: 0,
        };
        let procs = vec![
            proc(20, "python3", None),
            proc(21, "python3", None),
            proc(22, "python3", None),
            proc(23, "2.1.323", Some(&claude)),
        ];
        let env = |pid: u32| match pid {
            20 | 23 => vec![format!("{MARK}N"), format!("{SOCKET}{SOCK}")],
            21 => vec![format!("{MARK}N"), format!("{SOCKET}/d/other.sock")],
            _ => vec![format!("{MARK}N")],
        };
        let mut marks = Marks::new(vec![SOCK.into()], DATA.into(), |_| false);
        let got = read(
            &procs,
            10,
            &HashSet::new(),
            Some(&claude),
            &HashSet::new(),
            |p| {
                marks.mark(p.pid, p.start, &HashSet::new(), || {
                    env(p.pid).into_iter().map(OsString::from).collect()
                })
            },
        );
        assert_eq!(got.iter().map(|r| r.pid).collect::<Vec<_>>(), vec![20, 23]);
        assert_eq!(decide(&got, 1, 1), vec![20]);
    }

    #[test]
    fn amg12_a_process_an_earlier_run_of_this_project_left_is_its_agents() {
        let env = |agent: &str, socket: &str, data: &str| {
            [
                format!("{MARK}{agent}"),
                format!("{SOCKET}{socket}"),
                format!("{PROJECT_DATA}={data}"),
            ]
            .map(OsString::from)
            .to_vec()
        };
        let gone = "/T/3-roundup-61655.sock";
        let other = "/T/roundup-90000.sock";
        let mut marks = Marks::new(vec![SOCK.into()], DATA.into(), |socket| {
            socket == Path::new("/T/roundup-90000.sock")
        });
        let live = HashSet::from(["7".to_owned()]);
        let mut mark = |pid, environ: Vec<OsString>| marks.mark(pid, 1, &live, || environ);
        assert_eq!(
            mark(31259, env("192", gone, DATA)),
            Mark::Agent("192".into()),
            "a dead socket and this Project's data folder: the ended Agent's"
        );
        assert_eq!(
            mark(
                31260,
                env("192", gone, "/d/projects/other-fedcba9876543210")
            ),
            Mark::Other,
            "a dead socket and another Project's data folder"
        );
        assert_eq!(
            mark(31261, env("192", other, DATA)),
            Mark::Other,
            "a live other Daemon's socket"
        );
        assert_eq!(
            mark(31262, env("7", gone, DATA)),
            Mark::Other,
            "an Agent live here"
        );
        assert_eq!(
            mark(64413, env("378", gone, "")[..2].to_vec()),
            Mark::Other,
            "a process from before the data folder mark"
        );
    }

    #[test]
    fn rsr1c_only_a_program_of_an_agent_missing_from_the_rail_and_not_live_is_an_orphan() {
        let env = |agent: &str, socket: &str, data: Option<&str>| {
            [
                Some(format!("{MARK}{agent}")),
                Some(format!("{SOCKET}{socket}")),
                data.map(|data| format!("{PROJECT_DATA}={data}")),
            ]
            .into_iter()
            .flatten()
            .map(OsString::from)
            .collect::<Vec<_>>()
        };
        let gone = "/T/2-roundup-61655.sock";
        let answered = "/T/roundup-90000.sock";
        let other = "/d/projects/other-fedcba9876543210";
        let mut marks = Marks::new(vec![SOCK.into()], DATA.into(), |socket| {
            socket == Path::new("/T/roundup-90000.sock")
        });
        let live = HashSet::from(["7".to_owned()]);
        let mut orphan = |pid, environ: Vec<OsString>| {
            marks.mark(pid, 1, &live, || environ);
            marks.orphan(pid, 1, &live, |agent| agent == "378")
        };
        assert!(orphan(1, env("1092", gone, Some(DATA))));
        assert!(orphan(7, env("1063", SOCK, Some(DATA))));
        for (pid, environ, kept) in [
            (2, env("378", gone, Some(DATA)), "an Agent on the Rail"),
            (3, env("7", gone, Some(DATA)), "an Agent live here"),
            (4, env("1092", gone, Some(other)), "another Project's"),
            (5, env("1092", gone, None), "no data folder"),
            (
                6,
                env("1092", answered, Some(DATA)),
                "a socket that answers",
            ),
            (8, vec![], "a hidden environment"),
            (
                9,
                env("378", SOCK, Some(DATA)),
                "an Agent on the Rail under this Daemon",
            ),
            (
                10,
                env("7", SOCK, Some(DATA)),
                "an Agent live under this Daemon",
            ),
        ] {
            assert!(!orphan(pid, environ), "{kept} is no orphan");
        }
    }

    #[test]
    fn amg12_an_orphans_tree_is_read_and_its_core_and_its_neighbours_are_not() {
        let proc = |pid, parent, name: &str| Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: name.into(),
            memory: GB,
            exe: None,
            args: vec![],
            age: 0,
        };
        let procs = vec![
            proc(50, 1, "herdr-core"),
            proc(60, 50, "claude"),
            proc(61, 60, "zsh"),
            proc(62, 61, "node"),
            proc(63, 60, "herdr-core"),
            proc(64, 60, "claude"),
            proc(65, 60, "node"),
            proc(70, 50, "claude"),
            proc(80, 1, "claude"),
        ];
        let got = read(
            &procs,
            10,
            &HashSet::new(),
            None,
            &HashSet::from([60]),
            |p| match p.pid {
                50 | 60 | 62 | 63 | 80 => Mark::Agent("1092".into()),
                61 => Mark::Hidden,
                64 => Mark::Agent("2".into()),
                70 => Mark::Agent("3".into()),
                _ => Mark::Other,
            },
        );
        let orphans: Vec<u32> = got.iter().filter(|r| r.orphan).map(|r| r.pid).collect();
        assert_eq!(orphans, vec![60, 61, 62]);
        assert!(
            got.iter().all(|r| r.pid != 50 && r.pid != 63),
            "a core is never read, whatever its mark"
        );
        assert!(
            decide(&got, 1, 1).iter().all(|pid| *pid != 60),
            "the budget never ends a claude"
        );
    }

    #[test]
    fn amg11_a_marked_leftover_helper_is_not_a_reading() {
        let chrome = "/x/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing";
        let proc = |pid, parent, name: &str, exe: &str, age| Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: name.into(),
            memory: 20 * GB,
            exe: Some(PathBuf::from(exe)),
            args: vec![],
            age,
        };
        let procs = vec![
            proc(12, 1, "Google Chrome for Testing", chrome, 10 * 3600),
            proc(20, 1, "python3.13", "/usr/bin/python3.13", 10 * 3600),
        ];
        let (readings, helpers) =
            read_and_helpers(&procs, 1000, &HashSet::new(), None, &HashSet::new(), |_| {
                Mark::Agent("N".into())
            });
        assert_eq!(helpers, vec![12]);
        assert_eq!(readings.iter().map(|r| r.pid).collect::<Vec<_>>(), vec![20]);
        assert!(decide(&readings, 32 * GB, 1).is_empty());
    }

    #[test]
    fn amg8_leftover_helpers_are_ended_and_nothing_else() {
        let hour10 = 10 * 3600;
        let proc = |pid, parent, name: &str, exe: &str, args: &[&str], age| Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: name.into(),
            memory: 0,
            exe: Some(PathBuf::from(exe)),
            args: args.iter().map(|a| a.to_string()).collect(),
            age,
        };
        let chrome = "/x/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing";
        let headless = "/x/chromium_headless_shell-1187/chrome-mac/headless_shell";
        let procs = vec![
            proc(
                10,
                1,
                "herdr-core",
                "/b/herdr-core",
                &["--hc-launchd"],
                hour10,
            ),
            proc(11, 1, "dns-sd", "/usr/bin/dns-sd", &[], hour10),
            proc(12, 1, "Google Chrome for Testing", chrome, &[], hour10),
            proc(13, 1, "chrome-headless-shell", headless, &[], hour10),
            proc(
                14,
                13,
                "chrome-headless-shell Helper",
                headless,
                &["--type=renderer"],
                10,
            ),
            proc(21, 99, "dns-sd", "/usr/bin/dns-sd", &[], hour10),
            proc(22, 99, "Google Chrome for Testing", chrome, &[], hour10),
            proc(
                31,
                1,
                "Google Chrome",
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                &[],
                hour10,
            ),
            proc(32, 1, "dns-sd", "/usr/bin/dns-sd", &[], 30),
            proc(33, 1, "dns-sd", "/usr/bin/dns-sd", &[], hour10),
        ];
        let got = leftover_helpers(&procs, 1000, |p| {
            if p.pid == 33 {
                Mark::Other
            } else {
                Mark::Nobody
            }
        });
        assert_eq!(
            got,
            vec![11, 12, 13, 14],
            "a core serves every Terminal of its session and always has the init process as parent"
        );
        let other = [
            OsString::from("ROUNDUP_AGENT=1"),
            OsString::from("RUPD_SOCKET=/d/other.sock"),
        ];
        assert_eq!(marker(&other, &[SOCK.into()]), Mark::Other);
        assert_eq!(
            marker(&other, &["/d/other.sock".into()]),
            Mark::Agent("1".into())
        );
    }

    #[test]
    fn amg1b_a_chain_as_long_as_the_table_is_a_descendant() {
        let proc = |pid, parent| Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: "sh".into(),
            memory: GB,
            exe: None,
            args: vec![],
            age: 0,
        };
        let marked = |procs: &[Proc]| {
            read(procs, 10, &HashSet::new(), None, &HashSet::new(), |_| {
                Mark::Agent("N".into())
            })
            .iter()
            .any(|r| r.pid == 31)
        };
        let mut procs = vec![proc(30, 10), proc(31, 30)];
        assert!(!marked(&procs));
        procs.push(proc(50, 1));
        assert!(!marked(&procs));
    }

    #[test]
    fn amg10_a_hidden_parent_up_to_init_is_the_agents() {
        let proc = |pid, parent| Proc {
            pid,
            parent: Some(parent),
            start: 1,
            name: "sh".into(),
            memory: GB,
            exe: None,
            args: vec![],
            age: 0,
        };
        let procs = vec![
            proc(30, 1),
            proc(31, 30),
            proc(32, 31),
            proc(40, 2),
            proc(41, 40),
            proc(42, 41),
        ];
        let got = read(
            &procs,
            10,
            &HashSet::new(),
            None,
            &HashSet::new(),
            |p| match p.pid {
                32 | 42 => Mark::Agent("N".into()),
                40 => Mark::Other,
                _ => Mark::Hidden,
            },
        );
        assert_eq!(
            got.iter().map(|r| r.pid).collect::<HashSet<_>>(),
            [30, 31, 32, 42].into(),
            "a hidden line under a process with no mark of this Daemon's is not N's"
        );
    }
}
