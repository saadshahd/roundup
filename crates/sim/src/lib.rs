//! Runs real programs in a pretend world: a clock that moves only when every process is blocked, and faults at any
//! chosen effect.
//!
//! ```no_run
//! use sim::{Config, Event, World, isolate};
//! use std::time::Duration;
//!
//! isolate::enter(); // From here on this process is alone in its own namespaces, on one CPU.
//! let mut world = World::new(&Config::default());
//! let process = world.spawn("sleep", &["3600"], &[]).unwrap();
//! assert!(matches!(world.run_until(None), Event::Exit { pid, .. } if pid == process.pid));
//! assert!(world.clock().now() >= Duration::from_hours(1));
//! ```
//!
//! The order of threads is the kernel's `SCHED_FIFO` order on one CPU: a thread runs until it blocks, and the world,
//! at a lower priority, runs only when no other thread can.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

pub mod clock;
pub mod faults;
pub mod isolate;
mod power;
pub mod proc;
mod quiet;
mod resident;
mod world;

pub use clock::Clock;
pub use faults::{Action, Effect, FaultId, Faults, Plan};
pub use proc::Process;
pub use quiet::Waker;
pub use sim_page::{Class, Wait, when};
pub use world::{Config, Event, World};
