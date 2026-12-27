use sim_page::{Clock as Kind, Page};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

pub struct Clock<'a> {
    pub(crate) page: &'a Page,
}

impl Clock<'_> {
    pub fn now(&self) -> Duration {
        Duration::from_nanos(self.page.now(Kind::Mono) - START)
    }

    pub fn now_wall_ms(&self) -> u64 {
        self.page.now(Kind::Wall) / 1_000_000
    }

    pub fn suspend(&self, time: Duration) {
        let nanos = time.as_nanos() as u64;
        self.page.wall_offset.fetch_add(nanos as i64, SeqCst);
        self.page.boot_offset.fetch_add(nanos, SeqCst);
    }

    pub fn stamp(&self, path: &Path) -> std::io::Result<()> {
        let now = std::time::UNIX_EPOCH + Duration::from_nanos(self.page.now(Kind::Wall));
        std::fs::File::options()
            .append(true)
            .open(path)?
            .set_modified(now)
    }
}

pub(crate) const START: u64 = 1_000_000 * 1_000_000_000;
