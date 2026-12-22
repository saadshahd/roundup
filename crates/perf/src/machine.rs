use std::collections::BTreeMap;

use crate::Error;
use crate::error::Unmatched;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const LINUX_METRICS: [&str; 5] = [
    "ping_p95_ms",
    "rail_tree_40_p95_ms",
    "rss_extra_mb",
    "terminal_write_p95_ms",
    "write_to_output_p95_ms",
];

const BUILDERS: [(&str, &str); 5] = [
    ("linux-9v45", "AMD EPYC 9V45 96-Core Processor"),
    ("linux-7763", "AMD EPYC 7763 64-Core Processor"),
    ("linux-9v74", "AMD EPYC 9V74 80-Core Processor"),
    ("linux-8573c", "INTEL(R) XEON(R) PLATINUM 8573C"),
    (
        "linux-8370c",
        "Intel(R) Xeon(R) Platinum 8370C CPU @ 2.80GHz",
    ),
];

pub const BOXD: &str = "linux-boxd";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Machine {
    pub distro_id: Option<String>,
    pub version_id: Option<String>,
    pub arch: Option<String>,
    pub cpu_model: Option<String>,
    pub online_cpus: Option<String>,
    pub available_cpus: Option<usize>,
    pub affinity: Option<String>,
    pub kernel: Option<String>,
    pub shell: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Class {
    pub key: String,
    pub provenance: String,
    pub machine: Machine,
}

pub type Provenance = BTreeMap<String, String>;

pub fn read_provenance(path: &Path) -> Result<Provenance, Box<dyn std::error::Error>> {
    serde_json::from_slice(
        &std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?,
    )
    .map_err(|err| format!("{}: {err}", path.display()).into())
}

fn os_release_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        line.strip_prefix(key)?
            .strip_prefix('=')
            .map(|value| value.trim().trim_matches('"').to_string())
    })
}

fn labelled(text: &str, label: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (head, value) = line.split_once(':')?;

        (head.trim() == label).then(|| value.trim().to_string())
    })
}

pub fn parse(
    os_release: &str,
    lscpu: &str,
    online: &str,
    status: &str,
    available_cpus: usize,
) -> Machine {
    Machine {
        distro_id: os_release_value(os_release, "ID"),
        version_id: os_release_value(os_release, "VERSION_ID"),
        arch: labelled(lscpu, "Architecture"),
        cpu_model: labelled(lscpu, "Model name"),
        online_cpus: Some(online.trim().to_string()).filter(|text| !text.is_empty()),
        available_cpus: Some(available_cpus),
        affinity: labelled(status, "Cpus_allowed_list"),
        kernel: None,
        shell: None,
    }
}

pub fn read() -> Machine {
    let file = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let lscpu = std::process::Command::new("lscpu")
        .env("LC_ALL", "C")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let cpus = std::thread::available_parallelism().map_or(0, |n| n.get());
    let mut machine = parse(
        &file("/etc/os-release"),
        &lscpu,
        &file("/sys/devices/system/cpu/online"),
        &file("/proc/self/status"),
        cpus,
    );

    machine.kernel =
        Some(file("/proc/sys/kernel/osrelease").trim().to_string()).filter(|k| !k.is_empty());
    machine.shell = std::env::var("SHELL").ok();
    machine
}

fn require<'a>(field: &'a Option<String>, name: &'static str) -> Result<&'a str, Error> {
    field.as_deref().ok_or(Error::MachineFieldMissing(name))
}

fn builder_key(machine: &Machine) -> Result<Option<&'static str>, Error> {
    let model = require(&machine.cpu_model, "cpu model")?;

    Ok(BUILDERS
        .iter()
        .find_map(|(key, exact)| (*exact == model).then_some(*key)))
}

pub fn classify(machine: &Machine) -> Result<&'static str, Error> {
    let distro = require(&machine.distro_id, "ID in /etc/os-release")?;
    let version = require(&machine.version_id, "VERSION_ID in /etc/os-release")?;
    let arch = require(&machine.arch, "architecture")?;
    let model = require(&machine.cpu_model, "cpu model")?;
    let online = require(&machine.online_cpus, "online cpu set")?;
    let affinity = require(&machine.affinity, "Cpus_allowed_list")?;
    let available = machine
        .available_cpus
        .filter(|&n| n > 0)
        .ok_or(Error::MachineFieldMissing("available cpu count"))?;

    if distro != "ubuntu" || arch != "x86_64" {
        return Err(Error::UnsupportedHost {
            distro: distro.into(),
            version: version.into(),
            arch: arch.into(),
        });
    }

    if online == "0-3" && available == 4 && affinity == "0-3" && version == "24.04" {
        return builder_key(machine)?.ok_or_else(|| Error::UnsupportedBuilder(model.into()));
    }

    if online == "0-1" && available == 2 && affinity == "0-1" && model.starts_with("AMD EPYC") {
        return Ok(BOXD);
    }

    Err(Error::UnmatchedClass(Box::new(Unmatched {
        distro: distro.into(),
        version: version.into(),
        arch: arch.into(),
        model: model.into(),
        online: online.into(),
        available,
        affinity: affinity.into(),
    })))
}

pub fn select(
    machine: &Machine,
    provenance: &Provenance,
    has_baseline: impl Fn(&str, &str) -> bool,
) -> Result<Class, Error> {
    let key = classify(machine)?;
    let source = provenance
        .get(key)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| Error::MissingProvenance(key.into()))?;

    if let Some(metric) = LINUX_METRICS
        .iter()
        .find(|metric| !has_baseline(metric, key))
    {
        return Err(Error::MissingBaseline {
            key: key.into(),
            metric: (*metric).into(),
        });
    }

    Ok(Class {
        key: key.to_string(),
        provenance: source.clone(),
        machine: machine.clone(),
    })
}

#[derive(Debug)]
pub enum Comparison {
    Stored(Class),
    Paired(Class),
}

pub fn comparison(
    machine: &Machine,
    provenance: &Provenance,
    budgets: &crate::budget::Budgets,
) -> Result<Comparison, Error> {
    let key = classify(machine)?;
    let selected = select(machine, provenance, |metric, key| {
        budgets
            .get(metric)
            .is_some_and(|b| b.baseline.contains_key(key))
    });
    match selected {
        Ok(class) => Ok(Comparison::Stored(class)),
        Err(error) if key == BOXD => Err(error),
        Err(_) => Ok(Comparison::Paired(Class {
            key: key.into(),
            provenance: provenance.get(key).cloned().unwrap_or_default(),
            machine: machine.clone(),
        })),
    }
}
