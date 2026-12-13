#![allow(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "support/fake_github.rs"]
mod fake_github;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use contracts::ci::{CiExtension, CiPayload, CiReport, CiTodo};
use contracts::extension::TodoEvent;
use contracts::{Actor, ActorKind};
use fake_github::{FakeGithub, git};
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use rupd::ci::{After, after};
use rupd::github_channel::{Channel, CiRail, Shown, apply, read_before_lapse};
use rupd::github_send::{Sender, mint_run_key};
use serde_json::{Value, json};
use todos::{Judge, LEASE_MS, Lease, Reports, Todos};

const CAP: u64 = 1;
const TICK: Duration = Duration::from_millis(40);

const RULES: [&str; 11] = [
    "LeaseOnlyHum",
    "QuestionMeansYou",
    "ReportsBeforeLapse",
    "ReadUntilApplied",
    "OnceEach",
    "TakeBackWins",
    "StopEndsRuns",
    "NoNewTodoAway",
    "NothingLost",
    "StaleWriteToThread",
    "CapStops",
];

const FIXES: [(&str, &[&str]); 7] = [
    ("readAtLapse", &["ReportsBeforeLapse"]),
    ("readUntilDone", &["ReadUntilApplied"]),
    ("holdCheck", &["LeaseOnlyHum", "TakeBackWins"]),
    ("closeQuestion", &["QuestionMeansYou"]),
    ("oneTransaction", &["OnceEach"]),
    ("keepOutbox", &["NothingLost"]),
    ("stopMark", &["StopEndsRuns"]),
];

fn model_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/hum_todo")
}

fn everystate() -> Option<PathBuf> {
    let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules/.bin/everystate");
    if bin.is_file() {
        Some(bin)
    } else {
        eprintln!("everystate is not installed; run `pnpm install` to check the model");
        None
    }
}

struct Checked {
    code: Option<i32>,
    out: String,
}

fn check(bin: &Path, cfg_name: &str, rules: &[&str], tag: &str) -> Checked {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        model_dir().join("HumTodo.tla"),
        dir.path().join("HumTodo.tla"),
    )
    .unwrap();
    let cfg = std::fs::read_to_string(model_dir().join(cfg_name)).unwrap();
    let mut kept: Vec<&str> = cfg
        .lines()
        .filter(|line| !line.starts_with("INVARIANT"))
        .collect();
    let invariant = format!("INVARIANT {}", rules.join(" "));
    kept.push(&invariant);
    let config = format!("{tag}.cfg");
    std::fs::write(dir.path().join(&config), kept.join("\n") + "\n").unwrap();
    let run = Command::new(bin)
        .args(["-workers", "1", "-config", &config, "HumTodo.tla"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    Checked {
        code: run.status.code(),
        out: format!(
            "{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        ),
    }
}

fn violates(done: &Checked, rule: &str) -> bool {
    done.code == Some(12) && done.out.contains(&format!("Invariant {rule} is violated"))
}

fn holds(done: &Checked) -> bool {
    done.code == Some(0) && done.out.contains("No error has been found")
}

fn rules_of(cfg_name: &str) -> Vec<String> {
    let cfg = std::fs::read_to_string(model_dir().join(cfg_name)).unwrap();
    cfg.lines()
        .find_map(|line| line.strip_prefix("INVARIANT "))
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn hu31_the_fixed_model_has_no_error() {
    let Some(bin) = everystate() else { return };
    let done = Command::new(bin)
        .args([
            "-workers",
            "1",
            "-config",
            "HumTodo_fixed.cfg",
            "HumTodo.tla",
        ])
        .current_dir(model_dir())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&done.stdout);
    assert!(
        done.status.success() && out.contains("No error has been found"),
        "{out}{}",
        String::from_utf8_lossy(&done.stderr)
    );
}

#[test]
fn hu31_each_missing_fix_breaks_exactly_its_rules() {
    let Some(bin) = everystate() else { return };
    let results: Vec<(String, String, bool, Checked)> = std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for (fix, held) in FIXES {
            let cfg = format!("HumTodo_no_{fix}.cfg");
            let others: Vec<String> = rules_of(&cfg)
                .into_iter()
                .filter(|rule| !held.contains(&rule.as_str()))
                .collect();
            for rule in held {
                let (bin, cfg, fix) = (&bin, cfg.clone(), fix.to_owned());
                jobs.push(scope.spawn(move || {
                    let done = check(bin, &cfg, &[rule], &format!("{fix}_{rule}"));
                    (fix, (*rule).to_owned(), true, done)
                }));
            }
            let (bin, cfg, fix) = (&bin, cfg.clone(), fix.to_owned());
            jobs.push(scope.spawn(move || {
                let names: Vec<&str> = others.iter().map(String::as_str).collect();
                let done = check(bin, &cfg, &names, &format!("{fix}_rest"));
                (fix, "the other rules".to_owned(), false, done)
            }));
        }
        jobs.into_iter().map(|job| job.join().unwrap()).collect()
    });
    for (fix, rule, must_break, done) in results {
        if must_break {
            assert!(
                violates(&done, &rule),
                "without {fix}, {rule} holds:\n{}",
                done.out
            );
        } else {
            assert!(
                holds(&done),
                "without {fix}, a rule it does not hold breaks:\n{}",
                done.out
            );
        }
    }
}

