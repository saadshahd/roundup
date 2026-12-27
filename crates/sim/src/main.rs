//! `sim`: runs roundup's real Daemon in a pretend world, stops it at a chosen effect, and tells what became of every
//! order.

mod agy;
mod app;
mod claude;
mod codex;
mod composer;
mod core;
mod deck;
mod engine;
mod fate;
mod flow;
mod judge;
mod ledger;
mod link;
mod model;
mod opencode;
mod process;
mod run;
mod stage;
mod sweep;
mod town;
mod trace;
mod user;

use clap::{Args, Parser, Subcommand};
use engine::Engine;
use fate::{Fault, Harm};
use flow::Scenario;
use run::{Outcome, Request};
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
    /// One run.
    Run {
        #[command(flatten)]
        world: Place,
        #[arg(long)]
        seed: u64,
        /// Writes what a person would want to see.
        #[arg(long)]
        trace: Option<PathBuf>,
        /// Keeps the world's logs in this folder.
        #[arg(long)]
        logs: Option<PathBuf>,
    },
    /// One run per moment of one story: every place where the Daemon does something new.
    Sweep {
        #[command(flatten)]
        world: Place,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[command(flatten)]
        crew: Crew,
        /// Which faults; each stands at each moment.
        #[arg(long, value_delimiter = ',', default_value = "kill-before")]
        faults: Vec<Harm>,
        /// Takes only every so many moments.
        #[arg(long, default_value_t = 1)]
        every: usize,
    },
    /// Many stories, each with faults at moments that its seed chooses.
    Search {
        #[command(flatten)]
        world: Place,
        /// As `1..1000`; the end is left out.
        #[arg(long, value_parser = seeds)]
        seeds: Range<u64>,
        #[command(flatten)]
        crew: Crew,
        /// Which faults to choose from; without any, nothing goes wrong.
        #[arg(long, value_delimiter = ',')]
        faults: Vec<Harm>,
        /// How many faults one run has.
        #[arg(long, default_value_t = 1)]
        count: usize,
    },
}

#[derive(Args, Clone)]
pub struct Crew {
    /// How many worlds run beside each other; each needs a CPU.
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// Each broken run leaves what it printed and its trace here.
    #[arg(long)]
    out: PathBuf,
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
    /// The folder with `rupd` and `rup`; by default the one of this program.
    #[arg(long)]
    bin: Option<PathBuf>,
    /// Gives the programs of the world the habits of real ones: slow, forgetful, mortal.
    #[arg(long)]
    habits: bool,
    /// The number of the Daemon's effect at which a fault stands; one for each `--fault`, in their order.
    #[arg(long)]
    at: Vec<u64>,
    #[arg(long)]
    fault: Vec<Harm>,
    /// The programs of the first agent, the second and so on; the last one is for all that follow. By default Claude Code, or
    /// with `--habits` what the seed says.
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

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let good = match command {
        Command::Run {
            world,
            seed,
            trace,
            logs,
        } => {
            sim::isolate::enter();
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
