//! The world's clock.

use sim_page::{Clock as Kind, Page};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

/// What every process of the world reads as the time.
pub struct Clock<'a> {
    pub(crate) page: &'a Page,
}

impl Clock<'_> {
    /// The monotonic time since the world began. It stands still while the machine sleeps.
    pub fn now(&self) -> Duration {
        Duration::from_nanos(self.page.now(Kind::Mono) - START)
    }

    pub fn now_wall_ms(&self) -> u64 {
        self.page.now(Kind::Wall) / 1_000_000
    }

    /// The machine sleeps: the wall clock moves on, the monotonic clock does not, and no timer on the latter moves.
    pub fn sleep(&self, time: Duration) {
        let nanos = time.as_nanos() as u64;
        self.page.wall_offset.fetch_add(nanos as i64, SeqCst);
        self.page.boot_offset.fetch_add(nanos, SeqCst);
    }

    /// Somebody, or a time server, sets the wall clock; negative is back.
    pub fn shift_wall_ms(&self, millis: i64) {
        self.page.wall_offset.fetch_add(millis * 1_000_000, SeqCst);
    }

    /// Gives a file that the world itself wrote the world's time instead of the real one.
    pub fn stamp(&self, path: &Path) -> std::io::Result<()> {
        let now = std::time::UNIX_EPOCH + Duration::from_nanos(self.page.now(Kind::Wall));
        std::fs::File::options()
            .append(true)
            .open(path)?
            .set_modified(now)
    }
}

/// What the monotonic clock reads when the world begins: programs may subtract from it.
pub(crate) const START: u64 = 1_000_000 * 1_000_000_000;
