use crate::app::App;
use crate::engine::{Engine, Team};
use crate::fate::{self, Fault, Harm};
use crate::faults::NEEDS_SPACE;
use crate::flow::Scenario;
use crate::judge::{Finding, Shown, Verdict, judge, stuck};
use crate::ledger::Answer;
use crate::stage::{Late, Stage};
use crate::town::{self, Habits, Town};
use crate::trace::{Trace, order_name, plain};
use crate::{Config, FaultId, Plan, World};
use futures::executor::LocalPool;
use futures::future::try_join_all;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

const REST: Duration = Duration::from_secs(300);
const SHUFFLE: u32 = 20_000;
const LIMIT: Duration = Duration::from_hours(4);

#[derive(Clone, Debug)]
pub struct Request {
    pub scenario: Scenario,
    pub seed: u64,
    pub faults: Vec<Fault>,
    pub bin: Option<PathBuf>,
    pub habits: bool,
    pub team: Vec<Engine>,
    pub shuffle: bool,
}

impl Request {
    pub fn team(&self) -> Vec<Engine> {
        let of = |number: u64| Engine::ALL[(number % 4) as usize];
        match (&self.team[..], self.habits) {
            ([], false) => vec![Engine::Claude],
            ([], true) => vec![of(self.seed), of(self.seed / 4)],
            (asked, _) => asked.to_vec(),
        }
    }

    pub fn team_name(&self) -> String {
        let programs: Vec<_> = self.team().into_iter().map(Engine::program).collect();
        programs.join(",")
    }

    pub fn replay(&self) -> String {
        let mut line = format!(
            "sim run --scenario {} --seed {}",
            self.scenario.name(),
            self.seed
        );
        for fault in &self.faults {
            line += &format!(" --at {} --fault {}", fault.at, fault.harm.name());
        }
        if self.habits || self.team() != [Engine::Claude] {
            line += &format!(" --team {}", self.team_name());
        }
        if self.habits {
            line += " --habits";
        }
        if self.shuffle {
            line += " --shuffle";
        }
        if let Some(bin) = &self.bin {
            line += &format!(" --bin {}", bin.display());
        }
        line
    }
}

pub struct Outcome {
    pub violations: Vec<String>,
    pub orders: usize,
    pub effects: u64,
    pub played: Duration,
    pub took: Duration,
    pub hash: u64,
    pub trace: Value,
}

fn furnish(world: &World, bin: &Path) {
    let root = world.root();
    let own = std::env::current_exe().expect("the path of this program");
    let stand_in = own.with_file_name("sim-stand-in");
    for name in ["rupd", "rup"] {
        let target = bin.join(name);
        assert!(target.exists(), "{} is not built", target.display());
        symlink(target, root.join("bin").join(name)).expect("a program of the world");
    }
    let programs = Engine::ALL.map(Engine::program);
    for name in std::iter::once("herdr-core").chain(programs) {
        std::fs::copy(&stand_in, root.join("bin").join(name)).expect("sim-stand-in is built");
    }
    let sidecar = root.join("sidecar");
    std::fs::create_dir(&sidecar).expect("the folder of roundup's Node");
    std::fs::copy(&stand_in, sidecar.join("node")).expect("sim-stand-in is built");
    std::fs::write(sidecar.join("list.mjs"), "").expect("the script of roundup's Node");
}

fn found(root: &Path, name: &str) -> PathBuf {
    let project = root.join("home").join(name);
    std::fs::create_dir(&project).expect("the project");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["commit", "-q", "--allow-empty", "-m", "Start"],
    ] {
        let status = Command::new("git")
            .args(args)
            .current_dir(&project)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.join("home"))
            .envs([
                ("GIT_AUTHOR_NAME", "Sim"),
                ("GIT_AUTHOR_EMAIL", "sim@example.invalid"),
            ])
            .envs([
                ("GIT_COMMITTER_NAME", "Sim"),
                ("GIT_COMMITTER_EMAIL", "sim@example.invalid"),
            ])
            .envs([
                ("GIT_AUTHOR_DATE", "@1893000000 +0000"),
                ("GIT_COMMITTER_DATE", "@1893000000 +0000"),
            ])
            .stdin(Stdio::null())
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?} failed");
    }
    project
}

