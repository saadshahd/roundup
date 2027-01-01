use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{Channel, Error};

const SOCKET_PATH_LIMIT: usize = 104;

pub const READY_BOUND: Duration = Duration::from_secs(10);

pub const CALL_BOUND: Duration = Duration::from_secs(30);

pub const PING_BOUND: Duration = Duration::from_secs(5);

pub const BINARY_BOUND: Duration = Duration::from_secs(2);

pub const BINARY_LATE_BOUND: Duration = Duration::from_secs(20);

pub const CLOSE_BOUND: Duration = Duration::from_secs(9);

pub const RECEIPT_CALL_BOUND: Duration = Duration::from_secs(160);

#[derive(Clone, Debug)]
pub struct Config {
    pub rupd_bin: PathBuf,
    pub claude_bin: Option<OsString>,
    pub opencode_bin: Option<OsString>,
    pub search_path: OsString,
    pub socket: PathBuf,
    pub ready_bound: Duration,
    pub call_bound: Duration,
    pub ping_bound: Duration,
    pub close_bound: Duration,
    pub binary_bound: Duration,
    pub binary_late_bound: Duration,
    pub receipt_call_bound: Duration,
    pub reopen_waits: [Duration; 3],
    pub reopen_steady: Duration,
    pub data_dir: Option<PathBuf>,
    pub dev_port: Option<u16>,
    pub channel: Channel,
    pub refusal: Option<String>,
    pub core_feed: Option<String>,
}

impl Config {
    pub fn locate(
        rupd_env: Option<OsString>,
        exe: &Path,
        socket_dir: &Path,
        pid: u32,
    ) -> Result<Self, Error> {
        let rupd_bin = rupd_env
            .map(PathBuf::from)
            .unwrap_or_else(|| exe.parent().unwrap_or_else(|| Path::new(".")).join("rupd"));
        let socket = socket_dir.join(format!("roundup-{pid}.sock"));
        check_limit(&socket)?;
        Ok(Self {
            rupd_bin,
            claude_bin: None,
            opencode_bin: None,
            search_path: OsString::new(),
            socket,
            ready_bound: READY_BOUND,
            call_bound: CALL_BOUND,
            ping_bound: PING_BOUND,
            close_bound: CLOSE_BOUND,
            binary_bound: BINARY_BOUND,
            binary_late_bound: BINARY_LATE_BOUND,
            receipt_call_bound: RECEIPT_CALL_BOUND,
            reopen_waits: crate::reopen::WAITS,
            reopen_steady: crate::reopen::STEADY,
            data_dir: None,
            dev_port: None,
            channel: Channel::Source,
            refusal: None,
            core_feed: None,
        })
    }

    pub(crate) fn reopen_wait(&self, failures: u8) -> Option<Duration> {
        let index = usize::from(failures).checked_sub(1)?;
        Some(
            self.reopen_waits
                .get(index)
                .copied()
                .unwrap_or(self.reopen_steady),
        )
    }

    pub(crate) fn socket_for_run(&self, run: u64) -> Result<PathBuf, Error> {
        if run == 0 {
            return Ok(self.socket.clone());
        }
        let Some(file_name) = self.socket.file_name() else {
            return Err(Error::SocketPathNoName(self.socket.clone()));
        };
        let path = self
            .socket
            .with_file_name(format!("{run}-{}", file_name.to_string_lossy()));
        check_limit(&path)?;
        Ok(path)
    }

    pub(crate) fn apply<R: tauri::Runtime>(
        &self,
        mut context: tauri::Context<R>,
    ) -> std::io::Result<tauri::Context<R>> {
        if let (Some(port), true) = (self.dev_port, cfg!(debug_assertions)) {
            context.config_mut().build.dev_url = Some(
                format!("http://localhost:{port}")
                    .parse()
                    .map_err(std::io::Error::other)?,
            );
        }
        if let Some(dir) = &self.data_dir {
            let dir = std::path::absolute(dir)?;
            let config = context.config_mut();
            if !self.channel.installed() {
                let mut identity = DefaultHasher::new();
                dir.hash(&mut identity);
                config.identifier =
                    format!("{}.profile-{:016x}", config.identifier, identity.finish());
            }
            config.app.app_directories_override =
                Some(tauri::utils::config::AppDirectoriesOverride::Root(dir));
        }
        Ok(context)
    }

    pub fn from_env(channel: Channel) -> Result<Self, Error> {
        let exe = std::env::current_exe().map_err(|err| Error::Executable(err.kind()))?;
        Self::read(
            channel,
            &exe,
            &std::env::temp_dir(),
            std::process::id(),
            |name| std::env::var_os(name),
        )
    }

