use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::open_waits::Waits;

pub const BACKGROUND_EVENTS: [&str; 3] = ["SubagentStart", "SubagentStop", "PostCompact"];

pub const POLL_MS: i64 = 2000;

pub(crate) fn snapshot(table: &str, now_ms: i64) -> Vec<Process> {
    table
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (pid, parent) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
            let age = etime_seconds(words.next()?)?;
            Some(Process {
                pid,
                parent,
                started: now_ms - age * 1000,
                command: words.map(str::to_owned).collect(),
            })
        })
        .collect()
}

fn etime_seconds(etime: &str) -> Option<i64> {
    let (days, clock) = etime.split_once('-').unwrap_or(("0", etime));
    let mut seconds = days.parse::<i64>().ok()? * 86_400;
    let parts: Vec<&str> = clock.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut unit = 1;
    for part in parts.iter().rev() {
        seconds += part.parse::<i64>().ok()? * unit;
        unit *= 60;
    }
    Some(seconds)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub started: i64,
    pub command: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(Hash))]
pub struct Background {
    pub agents: BTreeSet<String>,
    pub processes: BTreeMap<u32, i64>,
    pub commands: Vec<String>,
    pub shells: Vec<(i64, String)>,
    pub unavailable: Option<String>,
    pub stopped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retained {
    agents: BTreeSet<String>,
    stopped: bool,
    turn_started: i64,
    #[serde(default)]
    waits: Waits,
}

impl Retained {
    pub(super) fn new(background: &Background, turn_started: i64, waits: &Waits) -> Option<Self> {
        let kept = background.stopped || !background.agents.is_empty() || waits.is_open();
        kept.then(|| Self {
            waits: waits.clone(),
            agents: background.agents.clone(),
            stopped: background.stopped,
            turn_started,
        })
    }

    pub(super) fn turn_started(&self) -> i64 {
        self.turn_started
    }

    pub(super) fn waits(&self) -> Waits {
        self.waits.clone()
    }

    pub(super) fn reopen(self) -> Background {
        Background {
            agents: self.agents,
            processes: BTreeMap::new(),
            commands: Vec::new(),
            shells: Vec::new(),
            unavailable: self
                .stopped
                .then(|| "process table not read since the Daemon reopened".into()),
            stopped: self.stopped,
        }
    }
}

impl Background {
    pub(crate) fn waits(&self) -> Vec<contracts::agent::Wait> {
        let shells = self
            .shells
            .iter()
            .enumerate()
            .map(|(index, (started, command))| crate::waits::shell(index, command, *started));
        shells
            .chain(crate::waits::background_agents(self.agents.len()))
            .collect()
    }

    pub fn holds(&self) -> bool {
        !self.agents.is_empty() || !self.processes.is_empty() || self.unavailable.is_some()
    }

    pub(super) fn hook(&mut self, payload: &Value) {
        let id = payload["agent_id"].as_str().map(str::to_owned);
        match (payload["hook_event_name"].as_str(), id) {
            (Some("SubagentStart"), Some(id)) => {
                self.agents.insert(id);
            }
            (Some("SubagentStop"), Some(id)) => {
                self.agents.remove(&id);
            }
            (Some("SessionStart" | "SessionEnd"), _) => self.agents.clear(),
            _ => {}
        }
    }

    pub(super) fn label(&self) -> String {
        self.waiting_on()
            .unwrap_or_else(|| "waiting on the process table".into())
    }

    fn waiting_on(&self) -> Option<String> {
        if !self.commands.is_empty() {
            let commands: Vec<String> = self.commands.iter().map(|c| format!("`{c}`")).collect();
            return Some(format!("waiting on {}", commands.join(", ")));
        }
        match self.agents.len() {
            0 => None,
            1 => Some("waiting on 1 background Agent".into()),
            n => Some(format!("waiting on {n} background Agents")),
        }
    }

