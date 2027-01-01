use crate::cli::Crew;
use crate::fate::{Fault, Harm};
use crate::run::Request;
use rand::rngs::Xoshiro256PlusPlus;
use rand::{RngExt, SeedableRng};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const SOON: u64 = 1_500;

fn sim(request: &Request, more: &[&str]) -> Output {
    let program = std::env::current_exe().expect("the path of this program");
    let line = request.replay();
    let args = line.split(' ').skip(1);
    Command::new(program)
        .args(args)
        .args(more)
        .output()
        .expect("this program runs")
}

pub fn moments(request: &Request, out: &Path) -> Vec<u64> {
    let folder = out.join("unharmed");
    fs::create_dir_all(out).expect("the folder for results");
    drop(fs::remove_dir_all(&folder));
    let ran = sim(request, &["--logs", folder.to_str().expect("a plain path")]);
    let said = String::from_utf8_lossy(&ran.stdout);
    match ran.status.code() {
        Some(0) => {}
        Some(1) => print!("Broken without any fault, and so probably in every run below: {said}"),
        _ => panic!("the unharmed run failed: {said}"),
    }
    let effects = fs::read_to_string(folder.join("effects")).expect("the effects");
    let mut before = String::new();
    let mut moments = Vec::new();
    for effect in effects.lines() {
        let mut fields = effect.split(' ');
        let (Some(number), Some(_), Some(class), Some(path)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            panic!("not an effect: {effect}");
        };
        let launch = path
            .split_inclusive('/')
            .scan(String::new(), |so_far, part| {
                so_far.push_str(part);
                Some((
                    so_far.clone(),
                    part.contains("-plugins-")
                        || part.contains("-runtime-")
                        || part == "moo/"
                        || part.starts_with(".tmp"),
                ))
            });
        let place = launch
            .into_iter()
            .find_map(|(folder, is_launch)| is_launch.then_some(folder));
        let stretch = place.unwrap_or_else(|| format!("{class} {path}"));
        if stretch != before {
            moments.push(number.parse().expect("a number"));
            before = stretch;
        }
    }
    moments
}

pub fn chosen(seed: u64, harms: &[Harm], count: usize, effects: u64) -> Vec<Fault> {
    if harms.is_empty() {
        return Vec::new();
    }
    let mut random = Xoshiro256PlusPlus::seed_from_u64(seed ^ 0x5eed);
    let mut faults: Vec<Fault> = Vec::new();
    for _ in 0..count {
        let near = faults.last().filter(|_| random.random_bool(0.5));
        let at = near.map_or(1..effects, |last| last.at + 1..last.at + SOON);
        faults.push(Fault {
            at: random.random_range(at),
            harm: harms[random.random_range(0..harms.len())],
        });
    }
    faults
}

pub fn effects(request: &Request, out: &Path) -> u64 {
    fs::create_dir_all(out).expect("the folder for results");
    let trace = out.join("unharmed.json");
    let ran = sim(request, &["--trace", trace.to_str().expect("a plain path")]);
    let played = fs::read(&trace).unwrap_or_else(|error| {
        panic!("{error}: {}", String::from_utf8_lossy(&ran.stderr));
    });
    let played: Value = serde_json::from_slice(&played).expect("a trace");
    played["effects"].as_u64().expect("the number of effects")
}

#[derive(Default)]
struct Tally {
    runs: usize,
    broken: usize,
    verdicts: BTreeMap<String, usize>,
}

impl Tally {
    fn add(&mut self, broken: bool, trace: &Value) {
        self.runs += 1;
        self.broken += usize::from(broken);
        for order in trace["orders"].as_array().into_iter().flatten() {
            let verdict = order["verdict"].as_str().unwrap_or("?").to_owned();
            *self.verdicts.entry(verdict).or_default() += 1;
        }
    }
}

pub fn play(requests: &[Request], crew: &Crew) -> bool {
    fs::create_dir_all(&crew.out).expect("the folder for results");
    let begun = Instant::now();
    let next = AtomicUsize::new(0);
    let tallies = Mutex::new(BTreeMap::<String, Tally>::new());
    std::thread::scope(|scope| {
        for _ in 0..crew.jobs {
            scope.spawn(|| {
                while let Some(request) = requests.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let name = request
                        .replay()
                        .replace("sim run --scenario ", "")
                        .replace([' ', '/'], "_");
                    let trace = crew.out.join(format!("{name}.json"));
                    let ran = sim(request, &["--trace", trace.to_str().expect("a plain path")]);
                    let clean = ran.status.success();
                    let played = fs::read(&trace).unwrap_or_default();
                    let played = serde_json::from_slice(&played).unwrap_or_default();
                    let fault = match &request.faults[..] {
                        [] => "unharmed".to_owned(),
                        [fault] => fault.harm.name().to_owned(),
                        faults => format!("{} faults", faults.len()),
                    };
                    let mut all = tallies.lock().expect("no run panics here");
                    all.entry(fault).or_default().add(!clean, &played);
                    drop(all);
                    if clean {
                        drop(fs::remove_file(&trace));
                        continue;
                    }
                    let mut said = String::from_utf8_lossy(&ran.stdout).into_owned();
                    if ran.status.code() != Some(1) {
                        let crash = String::from_utf8_lossy(&ran.stderr);
                        said += &format!(
                            "  THE SIMULATOR FAILED {}: {crash}\n  replay: {}\n",
                            ran.status,
                            request.replay()
                        );
                    }
                    fs::write(crew.out.join(format!("{name}.txt")), &said).expect("a result");
                    print!("{said}");
                }
            });
        }
    });
    let tallies = tallies.into_inner().expect("no run panics here");
    for (fault, tally) in &tallies {
        println!(
            "{fault}: {} runs, {} broken, orders {:?}",
            tally.runs, tally.broken, tally.verdicts
        );
    }
    let broken: usize = tallies.values().map(|tally| tally.broken).sum();
    let minutes = begun.elapsed().as_secs_f64() / 60.0;
    println!(
        "{} runs, {broken} broken, {:.0} a minute",
        requests.len(),
        requests.len() as f64 / minutes
    );
    broken == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim26_a_seed_chooses_its_harms_and_their_moments() {
        let harms = [Harm::KillBefore, Harm::Quit];
        let chosen = |seed| -> Vec<(u64, Harm)> {
            let faults = chosen(seed, &harms, 3, 9_000);
            faults.iter().map(|fault| (fault.at, fault.harm)).collect()
        };
        for seed in 1..50 {
            assert_eq!(chosen(seed), chosen(seed));
            assert!(
                chosen(seed)
                    .iter()
                    .all(|(at, harm)| *at > 0 && harms.contains(harm))
            );
        }
        assert_ne!(chosen(1), chosen(2));
        assert!(super::chosen(1, &[], 3, 9_000).is_empty());
    }
}
