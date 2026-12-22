use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Dev,
    #[default]
    Source,
}

pub(crate) const STABLE_IDENTIFIER: &str = "dev.roundup.app";
const DEV_IDENTIFIER: &str = "dev.roundup.app.dev";

const DEV_FORK: &str = "Dev";

pub(crate) const CHECKOUT_VARS: [&str; 4] = [
    "ROUNDUP_RUPD_BIN",
    "ROUNDUP_RUP_BIN",
    "ROUNDUP_SIDECAR_DIR",
    "ROUNDUP_DEV_PORT",
];

impl Channel {
    pub fn of(identifier: &str) -> Self {
        match identifier {
            STABLE_IDENTIFIER => Self::Stable,
            DEV_IDENTIFIER => Self::Dev,
            _ => Self::Source,
        }
    }

    pub fn installed(self) -> bool {
        self != Self::Source
    }

    pub fn identity(self) -> contracts::identity::ChannelIdentity {
        match self {
            Self::Stable => contracts::identity::STABLE,
            Self::Dev => contracts::identity::DEV,
            Self::Source => contracts::identity::SOURCE,
        }
    }

    pub fn dock_colour(self) -> Option<contracts::data::ForkColour> {
        (self != Self::Stable).then(|| self.identity().colour)
    }

    pub(crate) fn core_session(self) -> Option<&'static str> {
        (self == Self::Dev).then_some("roundup-dev")
    }
}

pub(crate) fn dev_fork(home: &Path) -> Result<PathBuf, String> {
    let forks = home.join("forks");
    let found = std::fs::read_dir(&forks).ok().and_then(|entries| {
        entries
            .flatten()
            .map(|entry| entry.path())
            .find(|folder| crate::fork_app::read(folder).is_some_and(|fork| fork.name == DEV_FORK))
    });
    found.ok_or_else(|| {
        format!(
            "Dev runs on the Fork named {DEV_FORK}, and {} holds none. In a Terminal of the \
             Stable App run `rup data fork {} --name {DEV_FORK} --colour violet`, then open Dev again.",
            forks.display(),
            forks.join("dev").display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(overlay: Option<&str>) -> serde_json::Value {
        let read = |name: &str| -> serde_json::Value {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
        };
        let mut config = read("tauri.conf.json");
        if let Some(overlay) = overlay {
            json_patch::merge(&mut config, &read(overlay));
        }
        config
    }

    #[test]
    fn ch7077a_each_config_is_its_own_channel_with_its_own_feed() {
        let builds = [
            (None, Channel::Source),
            (Some("tauri.stable.conf.json"), Channel::Stable),
            (Some("tauri.dev.conf.json"), Channel::Dev),
        ];
        let mut identities = std::collections::BTreeSet::new();
        let mut feeds = std::collections::BTreeSet::new();
        for (overlay, channel) in builds {
            let config = merged(overlay);
            let identifier = config["identifier"].as_str().unwrap();
            assert_eq!(Channel::of(identifier), channel, "{overlay:?}");
            let scheme = config["plugins"]["deep-link"]["desktop"]["schemes"].clone();
            assert!(identities.insert((identifier.to_owned(), scheme.to_string())));
            let updater = &config["plugins"]["updater"];
            if channel.installed() {
                assert!(
                    updater["pubkey"]
                        .as_str()
                        .is_some_and(|key| !key.is_empty())
                );
                let endpoints = updater["endpoints"].as_array().unwrap();
                assert_eq!(endpoints.len(), 1, "{overlay:?}");
                assert!(feeds.insert(endpoints[0].to_string()), "{overlay:?}");
            } else {
                assert!(updater.is_null(), "Source has no feed");
            }
        }
    }

    #[test]
    fn ai7152a_each_config_names_its_channel_and_dock_icon() {
        let builds = [
            (None, Channel::Source),
            (Some("tauri.stable.conf.json"), Channel::Stable),
            (Some("tauri.dev.conf.json"), Channel::Dev),
        ];
        for (overlay, channel) in builds {
            let config = merged(overlay);
            assert_eq!(config["productName"], channel.identity().app, "{overlay:?}");
        }
        let bundle = |overlay| {
            let mut config = merged(overlay);
            let base: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.bundle.conf.json"),
                )
                .unwrap(),
            )
            .unwrap();
            json_patch::merge(&mut config, &base);
            if let Some(overlay) = overlay {
                let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(overlay);
                let overlay = serde_json::from_str(&std::fs::read_to_string(path).unwrap());
                json_patch::merge(&mut config, &overlay.unwrap());
            }
            config["bundle"]["icon"][0].as_str().unwrap().to_owned()
        };
        assert_eq!(bundle(Some("tauri.stable.conf.json")), "icons/icon@2x.png");
        assert_eq!(bundle(Some("tauri.dev.conf.json")), "icons/dev@2x.png");
        assert_eq!(
            bundle(Some("tauri.source.conf.json")),
            "icons/source@2x.png"
        );
        assert_eq!(Channel::Stable.dock_colour(), None);
        assert_eq!(
            Channel::Dev.dock_colour(),
            Some(contracts::data::ForkColour::Violet)
        );
        assert_eq!(
            Channel::Source.dock_colour(),
            Some(contracts::data::ForkColour::Blue)
        );
    }

    fn fork(home: &Path, folder: &str, name: &str) {
        let dir = home.join("forks").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let record = serde_json::json!({
            "name": name, "colour": "violet", "source": "/live", "created_ms": 0, "projects": null
        });
        std::fs::write(dir.join("fork.json"), record.to_string()).unwrap();
    }

    #[test]
    fn ch7077c_dev_runs_on_the_fork_named_dev() {
        let home = tempfile::tempdir().unwrap();
        fork(home.path(), "login", "Login");
        fork(home.path(), "dev-2", "Dev");
        assert_eq!(
            dev_fork(home.path()).unwrap(),
            home.path().join("forks/dev-2")
        );
    }

    #[test]
    fn ch7077c_dev_without_the_fork_says_how_to_make_it() {
        let home = tempfile::tempdir().unwrap();
        fork(home.path(), "dev", "Login");
        let told = dev_fork(home.path()).unwrap_err();
        assert!(told.contains("rup data fork"), "{told}");
        assert!(told.contains(&home.path().join("forks/dev").display().to_string()));
    }
}
