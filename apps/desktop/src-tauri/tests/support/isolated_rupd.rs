#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[path = "../../../../../crates/rupd/tests/support/isolate.rs"]
mod isolate;

pub fn isolated_rupd(
    dir: &Path,
    rupd: &Path,
    home: &Path,
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
) -> PathBuf {
    let inherited: Vec<_> = inherited.into_iter().collect();
    let mut command = std::process::Command::new(rupd);
    isolate::isolate(
        &mut command,
        dir,
        home,
        inherited.iter().map(|(name, _)| name.clone()),
    );
    let mut script = String::from("#!/bin/sh\n");
    for (name, value) in command.get_envs() {
        let name = name.to_string_lossy();
        match value {
            Some(value) => script.push_str(&format!("export {name}={}\n", quoted(value))),
            None => {
                let was = inherited
                    .iter()
                    .find_map(|(other, was)| (*other.to_string_lossy() == *name).then_some(was))
                    .expect("isolate removes only inherited names");
                script.push_str(&format!(
                    "if [ \"${{{name}-}}\" = {} ]; then unset {name}; fi\n",
                    quoted(was)
                ));
            }
        }
    }
    script.push_str(&format!("exec {} \"$@\"\n", quoted(rupd.as_os_str())));
    std::fs::create_dir_all(home).unwrap();
    let path = dir.join("rupd-isolated");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn quoted(text: &OsStr) -> String {
    format!("'{}'", text.to_string_lossy().replace('\'', r"'\''"))
}