pub fn run(request: &Request, logs: Option<&Path>) -> Outcome {
    let begun = Instant::now();
    let mut world = World::new(&Config {
        seed: request.seed,
        shuffle: if request.shuffle { SHUFFLE } else { 0 },
        power_loss: request
            .faults
            .iter()
            .any(|fault| fault.harm == Harm::PowerLoss),
        ..Config::default()
    });
    let own = std::env::current_exe().expect("the path of this program");
    let bin = request
        .bin
        .clone()
        .unwrap_or_else(|| own.parent().expect("a folder").to_owned());
    furnish(&world, &bin);
    let names = &["shop", "farm"][..request.scenario.projects()];
    let projects: Vec<PathBuf> = names
        .iter()
        .map(|name| found(&world.root(), name))
        .collect();
    world.faults().target("rupd");
    let arm = |fault: &Fault| {
        let (action, when) = fault.harm.plan();
        let classes = if fault.harm == Harm::DiskFull {
            NEEDS_SPACE
        } else {
            &[]
        };
        let plan = Plan {
            classes,
            ..Plan::new(action, when, fault.at)
        };
        (*fault, world.faults().arm(&plan))
    };
    let armed: Vec<(Fault, FaultId)> = request.faults.iter().map(arm).collect();
    let mut pool = LocalPool::new();
    let stage = Stage::new(world, &pool, request.seed);
    let trace: Rc<RefCell<Trace>> = Rc::default();
    let habits = if request.habits {
        Habits {
            slow_start: 15,
            late_hook: 2,
            dies_in_turn: 2,
            failed_turn: 3,
            compacts: 4,
            refuses_resume: 5,
            slow_to_end: 15,
            notes_run_prompt_hook: stage.chance(50),
        }
    } else {
        Habits::default()
    };
    let team = Rc::new(Team::new(&request.team()));
    let mut projects = projects.into_iter();
    let app = |project| App::new(&stage, &trace, project);
    let first = app(projects.next().expect("a Project"));
    let first = Town::new(&stage, Rc::clone(&trace), first, habits, team);
    let others = projects.zip(1..).map(|(folder, project)| Town {
        app: app(folder),
        project,
        ..first.clone()
    });
    let mut towns: Vec<Rc<Town>> = others.map(Rc::new).collect();
    towns.insert(0, Rc::new(first));
    town::open(&towns);
    for town in &towns {
        town.app.open();
        stage.play(fate::resume_ended(Rc::clone(town)));
        stage.play(fate::open_again(Rc::clone(town)));
    }
    stage.play(fate::befall(towns.clone(), armed.clone()));
    let story = {
        let towns = towns.clone();
        let scenario = request.scenario;
        async move {
            scenario.play(towns.clone()).await;
            towns[0].stage.after(REST).await;
            let shows = towns.iter().map(|town| async {
                let tree = town.app.ask("rail.tree", json!({})).await?;
                let messages = town.app.ask("message.list", json!({})).await?;
                let asks = town.app.ask("ask.list", json!({})).await?;
                Ok::<_, String>((tree, messages, asks))
            });
            try_join_all(shows).await
        }
    };
    let ended = stage.run(&mut pool, LIMIT, story);
    let mut violations = Vec::new();
    let mut shown = Shown {
        tree: json!([]),
        messages: json!([]),
        asks: json!([]),
        wall: towns[0].wall(),
    };
    match ended {
        Ok(Ok(shows)) => {
            for (town, (tree, mut messages, mut asks)) in towns.iter().zip(shows) {
                town.learn(&tree);
                if logs.is_some() {
                    eprintln!("{tree:#}\n{messages:#}");
                }
                for message in messages.as_array_mut().expect("a list of Messages") {
                    message["project"] = town.project.into();
                    push(&mut shown.messages, message.take());
                }
                for ask in asks.as_array_mut().expect("a list of Asks") {
                    push(&mut shown.asks, ask.take());
                }
                push(&mut shown.tree, tree);
            }
        }
        Ok(Err(why)) => violations.push(format!("roundup is not there at the end: {why}")),
        Err(Late) => violations.push(format!(
            "the story did not end within {} hours of the world",
            LIMIT.as_secs() / 3600
        )),
    }
    let town = &towns[0];
    let ledger = town.ledger.borrow();
    let findings = judge(&ledger, &town.names.borrow(), &shown);
    for (id, (order, finding)) in ledger.orders.iter().zip(&findings).enumerate() {
        if finding.verdict.broken() {
            violations.push(format!(
                "{} {:?} {} from {} to {}: \"{}\": {}",
                order_name(id),
                order.kind,
                finding.verdict.word(),
                order.from,
                order.to,
                order.text,
                finding.note
            ));
        }
    }
    violations.extend(stuck(&ledger, &shown));
    let place = stage.world.borrow().logs();
    let data = place.with_file_name("root/home/.roundup");
    let frozen = request
        .faults
        .iter()
        .any(|fault| fault.harm == Harm::Freeze);
    if !frozen {
        violations.extend(refused_save(&data.join("rupd.log")));
    }
    if let Some(folder) = logs {
        copy(&place, folder);
        for (own, name) in [
            (".roundup", "data"),
            (".claude", "claude"),
            (".codex", "codex"),
            (".local/share/opencode", "opencode"),
            (".gemini", "agy"),
        ] {
            copy(
                &place.with_file_name("root/home").join(own),
                &folder.join(name),
            );
        }
        let mut world = stage.world.borrow_mut();
        let mut faults = world.faults();
        let lines = faults.effects().iter().map(|effect| {
            format!(
                "{} {:.6} {:?} {} {} of {}\n",
                effect.n,
                effect.vtime.as_secs_f64(),
                effect.class,
                effect.path,
                effect.len,
                effect.pid
            )
        });
        std::fs::write(folder.join("effects"), lines.collect::<String>()).expect("the effects");
    }
    let mut world = stage.world.borrow_mut();
    let mut struck = Vec::new();
    for (fault, id) in &armed {
        let Some(number) = world.faults().hit(*id) else {
            continue;
        };
        struck.push(fault.harm.words());
        let mut faults = world.faults();
        if let Some(at) = faults.effects().iter().find(|effect| effect.n == number) {
            fault.harm.show(at.vtime, &mut town.trace.borrow_mut());
        }
    }
    let effects = world.faults().count();
    let trace = trace_of(request, town, &findings, &violations, &struck, effects);
    Outcome {
        orders: ledger.orders.len(),
        effects,
        played: world.clock().now(),
        took: begun.elapsed(),
        hash: world.hash(),
        violations,
        trace,
    }
}