    fn read(
        channel: Channel,
        exe: &Path,
        socket_dir: &Path,
        pid: u32,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, Error> {
        let checkout = |name: &str| {
            if channel.installed() { None } else { var(name) }
        };
        let mut config = Self::locate(checkout("ROUNDUP_RUPD_BIN"), exe, socket_dir, pid)?;
        config.channel = channel;
        config.claude_bin = var("ROUNDUP_CLAUDE_BIN");
        config.opencode_bin = var("ROUNDUP_OPENCODE_BIN");
        config.search_path = var("PATH").unwrap_or_default();
        config.core_feed = Some(crate::core_update::feed(
            var("HERDR_RELEASES_URL")
                .as_deref()
                .and_then(|url| url.to_str()),
        ));
        config.dev_port = checkout("ROUNDUP_DEV_PORT")
            .and_then(|port| port.to_str().and_then(|port| port.parse().ok()));
        match channel {
            Channel::Stable => {}
            Channel::Dev => match crate::fork::home(&var)
                .map(|home| crate::channel::dev_fork(&home))
            {
                Some(Ok(fork)) => config.data_dir = Some(fork),
                Some(Err(told)) => config.refusal = Some(told),
                None => {
                    config.refusal = Some("Dev needs HOME or ROUNDUP_HOME to find its Fork".into())
                }
            },
            Channel::Source => {
                config.data_dir = var("ROUNDUP_DATA_DIR").map(PathBuf::from);
                let stable =
                    dirs::data_dir().map(|dir| dir.join(crate::channel::STABLE_IDENTIFIER));
                if let (Some(dir), Some(stable)) = (&config.data_dir, stable)
                    && std::path::absolute(dir).ok() == std::path::absolute(&stable).ok()
                {
                    config.refusal = Some(format!(
                        "{} is the Stable App's data folder, which a build from a checkout never opens; unset ROUNDUP_DATA_DIR",
                        stable.display()
                    ));
                    config.data_dir = None;
                }
            }
        }
        Ok(config)
    }
}

fn check_limit(socket: &Path) -> Result<(), Error> {
    let bytes = socket.as_os_str().len();
    if bytes >= SOCKET_PATH_LIMIT {
        return Err(Error::SocketPathTooLong {
            bytes,
            limit: SOCKET_PATH_LIMIT,
        });
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn bare() -> Config {
        Config::locate(None, Path::new("/x/app"), Path::new("/tmp"), 1).unwrap()
    }

    #[test]
    fn a7498a_restart_mode_bound_covers_the_wait_and_both_receipt_windows() {
        let waits = Duration::from_secs(15)
            + agents::MODE_READY_BOUND
            + agents::STEER_BOUND
            + agents::RECEIPT_BOUND;
        assert!(RECEIPT_CALL_BOUND > waits);
        let config = bare();
        assert_eq!(config.receipt_call_bound, RECEIPT_CALL_BOUND);
        assert!(
            config.call_bound < waits,
            "CALL_BOUND alone cut the wait short"
        );
    }

    #[test]
    fn s13_the_launch_sets_dev_url_from_the_dev_port_and_keeps_the_config_without_it() {
        let mut config = bare();
        let kept = config
            .apply(crate::context::<tauri::test::MockRuntime>())
            .unwrap()
            .config()
            .build
            .dev_url
            .clone();
        assert_eq!(kept.unwrap().as_str(), "http://localhost:5173/");
        config.dev_port = Some(5180);
        let url = config
            .apply(crate::context::<tauri::test::MockRuntime>())
            .unwrap()
            .config()
            .build
            .dev_url
            .clone();
        assert_eq!(url.unwrap().as_str(), "http://localhost:5180/");
    }

    pub(crate) fn startup_config(dir: &Path, missing: bool) -> Config {
        let daemon = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("rupd");
        assert!(daemon.is_file(), "build rupd before this observer");
        let mut config = Config::locate(
            Some(daemon.into()),
            &dir.join("roundup"),
            dir,
            std::process::id(),
        )
        .unwrap();
        config.data_dir = Some(dir.join("data"));
        if missing {
            config.rupd_bin = dir.join("missing-executable");
        }
        config
    }

    #[test]
    fn r20_perf_data_override_keeps_saved_tabs_untouched() {
        const CHILD: &str = "R20_ISOLATED_CONFIG_TEST";
        if std::env::var_os(CHILD).is_none() {
            let fixture = tempfile::tempdir().unwrap();
            let seeded = fixture.path().join("saved");
            std::fs::create_dir(&seeded).unwrap();
            let saved = br#"{"open":["/original/project"],"names":{}}"#;
            std::fs::write(seeded.join("projects.json"), saved).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "config::tests::r20_perf_data_override_keeps_saved_tabs_untouched",
                ])
                .env(CHILD, &seeded)
                .env("ROUNDUP_DATA_DIR", fixture.path().join("isolated"))
                .status()
                .unwrap();
            assert!(status.success());
            assert_eq!(std::fs::read(seeded.join("projects.json")).unwrap(), saved);
            assert!(fixture.path().join("isolated/projects.json").is_file());
            return;
        }
        let config = Config::from_env(Channel::Source).unwrap();
        let store = crate::store::Store::new(config.data_dir);
        store.use_dir(PathBuf::from(std::env::var_os(CHILD).unwrap()));
        assert!(store.open_paths().unwrap().is_empty());
        store.set_open(vec!["/tmp/bench/project".into()]).unwrap();
    }

