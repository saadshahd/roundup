pub fn init() {
    let _ = fern::Dispatch::new()
        .format(|out, message, _| out.finish(format_args!("{message}")))
        .level(log::LevelFilter::Info)
        .chain(std::io::stderr())
        .apply();
}
