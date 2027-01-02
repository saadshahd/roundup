use crate::engine::Engine;
use crate::fate::{Fault, Harm};
use crate::flow::Scenario;
use crate::isolate;
use crate::run::{self, Outcome, Request};
use crate::sweep;
use clap::{Args, Parser, Subcommand};
use std::ops::Range;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Run {
        #[command(flatten)]
        world: Place,
        #[arg(long)]
        seed: u64,
        #[arg(long)]
        trace: Option<PathBuf>,
        #[arg(long)]
        logs: Option<PathBuf>,
    },
    Sweep {
        #[command(flatten)]
        world: Place,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[command(flatten)]
        crew: Crew,
        #[arg(long, value_delimiter = ',', default_value = "kill-before")]
        faults: Vec<Harm>,
        #[arg(long, default_value_t = 1)]
        every: usize,
    },
    Search {
        #[command(flatten)]
        world: Place,
        #[arg(long, value_parser = seeds)]
        seeds: Range<u64>,
        #[command(flatten)]
        crew: Crew,
        #[arg(long, value_delimiter = ',')]
        faults: Vec<Harm>,
        #[arg(long, default_value_t = 1)]
        count: usize,
    },
}

#[derive(Args, Clone)]
pub struct Crew {
    #[arg(long, default_value_t = 1)]
    pub jobs: usize,
    #[arg(long)]
    pub out: PathBuf,
}

fn seeds(text: &str) -> Result<Range<u64>, String> {
    let ends = text
        .split_once("..")
        .and_then(|(from, to)| Some(from.parse().ok()?..to.parse().ok()?));
    ends.ok_or_else(|| format!("{text} is not like 1..1000"))
}

#[derive(Args, Clone)]
struct Place {
    #[arg(long)]
    scenario: Scenario,
    #[arg(long)]
    bin: Option<PathBuf>,
    #[arg(long)]
    habits: bool,
    #[arg(long)]
    shuffle: bool,
    #[arg(long)]
    at: Vec<u64>,
    #[arg(long)]
    fault: Vec<Harm>,
    #[arg(long, value_delimiter = ',')]
    team: Vec<Engine>,
}

impl Place {
    fn request(self) -> Request {
        assert_eq!(
            self.at.len(),
            self.fault.len(),
            "each --fault needs its --at"
        );
        let faults = self.at.into_iter().zip(self.fault);
        Request {
            scenario: self.scenario,
            seed: 1,
            faults: faults.map(|(at, harm)| Fault { at, harm }).collect(),
            bin: self.bin,
            habits: self.habits,
            team: self.team,
            shuffle: self.shuffle,
        }
    }
}

fn report(request: &Request, outcome: &Outcome) {
    let harms = request
        .faults
        .iter()
        .map(|fault| format!("{} at {}", fault.harm.name(), fault.at));
    let harms = match harms.collect::<Vec<_>>().join(", ") {
        none if none.is_empty() => "unharmed".to_owned(),
        harms => harms,
    };
    println!(
        "{} {} seed {} {}: {} orders, {} effects, {:.0} s played in {:.1} s, log {:016x}",
        request.scenario.name(),
        request.team_name(),
        request.seed,
        harms,
        outcome.orders,
        outcome.effects,
        outcome.played.as_secs_f64(),
        outcome.took.as_secs_f64(),
        outcome.hash,
    );
    for violation in &outcome.violations {
        println!("  BROKEN {violation}");
    }
    if !outcome.violations.is_empty() {
        println!("  replay: {}", request.replay());
    }
}

pub fn main() -> ExitCode {
    let command = Cli::parse().command;
    let good = match command {
        Command::Run {
            world,
            seed,
            trace,
            logs,
        } => {
            isolate::enter();
            let request = Request {
                seed,
                ..world.request()
            };
            let outcome = run::run(&request, logs.as_deref());
            report(&request, &outcome);
            if let Some(path) = trace {
                std::fs::write(&path, format!("{:#}\n", outcome.trace)).expect("the trace");
            }
            outcome.violations.is_empty()
        }
        Command::Sweep {
            world,
            seed,
            crew,
            faults,
            every,
        } => {
            let request = Request {
                seed,
                ..world.request()
            };
            let moments = sweep::moments(&request, &crew.out);
            println!("{} moments", moments.len());
            let at = |harm| {
                moments
                    .iter()
                    .step_by(every)
                    .map(move |at| Fault { at: *at, harm })
            };
            let requests = faults.into_iter().flat_map(at).map(|fault| {
                let mut request = request.clone();
                request.faults.push(fault);
                request
            });
            sweep::play(&requests.collect::<Vec<_>>(), &crew)
        }
        Command::Search {
            world,
            seeds,
            crew,
            faults,
            count,
        } => {
            let request = world.request();
            let effects = sweep::effects(&request, &crew.out);
            let requests = seeds.map(|seed| Request {
                seed,
                faults: sweep::chosen(seed, &faults, count, effects),
                ..request.clone()
            });
            sweep::play(&requests.collect::<Vec<_>>(), &crew)
        }
    };
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
