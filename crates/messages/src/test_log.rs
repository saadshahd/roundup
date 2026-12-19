use std::cell::RefCell;

struct Recorder;

thread_local! {
    static LINES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

impl log::Log for Recorder {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        use std::io::Write;
        let line = format!("{} {}", record.level(), record.args());
        let _ = writeln!(std::io::stderr(), "{line}");
        LINES.with(|lines| lines.borrow_mut().push(line));
    }

    fn flush(&self) {}
}

pub(crate) fn log_to_stderr() {
    if log::set_logger(&Recorder).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

pub(crate) fn take() -> Vec<String> {
    LINES.with(|lines| std::mem::take(&mut *lines.borrow_mut()))
}