    pub fn observe(&mut self, root: u32, snapshot: Result<&[Process], &crate::Error>) {
        let snapshot = match snapshot {
            Ok(snapshot) => snapshot,
            Err(cause) => {
                self.unavailable = Some(cause.to_string());
                return;
            }
        };
        self.unavailable = None;
        let by_pid: BTreeMap<u32, &Process> = snapshot.iter().map(|p| (p.pid, p)).collect();
        let mut work = BTreeMap::new();
        let mut commands = Vec::new();
        let mut shells = Vec::new();
        for process in snapshot {
            if process.pid == root || !runs_tool_work(root, process, &by_pid) {
                continue;
            }
            work.insert(process.pid, process.started);
            if let Some(command) = tool_command(process) {
                shells.push((process.started, command.clone()));
                commands.push(command);
            }
        }
        self.processes = work;
        self.commands = commands;
        self.shells = shells;
    }
}

fn tool_command(process: &Process) -> Option<String> {
    let args = &process.command;
    let shell = args
        .first()
        .is_some_and(|p| matches!(p.rsplit('/').next(), Some("sh" | "bash" | "zsh")));
    if !shell
        || args.get(1).is_none_or(|flag| flag != "-c")
        || !args.iter().any(|a| a.contains("shell-snapshots/"))
    {
        return None;
    }
    let at = args.iter().position(|a| a == "eval")?;
    let rest = args.get(at + 1..)?.join(" ");
    let command = match rest.strip_prefix('\'') {
        Some(quoted) => quoted.split('\'').next().unwrap_or(quoted).to_owned(),
        None => rest,
    };
    Some(without_cd(&command).to_owned())
}

fn without_cd(command: &str) -> &str {
    let Some(after) = command.strip_prefix("cd ") else {
        return command;
    };
    let Some(at) = after.find([';', '&']) else {
        return command;
    };
    let rest = after[at..].trim_start_matches([';', '&']).trim_start();
    if rest.is_empty() { command } else { rest }
}

fn service(process: &Process) -> bool {
    let name = |arg: &str| arg.rsplit('/').next().unwrap_or(arg).to_owned();
    let program = process.command.first().map(|p| name(p)).unwrap_or_default();
    let rup_args = |args: &[String]| {
        args.get(1).is_some_and(|arg| {
            matches!(
                arg.as_str(),
                "mcp" | "signal" | "context" | "urgent" | "permission"
            )
        })
    };
    let rup = program == "rup" && rup_args(&process.command);
    let hook_shell = matches!(program.as_str(), "sh" | "bash" | "zsh")
        && process.command.get(1).is_some_and(|flag| flag == "-c")
        && process.command.get(2).is_some_and(|script| {
            let words: Vec<String> = script.split_whitespace().map(name).collect();
            words.first().is_some_and(|w| w == "rup") && rup_args(&words)
        });
    rup || hook_shell
}

fn runs_tool_work(root: u32, process: &Process, by_pid: &BTreeMap<u32, &Process>) -> bool {
    let (mut at, mut tool) = (process, false);
    for _ in 0..by_pid.len() + 1 {
        if service(at) {
            return false;
        }
        tool |= tool_command(at).is_some();
        if at.parent == root {
            return tool;
        }
        match by_pid.get(&at.parent) {
            Some(next) => at = next,
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::claude_code::ClaudeCode;
    use contracts::Kind;

    fn proc(pid: u32, parent: u32, started: i64, command: &[&str]) -> Process {
        Process {
            pid,
            parent,
            started,
            command: command.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn tool_shell(pid: u32, parent: u32, started: i64, command: &str) -> Process {
        let line = format!(
            "bash -c source /home/u/.claude/shell-snapshots/snapshot-bash-1.sh && eval '{command}' < /dev/null"
        );
        let words: Vec<&str> = line.split_whitespace().collect();
        proc(pid, parent, started, &words)
    }

    fn agent() -> ClaudeCode {
        let mut a = ClaudeCode::new(|| 0);
        a.observe_completion(crate::Observation::Signal(
            json!({"hook_event_name":"SessionStart"}),
        ));
        a
    }

    fn hook(a: &mut ClaudeCode, payload: Value) -> Option<contracts::Status> {
        a.observe_completion(crate::Observation::Signal(payload)).0
    }

    fn kind(a: &ClaudeCode) -> Kind {
        a.status().unwrap().kind
    }

    #[test]
    fn dcl3_background_bash_monitor_and_task_hold_working() {
        let mut a = agent();
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(
            &mut a,
            json!({"hook_event_name":"SubagentStart","agent_id":"C"}),
        );
        hook(
            &mut a,
            json!({"hook_event_name":"PreToolUse","tool_name":"Monitor"}),
        );
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        assert_eq!(kind(&a), Kind::Working, "background Agent holds Working");
        let finished = a.status().unwrap().finished.clone();
        hook(
            &mut a,
            json!({"hook_event_name":"PostToolUse","agent_id":"C","tool_name":"Bash"}),
        );
        assert_eq!(kind(&a), Kind::Working);
        let shell = [
            tool_shell(10, 1, 5, "sleep 15"),
            proc(11, 10, 6, &["sleep", "15"]),
        ];
        a.observe_processes(1, Ok(&shell));
        hook(
            &mut a,
            json!({"hook_event_name":"SubagentStop","agent_id":"C"}),
        );
        assert_eq!(kind(&a), Kind::Working, "the shell still runs");
        assert_eq!(a.status().unwrap().finished, finished);
        let done = a.observe_processes(1, Ok(&[])).expect("released");
        assert_eq!(done.kind, Kind::Idle);
        assert_eq!(
            done.finished,
            (finished.parse::<u64>().unwrap() + 1).to_string()
        );
        assert!(a.observe_processes(1, Ok(&[])).is_none(), "completes once");
    }

    #[test]
    fn dcl3_service_and_hook_processes_do_not_hold_working() {
        let mut a = agent();
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        let only_services = [
            proc(2, 1, 1, &["/usr/bin/rup", "mcp"]),
            proc(3, 1, 1, &["sh", "-c", "/usr/bin/rup signal 7"]),
            proc(4, 3, 1, &["/usr/bin/rup", "signal", "7"]),
        ];
        a.observe_processes(1, Ok(&only_services));
        assert_eq!(kind(&a), Kind::Idle);
        assert!(!a.background().holds());
        assert_eq!(etime_seconds("1-02:03:04"), Some(93_784));
    }

    fn mcp_table() -> Vec<Process> {
        let table = "\
 100 1 00:02 claude
 101 100 00:02 uv tool uvx mcp-for-blender
 102 101 00:02 python /x/bin/mcp
 103 100 00:02 uv tool uvx cadgen mcp
 104 103 00:02 python /x/bin/cadgen
 105 100 00:02 node /x/bin/openpencil-mcp
 106 100 00:02 /Applications/Solo.app/Contents/MacOS/mcp
 107 100 00:02 rup mcp 10
";
        snapshot(table, 2_000)
    }

    #[test]
    fn dcl3f_a_versioned_claude_code_binary_with_tool_shells_holds_working() {
        let table = "\
 6624 1 10:00 /home/u/.local/share/claude/versions/2.1.323 --settings /s/dev.roundup.app/x.json
 51828 6624 05:00 /bin/zsh -c source /home/u/.claude/shell-snapshots/snapshot-zsh-1.sh && eval 'cd /w/hunch; bun skills/tend/eval.ts run --concurrency 6'
 51830 51828 05:00 bun skills/tend/eval.ts run
 20017 6624 09:00 /bin/zsh -c source /home/u/.claude/shell-snapshots/snapshot-zsh-1.sh && eval 'until ! pgrep -f \"tend/eval.ts run\"; do sleep 10; done'
";
        let mut a = ClaudeCode::new(|| 590_000);
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        let working = a
            .observe_processes(6624, Ok(&snapshot(table, 600_000)))
            .expect("working");
        assert_eq!(working.kind, Kind::Working);
        assert!(
            working
                .label
                .starts_with("waiting on `bun skills/tend/eval.ts run --concurrency 6`"),
            "{}",
            working.label
        );
        let done = a.observe_processes(6624, Ok(&[])).expect("released");
        assert_eq!(done.kind, Kind::Idle);
    }

    #[test]
    fn dcl3d_mcp_servers_born_with_the_first_turn_do_not_hold_working() {
        let mut a = ClaudeCode::new(|| 1_900);
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        a.observe_processes(100, Ok(&mcp_table()));
        assert!(!a.background().holds());
        assert_eq!(kind(&a), Kind::Idle);
        let mut b = ClaudeCode::new(|| 1_900);
        hook(&mut b, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut b, json!({"hook_event_name":"Stop"}));
        let mut pending = mcp_table();
        pending.push(tool_shell(110, 100, 1_950, "sleep 30"));
        pending.push(proc(111, 110, 1_960, &["sleep", "30"]));
        b.observe_processes(100, Ok(&pending));
        assert_eq!(kind(&b), Kind::Working);
        assert_eq!(
            b.background().processes.keys().collect::<Vec<_>>(),
            [&110, &111]
        );
        let done = b
            .observe_processes(100, Ok(&mcp_table()))
            .expect("released");
        assert_eq!(done.kind, Kind::Idle);
    }

    #[test]
    fn u6461a_a_stop_kept_working_only_by_an_unreadable_process_table_is_labelled_waiting() {
        let mut a = ClaudeCode::new(|| 1_900);
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        let retained =
            Retained::new(a.background(), 1_900, &Waits::default()).expect("a Stop is retained");
        let mut reopened = retained.reopen();
        assert_eq!(reopened.label(), "waiting on the process table");
        reopened.observe(100, Ok(&[tool_shell(110, 100, 1_950, "sleep 30")]));
        assert_eq!(reopened.label(), "waiting on `sleep 30`");
    }

    #[test]
    fn dcl3e_hold_label_names_the_waited_on_command_and_agent_wake_carries_it() {
        let mut a = agent();
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        let shell = [tool_shell(10, 1, 0, "npm test")];
        let pending = a.observe_processes(1, Ok(&shell)).expect("pending");
        assert_eq!(
            (pending.kind, pending.label.as_str()),
            (Kind::Working, "waiting on `npm test`")
        );
        let done = a.observe_processes(1, Ok(&[])).expect("released");
        assert_eq!((done.kind, done.label.as_str()), (Kind::Idle, "idle"));
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(
            &mut a,
            json!({"hook_event_name":"SubagentStart","agent_id":"b"}),
        );
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        assert_eq!(a.status().unwrap().label, "waiting on 1 background Agent");
    }

    fn stop_behind_npm_test(text: &str) -> (ClaudeCode, Vec<Process>) {
        let mut a = agent();
        let shell = vec![tool_shell(10, 1, 0, "npm test")];
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        a.observe_processes(1, Ok(&shell));
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(
            &mut a,
            json!({"hook_event_name":"Stop","last_assistant_message":text}),
        );
        (a, shell)
    }

    fn assert_asks(a: &ClaudeCode, label: &str, finished: &str) {
        let shown = a.status().unwrap();
        assert_eq!(
            (shown.kind, shown.label.as_str(), shown.finished.as_str()),
            (Kind::NeedsYou, label, finished)
        );
    }

    #[test]
    fn a7180d_a_stop_that_asks_shows_needs_you_while_a_process_runs() {
        let (mut a, shell) = stop_behind_npm_test("Should I ship it?");
        assert_asks(&a, "asks: Should I ship it?", "2");
        a.observe_processes(1, Ok(&shell));
        a.observe_processes(1, Ok(&[]));
        assert_asks(&a, "asks: Should I ship it?", "2");
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        assert_eq!(kind(&a), Kind::Working);
    }

    #[test]
    fn a7180d_a_judged_ask_shows_needs_you_while_a_process_runs() {
        let (mut a, _) = stop_behind_npm_test(crate::closing::tests::UNSURE);
        assert_eq!(kind(&a), Kind::Working);
        let unclear = a.view().unclear.unwrap();
        a.observe_completion(crate::Observation::Judged {
            turn: unclear.turn.clone(),
            started: unclear.started,
            question: "Which format?".into(),
        });
        assert_asks(&a, "asks: Which format?", "2");
    }

    #[test]
    fn a7180d_the_question_shows_again_after_a_subagents_dialog() {
        let (mut a, _) = stop_behind_npm_test("Should I ship it?");
        let helper = |event: &str| {
            json!({"hook_event_name":event,"tool_name":"Bash","agent_id":"h1",
                "tool_input":{"command":"make"}})
        };
        hook(&mut a, helper("PreToolUse"));
        assert_asks(&a, "asks: Should I ship it?", "2");
        hook(&mut a, helper("PermissionRequest"));
        assert_asks(&a, "Bash: make", "2");
        hook(&mut a, helper("PostToolUse"));
        assert_asks(&a, "asks: Should I ship it?", "2");
    }

    #[test]
    fn dcl3_missing_hook_restart_and_stale_stop_reconcile() {
        let mut a = agent();
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        hook(
            &mut a,
            json!({"hook_event_name":"SubagentStart","agent_id":"C"}),
        );
        hook(
            &mut a,
            json!({"hook_event_name":"SubagentStop","agent_id":"other"}),
        );
        hook(&mut a, json!({"hook_event_name":"SubagentStop"}));
        hook(&mut a, json!({"hook_event_name":"Stop"}));
        assert_eq!(kind(&a), Kind::Working);
        let work = [tool_shell(10, 1, 5, "sleep 9")];
        a.observe_processes(1, Ok(&work));
        let kept = a.retained().expect("C is open after the Stop");
        let mut b = ClaudeCode::starting(|| 0);
        b.resume_background(kept);
        assert_eq!(kind(&b), Kind::Working, "work is not known to have ended");
        assert!(b.background().unavailable.is_some());
        b.observe_processes(1, Ok(&work));
        assert_eq!(b.background().processes.len(), 1);
        hook(
            &mut b,
            json!({"hook_event_name":"SubagentStop","agent_id":"other"}),
        );
        assert_eq!(b.background().agents.len(), 1);
        hook(
            &mut b,
            json!({"hook_event_name":"SubagentStop","agent_id":"C"}),
        );
        assert_eq!(kind(&b), Kind::Working, "the process still runs");
        let reused = [proc(10, 99, 77, &["vim"])];
        b.observe_processes(1, Ok(&reused));
        assert!(b.background().processes.is_empty());
        assert_eq!(kind(&b), Kind::Idle, "a reused PID holds nothing");
        assert!(b.retained().is_none(), "nothing is left to keep");
        let mut c = agent();
        hook(&mut c, json!({"hook_event_name":"Stop"}));
        assert_eq!(kind(&c), Kind::Idle);
        hook(&mut a, json!({"hook_event_name":"SessionStart"}));
        assert!(a.background().agents.is_empty());
    }

    #[test]
    fn dcl5_completed_compaction_is_reported_once() {
        let mut a = agent();
        hook(&mut a, json!({"hook_event_name":"UserPromptSubmit"}));
        let start = json!({"hook_event_name":"PreCompact","trigger":"auto"});
        let done = json!({"hook_event_name":"PostCompact","trigger":"auto","compact_summary":"s1"});
        hook(&mut a, start);
        hook(
            &mut a,
            json!({"hook_event_name":"PostToolUse","usage":{"input_tokens":1,"cache_read_input_tokens":900000}}),
        );
        assert_eq!(a.compactions(), 0, "start and usage are not completion");
        hook(&mut a, done.clone());
        hook(&mut a, done);
        assert_eq!(a.compactions(), 1, "a replay is the same compaction");
        hook(
            &mut a,
            json!({"hook_event_name":"PostCompact","trigger":"manual","compact_summary":"s2"}),
        );
        assert_eq!(a.compactions(), 2);
    }
}