fn refused_save(log: &Path) -> Option<String> {
    let log = std::fs::read(log).ok()?;
    let log = String::from_utf8_lossy(&log);
    let line = log.lines().find(|line| line.contains("is locked"))?;
    Some(format!("roundup did not save something: {line}"))
}

fn push(list: &mut Value, item: Value) {
    list.as_array_mut().expect("a list").push(item);
}

fn copy(from: &Path, to: &Path) {
    if !from.exists() {
        return;
    }
    let status = Command::new("cp")
        .arg("-r")
        .arg("-T")
        .arg(from)
        .arg(to)
        .status();
    assert!(
        status.is_ok_and(|status| status.success()),
        "cannot keep {}",
        from.display()
    );
}

fn headline(count: usize, findings: &[Finding], violations: &[String]) -> String {
    let kinds = [
        Verdict::Lost,
        Verdict::Repeated,
        Verdict::WrongAgent,
        Verdict::Unwanted,
        Verdict::Late,
    ];
    let wrong: Vec<String> = kinds
        .iter()
        .filter_map(|kind| {
            let many = findings
                .iter()
                .filter(|finding| finding.verdict == *kind)
                .count();
            let was = if many == 1 { "was" } else { "were" };
            let what = match kind {
                Verdict::Lost => "lost without a word",
                Verdict::Repeated => "given twice",
                Verdict::Unwanted => "given after it was taken back",
                Verdict::Late => "given at the wrong time",
                _ => "given to the wrong agent",
            };
            (many > 0).then(|| format!("{many} {was} {what}"))
        })
        .collect();
    match (&wrong[..], violations) {
        ([], []) => {
            format!("All {count} orders arrived once, or roundup said plainly that they did not")
        }
        ([], [first, ..]) => format!("The run did not come to a good end: {first}"),
        _ => format!("Of {count} orders, {}", wrong.join(" and ")),
    }
}

fn trace_of(
    request: &Request,
    town: &Town,
    findings: &[Finding],
    violations: &[String],
    struck: &[&str],
    effects: u64,
) -> Value {
    let ledger = town.ledger.borrow();
    let orders = ledger.orders.iter().zip(findings).enumerate().map(|(id, (order, finding))| {
        let answer = match order.answers.last() {
            Some(Answer::Accepted(_)) => "roundup said yes".to_owned(),
            Some(Answer::Refused(why)) => format!("roundup said no: {}", plain(why)),
            Some(Answer::Unknown(_)) => "no answer came".to_owned(),
            Some(Answer::Waiting) if order.ended => {
                "roundup brings this by itself when the agent has finished".to_owned()
            }
            Some(Answer::Waiting) | None => "still waiting for an answer".to_owned(),
        };
        json!({
            "id": order_name(id), "from": order.from, "to": order.to, "kind": format!("{:?}", order.kind),
            "text": order.text, "accepted": order.accepted(),
            "answer": answer, "reached": order.reached.iter().map(|reach| reach.at.as_millis() as u64).collect::<Vec<_>>(),
            "verdict": finding.verdict.word(), "note": finding.note,
        })
    });
    let count = ledger.orders.len();
    let headline = headline(count, findings, violations);
    let fault = match (&request.faults[..], struck) {
        ([], _) => "nothing goes wrong".to_owned(),
        (_, []) => "the moment for the stop never came".to_owned(),
        _ => struck.join("; then "),
    };
    json!({
        "headline": headline, "seed": request.seed, "team": request.team_name(), "scenario": request.scenario.name(), "fault": fault, "effects": effects,
        "events": town.trace.borrow().events, "orders": orders.collect::<Vec<_>>(),
    })
}
