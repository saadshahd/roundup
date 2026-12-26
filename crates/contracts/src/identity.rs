use std::path::{Path, PathBuf};

use crate::data::{ForkColour, ForkRecord};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelIdentity {
    pub channel: &'static str,
    pub app: &'static str,
    pub reserved: &'static [&'static str],
    pub colour: ForkColour,
}

pub const DEV_FORK: &str = "Dev";

pub const STABLE: ChannelIdentity = ChannelIdentity {
    channel: "Stable",
    app: "Roundup",
    reserved: &[],
    colour: ForkColour::Orange,
};
pub const DEV: ChannelIdentity = ChannelIdentity {
    channel: "Dev",
    app: "Roundup Dev",
    reserved: &[DEV_FORK],
    colour: ForkColour::Violet,
};
pub const SOURCE: ChannelIdentity = ChannelIdentity {
    channel: "Source",
    app: "Roundup Source",
    reserved: &["Source"],
    colour: ForkColour::Blue,
};
pub const CHANNELS: [ChannelIdentity; 3] = [STABLE, DEV, SOURCE];

pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub fn is_dev_fork_path(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| name == "dev")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenFork {
    pub path: PathBuf,
    pub name: String,
    pub colour: ForkColour,
    pub created_ms: u64,
}

pub fn forks_in(forks: &Path) -> Vec<TakenFork> {
    let mut found: Vec<TakenFork> = std::fs::read_dir(forks)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let text = std::fs::read_to_string(path.join("fork.json")).ok()?;
            let record: ForkRecord = serde_json::from_str(&text).ok()?;
            Some(TakenFork {
                path,
                name: record.name,
                colour: record.colour,
                created_ms: record.created_ms,
            })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn channel_named(name: &str, dev_first: bool) -> Option<&'static ChannelIdentity> {
    CHANNELS.iter().find(|channel| {
        std::iter::once(&channel.app)
            .chain(channel.reserved)
            .any(|held| same_name(held, name) && !(dev_first && *held == DEV_FORK))
    })
}

fn channel_coloured(colour: ForkColour, dev_first: bool) -> Option<&'static ChannelIdentity> {
    CHANNELS
        .iter()
        .find(|channel| channel.colour == colour && !(dev_first && *channel == &DEV))
}

pub fn refusal(
    forks: &[TakenFork],
    name: &str,
    colour: ForkColour,
    dev_first: bool,
) -> Option<String> {
    let mut said = Vec::new();
    if let Some(channel) = channel_named(name, dev_first) {
        said.push(format!("name {name:?} is held by {}", channel.channel));
    } else if let Some(fork) = forks.iter().find(|f| same_name(&f.name, name)) {
        said.push(format!(
            "name {name:?} is held by the Fork at {}",
            fork.path.display()
        ));
    }
    if let Some(channel) = channel_coloured(colour, dev_first) {
        said.push(format!(
            "colour {} is held by {}",
            colour_name(colour),
            channel.channel
        ));
    } else if let Some(fork) = forks.iter().find(|f| f.colour == colour) {
        said.push(format!(
            "colour {} is held by the Fork at {}",
            colour_name(colour),
            fork.path.display()
        ));
    }
    (!said.is_empty()).then(|| said.join("; "))
}

fn colour_name(colour: ForkColour) -> String {
    serde_json::to_value(colour)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fork(name: &str, colour: ForkColour) -> TakenFork {
        TakenFork {
            path: format!("/h/forks/{name}").into(),
            name: name.into(),
            colour,
            created_ms: 1,
        }
    }

    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_fork(dir: &Path, folder: &str, text: &str) {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join("fork.json"), text).unwrap();
    }

    #[test]
    fn ai7152a_the_channels_differ_in_name_and_colour() {
        for (i, a) in CHANNELS.iter().enumerate() {
            for b in &CHANNELS[i + 1..] {
                assert!(!same_name(a.app, b.app) && a.colour != b.colour);
            }
        }
    }

    #[test]
    fn ai7152b_one_comparison() {
        for held in ["main", "Main ", "MAIN", "\tmain"] {
            assert!(same_name(held, "main"));
        }
        for free in ["roundups", "Mainline"] {
            assert!(!same_name(free, "main") && !same_name(free, "roundup"));
        }
        let forks = [fork("main", ForkColour::Teal)];
        for reserved in [
            "ROUNDUP",
            " dev ",
            "source",
            "roundup dev",
            "Roundup Source",
        ] {
            assert!(refusal(&forks, reserved, ForkColour::Pink, false).is_some());
        }
        for free in ["roundups", "Mainline"] {
            assert!(refusal(&forks, free, ForkColour::Pink, false).is_none());
        }
        assert!(refusal(&forks, "\tmain\t", ForkColour::Pink, false).is_some());
    }

    #[test]
    fn ai7152b_an_unreadable_fork_json_holds_nothing() {
        let home = scratch("ai7152b-unreadable");
        write_fork(&home, "broken", "{ not json");
        write_fork(&home, "partial", r#"{"name":"main"}"#);
        std::fs::create_dir_all(home.join("empty")).unwrap();
        write_fork(
            &home,
            "good",
            r#"{"name":"fine","colour":"red","source":"s","created_ms":1}"#,
        );
        let held = forks_in(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].name, "fine");
        assert!(refusal(&held, "main", ForkColour::Teal, false).is_none());
    }

    #[test]
    fn ai7152c_refusal_names_the_holder() {
        let forks = [fork("main", ForkColour::Teal)];
        let both = refusal(&forks, "MAIN", ForkColour::Violet, false).unwrap();
        assert!(
            both.contains("name \"MAIN\" is held by the Fork at /h/forks/main"),
            "{both}"
        );
        assert!(both.contains("colour violet is held by Dev"), "{both}");
        let reserved = refusal(&forks, " roundup ", ForkColour::Orange, false).unwrap();
        assert_eq!(
            reserved,
            "name \" roundup \" is held by Stable; colour orange is held by Stable"
        );
        let fork_colour = refusal(&forks, "x", ForkColour::Teal, false).unwrap();
        assert_eq!(
            fork_colour,
            "colour teal is held by the Fork at /h/forks/main"
        );
        assert!(refusal(&forks, "Dev", ForkColour::Violet, true).is_none());
        assert!(refusal(&forks, "Roundup Dev", ForkColour::Pink, true).is_some());
    }
}