    #[test]
    fn r20_perf_profile_does_not_share_the_installed_apps_singleton() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::locate(None, Path::new("/unused/roundup"), dir.path(), 1).unwrap();
        let installed = config
            .apply(crate::context::<tauri::test::MockRuntime>())
            .unwrap();
        let mut identifiers =
            std::collections::BTreeSet::from([installed.config().identifier.clone()]);
        for name in ["run-one", "run-two"] {
            config.data_dir = Some(dir.path().join(name));
            let first = config
                .apply(crate::context::<tauri::test::MockRuntime>())
                .unwrap();
            let reopened = config
                .apply(crate::context::<tauri::test::MockRuntime>())
                .unwrap();
            assert_eq!(first.config().identifier, reopened.config().identifier);
            assert!(
                identifiers.insert(first.config().identifier.clone()),
                "isolated profile would forward its Project to another App and exit before setup"
            );
        }
    }

    fn from_checkout(channel: Channel, extra: &[(&str, &Path)]) -> Config {
        let vars: std::collections::BTreeMap<&str, OsString> = [
            ("ROUNDUP_RUPD_BIN", Path::new("/checkout/target/debug/rupd")),
            ("ROUNDUP_DEV_PORT", Path::new("5180")),
        ]
        .iter()
        .chain(extra)
        .map(|(name, value)| (*name, value.as_os_str().to_owned()))
        .collect();
        Config::read(
            channel,
            Path::new("/App.app/Contents/MacOS/roundup"),
            Path::new("/tmp"),
            1,
            |name| vars.get(name).cloned(),
        )
        .unwrap()
    }

    #[test]
    fn ch7077b_an_installed_build_ignores_the_checkouts_variables() {
        for channel in [Channel::Stable, Channel::Dev] {
            let config = from_checkout(channel, &[]);
            assert_eq!(config.rupd_bin, Path::new("/App.app/Contents/MacOS/rupd"));
            assert_eq!(config.dev_port, None);
        }
        let source = from_checkout(Channel::Source, &[]);
        assert_eq!(source.rupd_bin, Path::new("/checkout/target/debug/rupd"));
        assert_eq!(source.dev_port, Some(5180));
    }

    #[test]
    fn ch7077a_a_checkout_never_opens_the_stable_data_folder() {
        let stable = dirs::data_dir()
            .unwrap()
            .join(crate::channel::STABLE_IDENTIFIER);
        let config = from_checkout(Channel::Source, &[("ROUNDUP_DATA_DIR", &stable)]);
        assert_eq!(config.data_dir, None);
        assert!(config.refusal.unwrap().contains("Stable"));
        let other = from_checkout(
            Channel::Source,
            &[("ROUNDUP_DATA_DIR", Path::new("/tmp/fork"))],
        );
        assert_eq!(other.data_dir.as_deref(), Some(Path::new("/tmp/fork")));
        assert_eq!(other.refusal, None);
    }

    #[test]
    fn ch7077c_dev_opens_the_fork_and_keeps_its_identifier() {
        let home = tempfile::tempdir().unwrap();
        let fork = home.path().join("forks/dev");
        std::fs::create_dir_all(&fork).unwrap();
        std::fs::write(
            fork.join("fork.json"),
            r#"{"name":"Dev","colour":"violet","source":"/live","created_ms":0,"projects":null}"#,
        )
        .unwrap();
        let config = from_checkout(Channel::Dev, &[("ROUNDUP_HOME", home.path())]);
        assert_eq!(config.data_dir.as_deref(), Some(fork.as_path()));
        let context = config
            .apply(crate::context::<tauri::test::MockRuntime>())
            .unwrap();
        assert!(!context.config().identifier.contains(".profile-"));
        let missing = tempfile::tempdir().unwrap();
        let refused = from_checkout(Channel::Dev, &[("ROUNDUP_HOME", missing.path())]);
        assert!(refused.refusal.is_some() && refused.data_dir.is_none());
    }

    fn dir_of(socket_len: usize) -> PathBuf {
        let socket_name_len = "/roundup-1.sock".len();
        PathBuf::from(format!("/{}", "d".repeat(socket_len - socket_name_len - 1)))
    }

    #[test]
    fn s5_a_reopen_whose_prefixed_path_would_break_the_limit_is_refused_up_front() {
        let config = Config::locate(None, Path::new("/a/roundup"), &dir_of(102), 1).unwrap();
        assert_eq!(config.socket.as_os_str().len(), 102);

        let reopened = config.socket_for_run(1);

        let err = reopened.expect_err("a 104-byte reopen path must be refused, not bind-failed");
        assert!(err.to_string().contains("104"));
    }

    #[test]
    fn s5_a_reopen_whose_prefixed_path_stays_under_the_limit_is_accepted() {
        let config = Config::locate(None, Path::new("/a/roundup"), &dir_of(101), 1).unwrap();

        let reopened = config.socket_for_run(1).unwrap();

        assert_eq!(reopened.as_os_str().len(), 103);
    }
}