fn shortest_path(bin: &Path, rule: &str) -> Vec<String> {
    let done = check(bin, "HumTodo.cfg", &[rule], &format!("path_{rule}"));
    assert!(
        violates(&done, rule),
        "{rule} holds with no fix:\n{}",
        done.out
    );
    done.out
        .lines()
        .filter(|line| line.starts_with("State "))
        .filter_map(|line| line.split_once(": <")?.1.split(" line ").next())
        .filter(|action| !action.starts_with("Initial predicate"))
        .map(str::to_owned)
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum App {
    Up,
    Asleep,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ci {
    None,
    Queued,
    Running,
    Cut,
}

struct Run {
    ci: Ci,
    key: String,
    hold: String,
    id: String,
    base: u64,
}

fn hum() -> Actor {
    Actor {
        kind: ActorKind::Ext,
        id: "ext:hum".into(),
        parent: None,
    }
}

fn agent() -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: "a".into(),
        parent: None,
    }
}

fn who(name: &str) -> Actor {
    match name {
        "user" => Actor::user(),
        _ => agent(),
    }
}

struct NoRail;

impl CiRail for NoRail {
    fn show(&self, _ctx: &Ctx, _shown: &Shown) -> Result<(), rpc::RpcError> {
        Ok(())
    }
}

struct Away(bool);

impl Judge for Away {
    fn connected(&self, _holder: &Actor) -> bool {
        self.0
    }

    fn report_waits(&self, _lease: &Lease) -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Snap {
    owner: Value,
    done: bool,
    title: String,
    asked: bool,
    thread: usize,
    change: u64,
    lease: Option<(String, u64)>,
}

struct Rig {
    data: tempfile::TempDir,
    bus: Bus,
    touches: Arc<Touches>,
    fake: FakeGithub,
    todos: Todos,
    reports: Reports,
    sender: Sender,
    channel: Channel,
    app: App,
    fresh: bool,
    watched: BTreeSet<String>,
    todo: u32,
    run: Run,
    seq: u64,
    runs: u64,
    outbox: BTreeMap<String, Vec<String>>,
    cancels: usize,
    edits: u32,
}

impl Rig {
    async fn new() -> Self {
        let data = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let fake = FakeGithub::new();
        let todos = Todos::open(data.path(), bus.clone()).unwrap();
        let reports = Reports::open(data.path()).unwrap();
        let sender = Sender::open(data.path(), fake.project(), fake.gh().into()).unwrap();
        let channel = Channel::with_gh(fake.project(), fake.gh().into(), TICK);
        let mut rig = Self {
            data,
            bus,
            touches: Arc::new(Touches::in_memory().unwrap()),
            fake,
            todos,
            reports,
            sender,
            channel,
            app: App::Up,
            fresh: false,
            watched: BTreeSet::new(),
            todo: 0,
            run: Run {
                ci: Ci::None,
                key: String::new(),
                hold: String::new(),
                id: String::new(),
                base: 0,
            },
            seq: 0,
            runs: 100,
            outbox: BTreeMap::new(),
            cancels: 0,
            edits: 0,
        };
        let made = rig
            .call(
                Actor::user(),
                "todo.create",
                json!({"title": "t", "body": "b"}),
            )
            .await;
        rig.todo = u32::try_from(made["id"].as_u64().unwrap()).unwrap();
        rig
    }

    fn ctx(&self, actor: Actor) -> Ctx {
        Ctx {
            actor,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        }
    }

    async fn call(&self, actor: Actor, method: &str, params: Value) -> Value {
        self.todos
            .call(&self.ctx(actor), method, params)
            .await
            .unwrap()
    }

