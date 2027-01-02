#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::sync::atomic::{
    AtomicI64, AtomicU8, AtomicU32, AtomicU64,
    Ordering::{Relaxed, SeqCst},
};

pub mod raw;

pub const MAGIC: u64 = {
    let place = env!("CARGO_MANIFEST_DIR").as_bytes();
    let mut hash = (size_of::<Page>() as u64) << 16 | size_of::<journal::Head>() as u64;
    let mut at = 0;
    while at < place.len() {
        hash = (hash ^ place[at] as u64).wrapping_mul(0x100_0000_01b3);
        at += 1;
    }
    hash
};
pub const SLOTS: usize = 4096;
pub const RING: usize = 1 << 14;
pub const FAULTS: usize = 16;
pub const SLOW: usize = 8;
pub const PATH: usize = 208;
pub const NAME: usize = 32;

pub const WAKE: i32 = 62;

pub const ENV_PAGE: &str = "SIM_SHM";

pub mod slot {
    pub const FREE: u32 = 0;
    pub const WAITING: u32 = 1;
    pub const FIRED: u32 = 2;
    pub const PARKED: u32 = 3;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Clock {
    Mono = 0,
    Wall = 1,
    Boot = 2,
}

impl Clock {
    pub const fn from_u32(value: u32) -> Self {
        match value {
            1 => Self::Wall,
            2 => Self::Boot,
            _ => Self::Mono,
        }
    }
}

macro_rules! named {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $value:literal => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u32)]
        pub enum $name { $($variant = $value),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub const fn text(self) -> &'static str { match self { $(Self::$variant => $text),+ } }
            pub fn from_u32(value: u32) -> Option<Self> { Self::ALL.iter().copied().find(|item| *item as u32 == value) }
        }
    };
}

named! {
    Wait {
        Sleep = 0 => "sleep",
        Epoll = 1 => "epoll",
        Poll = 2 => "poll",
        Select = 3 => "select",
        Futex = 4 => "futex",
        Cond = 5 => "cond",
        Socket = 6 => "socket",
        Itimer = 7 => "itimer",
        Slow = 8 => "slow",
        Delay = 9 => "delay",
    }
}

named! {
    Class {
        Create = 0 => "create",
        Write = 1 => "write",
        Sync = 2 => "sync",
        Rename = 3 => "rename",
        Unlink = 4 => "unlink",
        Truncate = 5 => "truncate",
        Mkdir = 6 => "mkdir",
        Link = 7 => "link",
        Send = 8 => "send",
        Spawn = 9 => "spawn",
        Signal = 10 => "signal",
        Meta = 11 => "meta",
    }
}

impl Class {
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }
}

pub mod action {
    pub const KILL: u32 = 1;
    pub const POWER: u32 = 2;
    pub const ERRNO: u32 = 3;
    pub const DELAY: u32 = 4;
    pub const PARK: u32 = 5;
}

pub mod when {
    pub const BEFORE: u32 = 0;
    pub const DURING: u32 = 1;
    pub const AFTER: u32 = 2;
}

pub mod fault {
    pub const OFF: u32 = 0;
    pub const ARMED: u32 = 1;
    pub const ACTIVE: u32 = 2;
    pub const SPENT: u32 = 3;
}

#[repr(C, align(64))]
pub struct Slot {
    pub state: AtomicU32,
    pub clock: AtomicU32,
    pub pid: AtomicU32,
    pub tid: AtomicU32,
    pub deadline: AtomicU64,
    pub wait: AtomicU32,
    pub signal: AtomicU32,
    pub interval: AtomicU64,
    pub effect: AtomicU64,
}

#[repr(C, align(8))]
pub struct EffectRecord {
    pub n: AtomicU64,
    pub mono: AtomicU64,
    pub class: AtomicU32,
    pub pid: AtomicU32,
    pub tid: AtomicU32,
    pub len: AtomicU32,
    pub path: [AtomicU8; PATH],
}

#[repr(C, align(8))]
pub struct Fault {
    pub state: AtomicU32,
    pub action: AtomicU32,
    pub when: AtomicU32,
    pub classes: AtomicU32,
    pub at: AtomicU64,
    pub skip: AtomicU64,
    pub errno: AtomicU32,
    pub hits: AtomicU32,
    pub count: AtomicU64,
    pub window: AtomicU64,
    pub until: AtomicU64,
    pub delay: AtomicU64,
    pub hit: AtomicU64,
    pub path: [AtomicU8; 64],
}

#[repr(C, align(8))]
pub struct Slow {
    pub delay: AtomicU64,
    pub name: [AtomicU8; NAME],
}

