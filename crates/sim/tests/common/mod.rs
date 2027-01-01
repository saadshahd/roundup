use std::path::PathBuf;

pub fn built(name: &str) -> PathBuf {
    let own = std::env::current_exe().unwrap();
    let mut above = own.ancestors().map(|above| above.join(name));
    above
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("build {name} first"))
}
