use sim_page::{Class, FAULTS, NAME, Page, RING, action, fault};
use std::sync::atomic::Ordering::{Relaxed, SeqCst};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub n: u64,
    pub class: Class,
    pub path: String,
    pub len: u32,
    pub pid: u32,
    pub vtime: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Kill,
    PowerLoss,
    Fail {
        errno: i32,
        count: Option<u64>,
        window: Option<Duration>,
    },
    Delay(Duration),
    Park,
}

#[derive(Clone, Copy, Debug)]
pub struct Plan<'a> {
    pub action: Action,
    pub when: u32,
    pub at: u64,
    pub classes: &'a [Class],
    pub path: &'a str,
    pub skip: u64,
}

impl Plan<'_> {
    pub const fn new(action: Action, when: u32, at: u64) -> Self {
        Self {
            action,
            when,
            at,
            classes: &[],
            path: "",
            skip: 0,
        }
    }
}

pub const NEEDS_SPACE: &[Class] = &[
    Class::Create,
    Class::Write,
    Class::Truncate,
    Class::Mkdir,
    Class::Link,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultId(usize);

pub struct Faults<'a> {
    pub(crate) page: &'a Page,
    pub(crate) log: &'a mut Log,
}

pub(crate) struct Log {
    seen: u64,
    keep: bool,
    effects: Vec<Effect>,
    pub hash: u64,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            seen: 0,
            keep: true,
            effects: Vec::new(),
            hash: 0xcbf2_9ce4_8422_2325,
        }
    }
}

impl Faults<'_> {
    pub fn target(&mut self, program: &str) {
        assert!(
            program.len() < NAME,
            "the program name {program} is too long"
        );
        sim_page::put(&self.page.target, program.as_bytes());
    }

    pub fn slow(&mut self, program: &str, delay: Duration) {
        assert!(
            program.len() < NAME,
            "the program name {program} is too long"
        );
        let mut name = [0; NAME];
        let free = self
            .page
            .slow
            .iter()
            .find(|slow| {
                slow.delay.load(Relaxed) == 0
                    || sim_page::get(&slow.name, &mut name) == program.as_bytes()
            })
            .expect("a free place for a slow program");
        sim_page::put(&free.name, program.as_bytes());
        free.delay.store(delay.as_nanos() as u64, SeqCst);
    }

    pub fn arm(&mut self, plan: &Plan) -> FaultId {
        let index = (0..FAULTS)
            .find(|index| matches!(self.page.faults[*index].state.load(SeqCst), fault::OFF))
            .expect("a free fault: clear the old ones");
        let to = &self.page.faults[index];
        let mut errno = 0;
        let (mut count, mut window, mut delay) = (0, 0, 0);
        let action = match plan.action {
            Action::Kill => action::KILL,
            Action::PowerLoss => {
                assert!(
                    self.page.journal.load(Relaxed) != 0,
                    "a power loss needs Config::power_loss"
                );
                action::POWER
            }
            Action::Fail {
                errno: error,
                count: most,
                window: time,
            } => {
                errno = error as u32;
                count = most.unwrap_or(0);
                window = time.map_or(0, |time| time.as_nanos() as u64);
                action::ERRNO
            }
            Action::Delay(time) => {
                delay = time.as_nanos() as u64;
                action::DELAY
            }
            Action::Park => action::PARK,
        };
        to.action.store(action, Relaxed);
        to.when.store(plan.when, Relaxed);
        to.classes.store(
            plan.classes
                .iter()
                .fold(0, |bits, class| bits | class.bit()),
            Relaxed,
        );
        to.at.store(plan.at, Relaxed);
        to.skip.store(plan.skip, Relaxed);
        to.errno.store(errno, Relaxed);
        to.hits.store(0, Relaxed);
        to.count.store(count, Relaxed);
        to.window.store(window, Relaxed);
        to.delay.store(delay, Relaxed);
        to.hit.store(0, Relaxed);
        assert!(
            plan.path.len() < to.path.len(),
            "the path {} is too long",
            plan.path
        );
        sim_page::put(&to.path, plan.path.as_bytes());
        to.state.store(fault::ARMED, SeqCst);
        FaultId(index)
    }

    pub fn hit(&self, id: FaultId) -> Option<u64> {
        Some(self.page.faults[id.0].hit.load(SeqCst)).filter(|number| *number != 0)
    }

    pub fn clear(&mut self) {
        for fault in &self.page.faults {
            fault.state.store(fault::OFF, SeqCst);
        }
    }

    pub fn count(&self) -> u64 {
        self.page.effects.load(SeqCst)
    }

    pub fn keep(&mut self, keep: bool) {
        self.log.keep = keep;
    }

    pub fn effects(&mut self) -> &[Effect] {
        self.log.drain(self.page);
        &self.log.effects
    }
}

impl Log {
    pub fn drain(&mut self, page: &Page) {
        let last = page.effects.load(SeqCst);
        assert!(
            last - self.seen <= RING as u64,
            "the target had {} effects without a pause",
            last - self.seen
        );
        while self.seen < last {
            self.seen += 1;
            let entry = &page.ring[self.seen as usize % RING];
            let mut path = [0; sim_page::PATH];
            let effect = Effect {
                n: self.seen,
                class: Class::from_u32(entry.class.load(Relaxed)).expect("a class"),
                path: String::from_utf8_lossy(sim_page::get(&entry.path, &mut path)).into_owned(),
                len: entry.len.load(Relaxed),
                pid: entry.pid.load(Relaxed),
                vtime: Duration::from_nanos(entry.mono.load(Relaxed) - crate::clock::START),
            };
            self.hash = mix(self.hash, &effect.vtime.as_nanos().to_le_bytes());
            self.hash = mix(self.hash, &[effect.class as u8]);
            self.hash = mix(self.hash, effect.path.as_bytes());
            if self.keep {
                self.effects.push(effect);
            }
        }
    }
}

pub fn mix(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
    })
}