#[repr(C)]
pub struct Page {
    pub magic: AtomicU64,
    pub mono: AtomicU64,
    pub wall_offset: AtomicI64,
    pub boot_offset: AtomicU64,
    pub began: AtomicU64,
    pub read_cost: AtomicU64,
    pub seed: AtomicU64,
    pub programs: AtomicU64,
    pub cpus: AtomicU32,
    pub shuffle: AtomicU32,
    pub shuffle_state: AtomicU64,
    pub power_lost: AtomicU32,
    pub journal: AtomicU32,
    pub socket_limits: AtomicU32,
    pub unmodelled: AtomicU32,
    pub unmodelled_text: [AtomicU8; 128],
    pub root: [AtomicU8; 128],
    pub target: [AtomicU8; NAME],
    pub effects: AtomicU64,
    pub graves: AtomicU64,
    pub pulse: AtomicU64,
    pub typed: AtomicU32,
    pub slow: [Slow; SLOW],
    pub faults: [Fault; FAULTS],
    pub armed: [AtomicU64; SLOTS / 64],
    pub slots: [Slot; SLOTS],
    pub ring: [EffectRecord; RING],
}

pub fn put(to: &[AtomicU8], text: &[u8]) {
    let end = text.len().min(to.len() - 1);
    for (cell, byte) in to.iter().zip(text[..end].iter().chain(std::iter::once(&0))) {
        cell.store(*byte, Relaxed);
    }
}

pub fn get<'a>(from: &[AtomicU8], buffer: &'a mut [u8]) -> &'a [u8] {
    let mut len = 0;
    for (cell, byte) in from.iter().zip(buffer.iter_mut()) {
        *byte = cell.load(Relaxed);
        if *byte == 0 {
            break;
        }
        len += 1;
    }
    &buffer[..len]
}

impl Page {
    pub unsafe fn map(path: &std::ffi::CStr) -> Result<&'static Self, &'static str> {
        unsafe {
            let flags = (libc::O_RDWR | libc::O_CLOEXEC) as usize;
            let fd = raw::call(
                libc::SYS_openat,
                [raw::CWD, path.as_ptr() as usize, flags, 0, 0, 0],
            );
            if fd < 0 {
                return Err("cannot open the page file");
            }
            let access = (libc::PROT_READ | libc::PROT_WRITE) as usize;
            let map = raw::call(
                libc::SYS_mmap,
                [
                    0,
                    size_of::<Self>(),
                    access,
                    libc::MAP_SHARED as usize,
                    fd as usize,
                    0,
                ],
            );
            raw::call(libc::SYS_close, [fd as usize, 0, 0, 0, 0, 0]);
            if map < 0 {
                return Err("cannot map the page file");
            }
            Ok(&*(map as *const Self))
        }
    }

    pub fn now(&self, clock: Clock) -> u64 {
        let mono = self.mono.load(SeqCst);
        self.from_mono(mono, clock)
    }

    pub fn read(&self, clock: Clock) -> u64 {
        let cost = self.read_cost.load(Relaxed);
        let mono = self.mono.fetch_add(cost, SeqCst) + cost;
        self.from_mono(mono, clock)
    }

    pub fn from_mono(&self, mono: u64, clock: Clock) -> u64 {
        match clock {
            Clock::Mono => mono,
            Clock::Wall => mono.saturating_add_signed(self.wall_offset.load(SeqCst)),
            Clock::Boot => mono + self.boot_offset.load(SeqCst),
        }
    }

    pub fn to_mono(&self, at: u64, clock: Clock) -> u64 {
        match clock {
            Clock::Mono => at,
            Clock::Wall => at.saturating_add_signed(-self.wall_offset.load(SeqCst)),
            Clock::Boot => at.saturating_sub(self.boot_offset.load(SeqCst)),
        }
    }

    pub fn free_slot(&self, index: usize) {
        self.armed[index / 64].fetch_and(!(1 << (index % 64)), SeqCst);
        self.slots[index].state.store(slot::FREE, SeqCst);
    }

    pub fn show_slot(&self, index: usize) {
        self.armed[index / 64].fetch_or(1 << (index % 64), SeqCst);
    }

    pub fn armed(&self) -> impl Iterator<Item = usize> + '_ {
        self.armed.iter().enumerate().flat_map(|(word, bits)| {
            let mut bits = bits.load(SeqCst);
            std::iter::from_fn(move || {
                (bits != 0).then(|| {
                    let bit = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    word * 64 + bit
                })
            })
        })
    }
}

pub mod journal {
    pub const WRITE: u32 = 1;
    pub const TRUNCATE: u32 = 2;
    pub const SYNC: u32 = 3;
    pub const SYNC_ALL: u32 = 4;
    pub const CREATE: u32 = 5;
    pub const RENAME: u32 = 6;
    pub const UNLINK: u32 = 7;
    pub const MKDIR: u32 = 8;
    pub const RMDIR: u32 = 9;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Head {
        pub kind: u32,
        pub from: u32,
        pub to: u32,
        pub spare: u32,
        pub time: u64,
        pub inode: u64,
        pub offset: u64,
        pub len: u64,
        pub size: u64,
        pub grave: u64,
        pub data: u64,
    }
}
