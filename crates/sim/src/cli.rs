use crate::fate::{Fault, Harm};
use crate::flow::Scenario;
use crate::isolate;
use crate::run::{self, Outcome, Request};
use clap::{Args, Parser, Subcommand};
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
}

#[derive(Args, Clone)]
struct Place {
    #[arg(long)]
    scenario: Scenario,
    #[arg(long)]
    bin: Option<PathBuf>,
    #[arg(long)]
    at: Vec<u64>,
    #[arg(long)]
    fault: Vec<Harm>,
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
        "{} seed {} {}: {} orders, {} effects, {:.0} s played in {:.1} s, log {:016x}",
        request.scenario.name(),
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
    let good = match Cli::parse().command {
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
    };
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
