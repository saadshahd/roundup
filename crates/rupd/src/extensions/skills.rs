use std::path::PathBuf;
use std::sync::Arc;

use crate::Daemon;

pub(super) fn bind(daemon: &Arc<Daemon>) {
    let weak = Arc::downgrade(daemon);
    daemon.agents.bind_extension_skills(Arc::new(move || {
        weak.upgrade()
            .map_or_else(Vec::new, |daemon| on_skills(&daemon))
    }));
}

pub(super) fn on_skills(daemon: &Daemon) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    for (name, (folder, _)) in daemon.extensions.discover() {
        if !super::Host::is_on(daemon, &name) {
            continue;
        }
        let mut skills: Vec<_> = std::fs::read_dir(folder.join("skills"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .collect();
        skills.sort();
        found.extend(
            skills
                .into_iter()
                .map(|(skill, path)| (format!("{name}:{skill}"), path)),
        );
    }
    found
}