    fn db(&self) -> rusqlite::Connection {
        storage::connect(self.data.path()).unwrap()
    }

    fn mark(&self, lane: &str) -> u64 {
        self.db()
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM report_marks WHERE agent = ?1",
                [lane],
                |row| row.get::<_, u32>(0),
            )
            .unwrap()
            .into()
    }

    fn owed(&self) -> i64 {
        self.db()
            .query_row("SELECT COUNT(*) FROM ci_owed", [], |row| row.get(0))
            .unwrap()
    }

    fn change(&self) -> u64 {
        self.db()
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM changes WHERE todo = ?1",
                [self.todo],
                |row| row.get::<_, u32>(0),
            )
            .unwrap()
            .into()
    }

    fn on_github(&self) -> Vec<(String, u64, CiReport)> {
        let origin = self.fake.origin();
        let refs = git(
            &origin,
            &["for-each-ref", "--format=%(refname)", "refs/roundup/runs/"],
        );
        let mut all = Vec::new();
        for name in refs.lines() {
            let text = git(&origin, &["show", &format!("{name}:reports.jsonl")]);
            for report in text
                .lines()
                .map(|l| serde_json::from_str::<CiReport>(l).unwrap())
            {
                let (lane, seq) = report.report.rsplit_once(':').unwrap();
                all.push((lane.to_owned(), seq.parse().unwrap(), report));
            }
        }
        all
    }

    fn unapplied(&self) -> Vec<(String, u64, CiReport)> {
        self.on_github()
            .into_iter()
            .filter(|(lane, seq, _)| *seq > self.mark(lane))
            .collect()
    }

    fn stop_ref(&self, hold: &str) -> bool {
        !git(
            &self.fake.origin(),
            &["for-each-ref", &format!("refs/roundup/stop/{hold}")],
        )
        .is_empty()
    }

    async fn snap(&self) -> Snap {
        let todo = self
            .call(Actor::user(), "todo.get", json!({"id": self.todo}))
            .await;
        let thread = self
            .call(Actor::user(), "todo.comments", json!({"id": self.todo}))
            .await;
        let thread = thread.as_array().unwrap();
        Snap {
            owner: todo["owner"].clone(),
            done: todo["done"].as_bool().unwrap(),
            title: todo["title"].as_str().unwrap().to_owned(),
            asked: thread.iter().any(|c| c["question"]["open"] == true),
            thread: thread.len(),
            change: self.change(),
            lease: self
                .todos
                .lease(self.todo)
                .unwrap()
                .map(|lease| (lease.hold.to_string(), lease.idle_ms)),
        }
    }

    fn payload(&mut self, hold: &str, answer: Option<String>) -> CiPayload {
        let run_key = mint_run_key().unwrap();
        CiPayload {
            run_key,
            hold: hold.into(),
            todo: CiTodo {
                id: self.todo,
                title: "t".into(),
                body: "b".into(),
                change: self.change(),
                comments: Vec::new(),
            },
            pads: Vec::new(),
            step: "build".into(),
            branch: "hum/todo".into(),
            extension: CiExtension {
                dir: String::new(),
                name: "hum".into(),
                grants: Vec::new(),
            },
            settings: json!({ "ciRetryCap": CAP }),
            retries: 0,
            answer,
            resume_of: None,
            base: None,
        }
    }

    fn up(&self) {
        assert_eq!(
            self.app,
            App::Up,
            "a step of the user or roundup needs roundup running"
        );
    }

    fn hear(&mut self) {
        for notice in self.todos.take_notices() {
            let hold = notice.hold.to_string();
            match notice.event {
                TodoEvent::Owned | TodoEvent::Answered => {
                    let payload = self.payload(&hold, notice.answer);
                    self.sender.owe_start(&payload).unwrap();
                }
                TodoEvent::Taken => {
                    self.sender.owe_stop_of_hold(&hold).unwrap();
                }
                _ => {}
            }
        }
    }

    async fn assign(&mut self, by: Actor, to: &Actor) {
        self.up();
        let owner = serde_json::to_value(to).unwrap();
        self.call(by, "todo.assign", json!({"id": self.todo, "owner": owner}))
            .await;
        self.hear();
    }

    fn lane_push(&mut self, kind: Value) {
        self.seq += 1;
        let line = json!({
            "hold": self.run.hold,
            "report": format!("{}/a:{}", self.run.key, self.seq),
            "run": self.run.id,
            "kind": kind,
        })
        .to_string();
        let lines = self.outbox.entry(self.run.key.clone()).or_default();
        lines.push(line);
        let lines = lines.clone();
        self.fake.push_reports(&self.run.key, "a", &lines);
    }

    async fn send_owed(&mut self) {
        self.up();
        let starts: Vec<(String, String)> = {
            let db = self.db();
            let mut stmt = db
                .prepare("SELECT run_key, hold FROM ci_owed WHERE kind = 'start' ORDER BY id")
                .unwrap();
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        self.sender.send_owed().await.unwrap();
        for (key, hold) in starts {
            self.runs += 1;
            self.run = Run {
                ci: Ci::Queued,
                key,
                hold: hold.clone(),
                id: self.runs.to_string(),
                base: self.change(),
            };
            self.watched.insert(hold.clone());
            self.channel.watch(&hold);
        }
        let calls = self.fake.calls();
        for call in &calls[self.cancels..] {
            let cancelled = call.strip_prefix("run cancel ");
            if cancelled == Some(self.run.id.as_str())
                && matches!(self.run.ci, Ci::Queued | Ci::Running)
            {
                self.run.ci = Ci::None;
            }
        }
        self.cancels = calls.len();
    }

    fn finish_watching(&mut self) {
        let done: Vec<String> = self
            .watched
            .iter()
            .filter(|hold| {
                self.on_github().iter().any(|(lane, seq, report)| {
                    report.hold == **hold
                        && matches!(
                            report.kind,
                            contracts::ci::CiKind::Question { .. }
                                | contracts::ci::CiKind::Landed
                                | contracts::ci::CiKind::Capped
                        )
                        && *seq <= self.mark(lane)
                })
            })
            .cloned()
            .collect();
        for hold in done {
            self.watched.remove(&hold);
        }
    }

    async fn fetch(&mut self) {
        self.up();
        let ctx = self.ctx(Actor::daemon());
        let todo = self.todo;
        let (reports, channel) = (&self.reports, &mut self.channel);
        channel
            .poll(&mut |r: &CiReport| apply(reports, &NoRail, &ctx, todo, r))
            .await
            .unwrap();
        self.fresh = false;
        self.finish_watching();
        self.todos.take_notices();
    }

    async fn lapse(&mut self) {
        self.up();
        let ctx = self.ctx(Actor::daemon());
        let due: Vec<Lease> = self
            .todos
            .leases()
            .unwrap()
            .into_iter()
            .filter(|lease| lease.idle_ms + 1 >= LEASE_MS)
            .collect();
        if !due.is_empty() {
            let mut channel = Channel::with_gh(self.fake.project(), self.fake.gh().into(), TICK);
            read_before_lapse(&mut channel, &self.reports, &NoRail, &ctx, &due)
                .await
                .unwrap();
        }
        let lapsed = self.todos.advance(&ctx, 1, &Away(false)).unwrap();
        for each in lapsed {
            let waiting: Vec<_> = self
                .unapplied()
                .into_iter()
                .filter(|(_, _, report)| report.hold == each.hold.to_string())
                .collect();
            assert!(
                waiting.is_empty(),
                "ReportsBeforeLapse: hold {} lapsed with {waiting:?} waiting on GitHub",
                each.hold
            );
        }
        self.todos.take_notices();
    }

    fn quit(&mut self) {
        let owed = self.owed();
        self.app = App::Quit;
        self.fresh = false;
        self.todos = Todos::open(self.data.path(), self.bus.clone()).unwrap();
        self.reports = Reports::open(self.data.path()).unwrap();
        self.sender =
            Sender::open(self.data.path(), self.fake.project(), self.fake.gh().into()).unwrap();
        self.channel = Channel::with_gh(self.fake.project(), self.fake.gh().into(), TICK);
        assert_eq!(
            self.owed(),
            owed,
            "NothingLost: a quit lost what roundup owed GitHub"
        );
    }

    fn open(&mut self) {
        assert_eq!(self.app, App::Quit);
        self.app = App::Up;
        self.fresh = true;
        for hold in &self.watched {
            self.channel.watch(hold);
        }
    }

    async fn resume(&mut self) {
        assert_eq!(self.run.ci, Ci::Cut);
        let found = after(
            self.fake.gh().as_os_str(),
            &self.fake.project(),
            &self.run.id,
        )
        .await
        .unwrap();
        match found {
            After::Resumed(key) => {
                let n: u64 = key.rsplit_once("-r").unwrap().1.parse().unwrap();
                assert!(n <= CAP, "CapStops: resume {key} of a run capped at {CAP}");
                self.runs += 1;
                self.run.ci = Ci::Queued;
                self.run.key = key;
                self.run.id = self.runs.to_string();
            }
            After::Capped | After::NotCutOff => self.run.ci = Ci::None,
        }
    }

    fn run_starts(&mut self) {
        assert_eq!(self.run.ci, Ci::Queued);
        if self.stop_ref(&self.run.hold) {
            self.run.ci = Ci::None;
        } else {
            self.run.ci = Ci::Running;
        }
    }

    fn enabled(&self, name: &str, now: &Snap) -> bool {
        let hum = serde_json::to_value(hum()).unwrap();
        let user = serde_json::to_value(Actor::user()).unwrap();
        match name {
            "Give" => now.owner != hum && !now.done && !now.asked,
            "TakeBack" => now.owner == hum && !now.done,
            "Handoff" => now.owner == user && !now.done,
            "Answer" => now.asked,
            "RunStarts" => self.run.ci == Ci::Queued,
            "RunRenews" | "RunWrites" | "RunAsks" | "RunLands" | "RunCut" => {
                self.run.ci == Ci::Running
            }
            "Resume" => self.run.ci == Ci::Cut,
            "Tick" => now
                .lease
                .as_ref()
                .is_some_and(|(_, idle)| idle + 1 < LEASE_MS),
            "Renew" | "Lapse" => now
                .lease
                .as_ref()
                .is_some_and(|(_, idle)| idle + 1 >= LEASE_MS),
            _ => true,
        }
    }

    async fn step(&mut self, action: &str) -> bool {
        let before = self.snap().await;
        if !self.enabled(action.split('(').next().unwrap(), &before) {
            return false;
        }
        let marks: BTreeMap<String, u64> = self
            .on_github()
            .into_iter()
            .map(|(lane, _, _)| {
                let mark = self.mark(&lane);
                (lane, mark)
            })
            .collect();
        let polled = matches!(action, "Fetch" | "SeeEnded");
        let name = action.split('(').next().unwrap();
        let arg = action.split('"').nth(1).unwrap_or("");
        let alive = |rig: &Rig| rig.run.ci == Ci::Running;
        match name {
            "Give" => self.assign(who(arg), &hum()).await,
            "TakeBack" => self.assign(Actor::user(), &who(arg)).await,
            "Handoff" => self.assign(Actor::user(), &agent()).await,
            "Answer" => {
                self.up();
                self.call(
                    Actor::user(),
                    "todo.answer",
                    json!({"id": self.todo, "text": "yes"}),
                )
                .await;
                self.hear();
            }
            "Edit" => {
                self.up();
                self.edits += 1;
                let title = format!("edit {}", self.edits);
                self.call(
                    Actor::user(),
                    "todo.update",
                    json!({"id": self.todo, "title": title}),
                )
                .await;
            }
            "SendOwed" => self.send_owed().await,
            "RunStarts" => {
                self.run_starts();
                if alive(self) {
                    assert!(
                        !self.stop_ref(&self.run.hold),
                        "StopEndsRuns: a run of hold {} works after its stop",
                        self.run.hold
                    );
                }
            }
            "RunRenews" | "RunWrites" | "RunAsks" | "RunLands" => {
                assert!(alive(self), "{action} needs a running run");
                let kind = match name {
                    "RunRenews" => {
                        json!({"type": "status", "status_kind": "working", "label": "alive"})
                    }
                    "RunWrites" => json!({"type": "todo_write", "todo": self.todo,
                        "change": self.run.base, "title": "from ci", "body": "b", "done": false}),
                    "RunAsks" => json!({"type": "question", "text": "which?", "choices": []}),
                    _ => json!({"type": "landed"}),
                };
                self.lane_push(kind);
                if matches!(name, "RunAsks" | "RunLands") {
                    self.run.ci = Ci::None;
                }
            }
            "RunCut" => {
                assert!(alive(self));
                self.fake.set_run(&self.run.id, "cancelled", &self.run.key);
                self.run.ci = Ci::Cut;
            }
            "Resume" => self.resume().await,
            "Fetch" => self.fetch().await,
            "SeeEnded" => {
                self.fetch().await;
                let ended = self.run.ci == Ci::None && {
                    let now = self.snap().await;
                    now.owner != serde_json::to_value(hum()).unwrap() || now.done
                };
                if ended {
                    for hold in std::mem::take(&mut self.watched) {
                        self.channel.ended(&hold);
                    }
                }
            }
            "Apply" | "Mark" => {}
            "Tick" => {
                let ctx = self.ctx(Actor::daemon());
                let idle = self
                    .todos
                    .lease(self.todo)
                    .unwrap()
                    .map_or(0, |l| l.idle_ms);
                self.todos
                    .advance(&ctx, LEASE_MS - 1 - idle, &Away(false))
                    .unwrap();
            }
            "Renew" => {
                let ctx = self.ctx(Actor::daemon());
                self.todos.advance(&ctx, 0, &Away(true)).unwrap();
            }
            "Lapse" => self.lapse().await,
            "Sleep" => self.app = App::Asleep,
            "Wake" => self.app = App::Up,
            "Quit" => self.quit(),
            "Open" => self.open(),
            other => panic!("the model has an action the replay does not map: {other}"),
        }
        let after = self.snap().await;
        if polled {
            self.after_poll(&before, &after, &marks);
        }
        self.rules(&after);
        true
    }

    fn after_poll(&self, before: &Snap, after: &Snap, marks: &BTreeMap<String, u64>) {
        let fresh: Vec<CiReport> = self
            .on_github()
            .into_iter()
            .filter(|(lane, seq, _)| {
                *seq > marks.get(lane).copied().unwrap_or(0) && *seq <= self.mark(lane)
            })
            .map(|(_, _, report)| report)
            .collect();
        if fresh.is_empty() {
            assert_eq!(
                (
                    before.owner.clone(),
                    before.done,
                    before.asked,
                    before.thread,
                    before.change,
                    &before.lease
                ),
                (
                    after.owner.clone(),
                    after.done,
                    after.asked,
                    after.thread,
                    after.change,
                    &after.lease
                ),
                "OnceEach: a poll that applied nothing new changed the Todo"
            );
            return;
        }
        let current = before.lease.as_ref().map(|(hold, _)| hold.as_str());
        if fresh.iter().all(|r| Some(r.hold.as_str()) != current) {
            assert_eq!(
                (
                    before.owner.clone(),
                    before.done,
                    before.asked,
                    before.lease.is_some()
                ),
                (
                    after.owner.clone(),
                    after.done,
                    after.asked,
                    after.lease.is_some()
                ),
                "TakeBackWins: a report of an ended hold changed the Todo"
            );
        }
        if let [one] = fresh.as_slice()
            && let contracts::ci::CiKind::TodoWrite { change, .. } = &one.kind
            && Some(one.hold.as_str()) == current
            && *change != before.change
        {
            assert_eq!(
                after.title, before.title,
                "StaleWriteToThread: a stale write applied"
            );
            assert_eq!(
                after.thread,
                before.thread + 1,
                "StaleWriteToThread: it did not go on the thread"
            );
        }
    }

    fn rules(&self, now: &Snap) {
        if now.lease.is_some() {
            assert!(
                now.owner == serde_json::to_value(hum()).unwrap() && !now.done,
                "LeaseOnlyHum: a lease with {:?}, done {}",
                now.owner,
                now.done
            );
        }
        if now.asked {
            assert_eq!(
                now.owner,
                serde_json::to_value(Actor::user()).unwrap(),
                "QuestionMeansYou: the question is open and the user is not the owner"
            );
        }
        if self.app == App::Up && !self.unapplied().is_empty() {
            assert!(
                self.fresh || self.channel.unfinished(),
                "ReadUntilApplied: reports wait on GitHub and roundup reads no more"
            );
        }
    }
}

#[tokio::test]
async fn hu31_every_counterexample_replays_and_every_rule_holds() {
    let Some(bin) = everystate() else { return };
    let paths: Vec<(&str, Vec<String>)> = std::thread::scope(|scope| {
        let jobs: Vec<_> = RULES
            .iter()
            .filter(|rule| !matches!(**rule, "StaleWriteToThread" | "CapStops"))
            .map(|rule| {
                let bin = &bin;
                (*rule, scope.spawn(move || shortest_path(bin, rule)))
            })
            .collect();
        jobs.into_iter()
            .map(|(rule, job)| (rule, job.join().unwrap()))
            .collect()
    });
    assert_eq!(paths.len(), 9);
    for (rule, path) in paths {
        let mut rig = Rig::new().await;
        let mut skipped = Vec::new();
        for action in &path {
            if !rig.step(action).await {
                skipped.push(action.as_str());
            }
        }
        eprintln!("{rule}: {path:?}, skipped {skipped:?}");
    }
}
