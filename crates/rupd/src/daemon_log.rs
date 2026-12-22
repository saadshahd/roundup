use std::fs;
use std::io::{self, Write};
use std::path::Path;

use file_rotate::compression::Compression;
use file_rotate::suffix::AppendCount;
use file_rotate::{ContentLimit, FileRotate};

use log::{Level, Log, Metadata, Record};
use parking_lot::Mutex;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub const LOG_FILE: &str = "rupd";
pub const MAX_BYTES: u64 = 1_000_000;

struct Repeat {
    site: (Option<String>, Option<u32>, String),
    level: Level,
    target: String,
    skipped: u64,
}

pub struct DaemonLog {
    file: Mutex<FileRotate<AppendCount>>,
    last: Mutex<Option<Repeat>>,
}

pub fn open(dir: &Path) -> io::Result<DaemonLog> {
    fs::create_dir_all(dir)?;
    Ok(DaemonLog {
        file: Mutex::new(FileRotate::new(
            dir.join(format!("{LOG_FILE}.log")),
            AppendCount::new(1),
            ContentLimit::BytesSurpassed(MAX_BYTES as usize),
            Compression::None,
            None,
        )),
        last: Mutex::new(None),
    })
}

pub fn init(dir: &Path) -> io::Result<()> {
    log::set_boxed_logger(Box::new(open(dir)?)).map_err(io::Error::other)?;
    log::set_max_level(log::LevelFilter::Info);
    Ok(())
}

impl DaemonLog {
    fn write(&self, level: Level, target: &str, message: std::fmt::Arguments<'_>) {
        let at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        let _ = writeln!(self.file.lock(), "{at} {level} {target} {message}");
    }

    fn summarize(&self, repeat: &Repeat) {
        if repeat.skipped > 0 {
            self.write(
                repeat.level,
                &repeat.target,
                format_args!("the line above repeated {} more times", repeat.skipped),
            );
        }
    }
}

impl Log for DaemonLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let site = (
            record.file().map(str::to_owned),
            record.line(),
            record.args().to_string(),
        );
        let mut last = self.last.lock();
        if let Some(repeat) = last.as_mut()
            && repeat.site == site
        {
            repeat.skipped += 1;
            return;
        }
        if let Some(repeat) = last.take() {
            self.summarize(&repeat);
        }
        self.write(record.level(), record.target(), *record.args());
        *last = Some(Repeat {
            site,
            level: record.level(),
            target: record.target().to_owned(),
            skipped: 0,
        });
    }

    fn flush(&self) {
        if let Some(repeat) = self.last.lock().take() {
            self.summarize(&repeat);
        }
        let _ = self.file.lock().flush();
    }
}
