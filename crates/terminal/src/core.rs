#![allow(clippy::disallowed_methods)]
use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::json;
use sha2::Digest;

use super::host::CORE_TIMEOUT;
use super::*;
use crate::reconcile::{Listing, Programs, Step};
use crate::spawn::reopen_once;

const UNUSED_AGE: Duration = Duration::from_secs(60);
pub(super) const END_WAIT: Duration = Duration::from_secs(2);
const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

type Slot = tokio::sync::Mutex<Option<Arc<herdr::Conn>>>;

#[derive(Default)]
pub(super) struct Core {
    pub(super) bin: Option<PathBuf>,
    pub(super) session: String,
    #[cfg(feature = "test-support")]
    pub(super) scratch: std::sync::OnceLock<tempfile::TempDir>,
    #[cfg(feature = "test-support")]
    pub(super) away: AtomicBool,
    pub(super) conn: Slot,
    own: Mutex<BTreeMap<String, Arc<Slot>>>,
    held: Mutex<BTreeMap<String, Value>>,
}

fn split(address: &str) -> (Option<&str>, &str) {
    match address.split_once('/') {
        Some((session, id)) => (Some(session), id),
        None => (None, address),
    }
}

pub(super) fn id_in_core<'a>(address: &'a str, machine: Option<&str>) -> &'a str {
    match machine {
        Some(_) => address,
        None => split(address).1,
    }
}

pub(super) fn in_own_session(address: &str) -> bool {
    split(address).0.is_some()
}

pub(super) fn joined(session: Option<&str>, id: &str) -> String {
    match session {
        Some(session) => format!("{session}/{id}"),
        None => id.to_owned(),
    }
}

fn has_labels(terminal: &Value, wanted: &Value) -> bool {
    wanted.as_object().is_none_or(|wanted| {
        wanted
            .iter()
            .all(|(key, value)| terminal.get(key) == Some(value))
    })
}

fn letters(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(3)
        .filter_map(|byte| LETTERS.get(usize::from(byte % 32)))
        .map(|letter| char::from(*letter))
        .collect()
}

fn tag(shared: &str) -> String {
    format!("r{}", letters(&sha2::Sha256::digest(shared)))
}

fn is_name(session: &str) -> bool {
    session.len() == 7 && session.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn is_open(conn: &Option<Arc<herdr::Conn>>) -> Option<Arc<herdr::Conn>> {
    conn.as_ref().filter(|conn| !conn.is_closed()).cloned()
}

impl Core {
    pub(super) fn new(bin: Option<PathBuf>, session: String) -> Self {
        Self {
            bin,
            session,
            ..Self::default()
        }
    }

    pub(super) async fn conn(&self) -> Result<Arc<herdr::Conn>, Error> {
        let mut slot = self.conn.lock().await;
        if let Some(conn) = is_open(&slot) {
            return Ok(conn);
        }
        let conn = self.connect(&self.shared_name()).await?;
        *slot = Some(Arc::clone(&conn));
        Ok(conn)
    }

    pub(super) async fn at(&self, address: &str) -> Result<Arc<herdr::Conn>, Error> {
        match split(address) {
            (Some(session), _) => self.own_conn(session).await,
            (None, _) => self.conn().await,
        }
    }

    async fn own_conn(&self, session: &str) -> Result<Arc<herdr::Conn>, Error> {
        let slot = self.slot(session)?;
        let mut held = slot.lock().await;
        if let Some(conn) = is_open(&held) {
            return Ok(conn);
        }
        if !self.has_state(session) {
            self.forget(session)?;
            return Err(Error::not_found(format!("session {session}")));
        }
        let conn = self.connect(session).await?;
        *held = Some(Arc::clone(&conn));
        Ok(conn)
    }

    pub(super) async fn start(
        &self,
        labels: Option<&Value>,
    ) -> Result<(Option<String>, Arc<herdr::Conn>), Error> {
        if self.home().is_some_and(|home| one_socket(&home)) {
            return Ok((None, self.conn().await?));
        }
        let session = self.new_name()?;
        let slot = self.slot(&session)?;
        let mut held = slot.lock().await;
        match self.connect(&session).await {
            Ok(conn) => {
                *held = Some(Arc::clone(&conn));
                self.remember(&session, labels.cloned().unwrap_or_else(|| json!({})));
                Ok((Some(session), conn))
            }
            Err(err) => {
                self.forget(&session)?;
                Err(err)
            }
        }
    }

    fn remember(&self, session: &str, labels: Value) {
        if let Ok(mut held) = self.held.lock() {
            held.insert(session.to_owned(), labels);
        }
    }

    pub(super) fn remember_program(&self, address: &str, labels: Value) {
        if let (Some(session), _) = split(address) {
            self.remember(session, labels);
        }
    }

    fn may_hold(&self, session: &str, labels: &Value) -> bool {
        self.held.lock().map_or(true, |held| {
            held.get(session)
                .is_none_or(|held| has_labels(held, labels))
        })
    }

    pub(super) async fn drop_conn(&self, address: &str) -> Result<(), Error> {
        match split(address) {
            (Some(session), _) => self.forget(session),
            (None, _) => {
                self.conn.lock().await.take();
                Ok(())
            }
        }
    }

    pub(super) async fn end(&self, session: &str) -> Result<(), Error> {
        self.end_unless(session, |_| false).await
    }

    pub(super) async fn end_finished(&self, session: &str) -> Result<(), Error> {
        self.end_unless(session, |state| state != "finished").await
    }

    async fn end_unless(&self, session: &str, keeps: fn(&str) -> bool) -> Result<(), Error> {
        reopen_once(|| self.end_once(session, keeps), || async {}).await
    }

    async fn end_once(&self, session: &str, keeps: fn(&str) -> bool) -> Result<(), Error> {
        let slot = self.slot(session)?;
        let mut held = slot.lock().await;
        let conn = match is_open(&held) {
            Some(conn) => conn,
            None if self.has_state(session) => self.connect(session).await?,
            None => return self.forget(session),
        };
        *held = Some(Arc::clone(&conn));
        let listed = conn.list(json!({})).await?.reply;
        let kept = terminals_of(&listed)
            .iter()
            .filter_map(|terminal| terminal.get("state")?.as_str())
            .any(keeps);
        if kept {
            return Ok(());
        }
        conn.call("server.stop", json!({}))
            .await
            .map_err(|err| Error::core(&err))?;
        let closed = async {
            while !conn.is_closed() {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        };
        tokio::time::timeout(END_WAIT, closed)
            .await
            .map_err(|_| Error::core(&herdr::Error::TimedOut))?;
        if let Some(state) = self.state(session)
            && let Err(err) = std::fs::remove_dir_all(state)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            return Err(Error::internal(err));
        }
        self.forget(session)
    }

    pub(super) async fn end_after_exit(&self, address: &str) {
        let (Some(session), _) = split(address) else {
            return;
        };
        match tokio::time::timeout(END_WAIT, self.end_finished(session)).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => log::warn!("session {session} did not end: {err}"),
            Err(_) => log::warn!("session {session} did not end in time"),
        }
    }

    pub(super) async fn clear_unused(&self) {
        let now = SystemTime::now();
        let unused = |session: &String| {
            self.state(session)
                .and_then(|state| state.metadata().ok()?.modified().ok())
                .and_then(|changed| now.duration_since(changed).ok())
                .is_some_and(|age| age >= UNUSED_AGE)
        };
        for session in self.own_sessions().into_iter().filter(unused) {
            if let Err(err) = self.end_finished(&session).await {
                log::warn!("unused session {session} did not end: {err}");
            }
        }
    }

    pub(super) fn clear_unused_later(self: &Arc<Self>) {
        let core = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(UNUSED_AGE).await;
            if let Some(core) = core.upgrade() {
                core.clear_unused().await;
            }
        });
    }

    pub(super) async fn is_connected(&self) -> bool {
        self.conn.lock().await.is_some() || self.own.lock().is_ok_and(|own| !own.is_empty())
    }

    pub(super) async fn may_hold_programs(&self) -> bool {
        self.shared_may_exist().await || !self.own_sessions().is_empty()
    }

    async fn shared_may_exist(&self) -> bool {
        self.conn.lock().await.is_some() || self.earlier_shared()
    }

    fn earlier_shared(&self) -> bool {
        let home = self.home();
        #[cfg(feature = "test-support")]
        if self.bin == host::default_core() && !home.as_deref().is_some_and(host::keeps_programs) {
            return false;
        }
        let tmpdir = std::env::var_os("TMPDIR").map(PathBuf::from);
        core_session_may_exist(
            self.bin.as_deref(),
            home.as_deref(),
            tmpdir.as_deref(),
            &self.session,
        )
    }

    pub(super) fn own_sessions(&self) -> Vec<String> {
        let tag = tag(&self.session);
        let kept = self
            .states()
            .and_then(|states| std::fs::read_dir(states).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_name(name) && name.starts_with(&tag));
        let open = self
            .own
            .lock()
            .map(|own| own.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        kept.chain(open)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    #[cfg(feature = "test-support")]
    async fn open_conns(&self) -> Vec<Arc<herdr::Conn>> {
        let own = self
            .own
            .lock()
            .map(|own| own.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        let mut open: Vec<_> = is_open(&*self.conn.lock().await).into_iter().collect();
        for slot in own {
            open.extend(is_open(&*slot.lock().await));
        }
        open
    }

    #[cfg(feature = "test-support")]
    pub(super) async fn restart(self: &Arc<Self>) -> Result<(), Error> {
        let Some(home) = self.home() else {
            return Ok(());
        };
        let lost = self.open_conns().await;
        let upgrade = home.join("herdr-core-upgrade");
        std::fs::write(&upgrade, "").map_err(Error::internal)?;
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        let gone = async {
            while upgrade.exists() || lost.iter().any(|conn| !conn.is_closed()) {
                tick.tick().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), gone)
            .await
            .map_err(|_| Error::internal("the test core did not restart"))
    }

    #[cfg(not(feature = "test-support"))]
    pub(super) async fn restart(self: &Arc<Self>) -> Result<(), Error> {
        let mut sessions = self.own_sessions();
        if sessions.is_empty() || self.shared_may_exist().await {
            sessions.push(self.session.clone());
        }
        let mut restarts = tokio::task::JoinSet::new();
        for session in sessions {
            let core = Arc::clone(self);
            restarts.spawn(async move { core.restart_session(session).await });
        }
        let done = restarts.join_all().await;
        done.into_iter().collect()
    }

    #[cfg(not(feature = "test-support"))]
    async fn restart_session(&self, session: String) -> Result<(), Error> {
        let Some(core_bin) = &self.bin else {
            return Err(Error::core(&herdr::Error::Missing));
        };
        let mut vars = self.vars()?;
        vars.insert("HC_SESSION".to_owned(), session);
        let mut command = rpc::busy::async_command("env");
        command
            .arg("-i")
            .args(vars.iter().map(|(name, value)| format!("{name}={value}")))
            .arg(core_bin)
            .args(["server", "restart"])
            .kill_on_drop(true);
        let done = tokio::time::timeout(CORE_TIMEOUT, command.output())
            .await
            .map_err(|_| Error::core(&herdr::Error::TimedOut))?
            .map_err(Error::internal)?;
        if done.status.success() {
            return Ok(());
        }
        Err(Error::internal(format!(
            "core_error: restart failed: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        )))
    }

    fn new_name(&self) -> Result<String, Error> {
        let tag = tag(&self.session);
        for _ in 0..64 {
            let mut random = [0u8; 3];
            getrandom::fill(&mut random).map_err(Error::internal)?;
            let name = format!("{tag}{}", letters(&random));
            let taken = self.own.locked("own sessions")?.contains_key(&name);
            if !taken && !self.has_state(&name) {
                return Ok(name);
            }
        }
        Err(Error::internal("no free session name"))
    }

    fn slot(&self, session: &str) -> Result<Arc<Slot>, Error> {
        if !is_name(session) {
            return Err(Error::not_found(format!("session {session:?}")));
        }
        let mut own = self.own.locked("own sessions")?;
        Ok(Arc::clone(own.entry(session.to_owned()).or_default()))
    }

    fn forget(&self, session: &str) -> Result<(), Error> {
        self.own.locked("own sessions")?.remove(session);
        if !self.has_state(session) {
            self.held.locked("held sessions")?.remove(session);
        }
        Ok(())
    }

    fn states(&self) -> Option<PathBuf> {
        Some(self.home()?.join(".local/state/herdr-core"))
    }

    fn state(&self, session: &str) -> Option<PathBuf> {
        Some(self.states()?.join(session))
    }

    fn has_state(&self, session: &str) -> bool {
        self.state(session).is_some_and(|state| state.is_dir())
    }

    #[cfg(feature = "test-support")]
    pub(super) fn home(&self) -> Option<PathBuf> {
        let scratch = || self.scratch.get().map(|home| home.path().to_path_buf());
        let beside = self.bin.as_deref().and_then(Path::parent);
        scratch()
            .into_iter()
            .chain(beside.map(Path::to_path_buf))
            .chain(std::env::var_os("TMPDIR").map(PathBuf::from))
            .find(|home| host::keeps_programs(home))
            .map(crate::core_tmpdir::short_home)
            .or_else(scratch)
    }

    #[cfg(not(feature = "test-support"))]
    pub(super) fn home(&self) -> Option<PathBuf> {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
    }

    #[cfg(feature = "test-support")]
    pub(super) fn scratch(&self) -> Result<&Path, Error> {
        if self.scratch.get().is_none() {
            let home = host::scratch_home().map_err(Error::internal)?;
            let _ = self.scratch.set(home);
        }
        self.scratch
            .get()
            .map(tempfile::TempDir::path)
            .ok_or_else(|| Error::internal("no test core scratch"))
    }

    #[cfg(feature = "test-support")]
    fn shared_name(&self) -> String {
        format!("{}-test-{}", self.session, std::process::id())
    }

    #[cfg(not(feature = "test-support"))]
    fn shared_name(&self) -> String {
        self.session.clone()
    }

    #[cfg(feature = "test-support")]
    fn vars(&self) -> Result<BTreeMap<String, String>, Error> {
        self.scratch()?;
        Ok(host::core_vars(self.home().as_deref()))
    }

    #[cfg(not(feature = "test-support"))]
    fn vars(&self) -> Result<BTreeMap<String, String>, Error> {
        Ok(host::core_vars(None))
    }

    async fn connect(&self, session: &str) -> Result<Arc<herdr::Conn>, Error> {
        #[cfg(feature = "test-support")]
        if self.away.load(Ordering::Relaxed) {
            return Err(Error::core(&herdr::Error::Closed));
        }
        let Some(core_bin) = &self.bin else {
            return Err(Error::internal(
                "test_core_missing: herdr-core-test is not beside the test binary",
            ));
        };
        let vars = self.vars()?;
        if which::which_in(
            core_bin,
            vars.get("PATH"),
            std::env::current_dir().unwrap_or_default(),
        )
        .is_err()
        {
            return Err(Error::core(&herdr::Error::Missing));
        }
        let argv = host::core_command(&core_bin.to_string_lossy(), &vars, session);
        let mut command = rpc::busy::async_command("env");
        command.args(argv.iter().skip(1));
        let answered = match self.socket(session) {
            Some(socket) => herdr::Conn::local(&socket, command, CORE_TIMEOUT).await,
            None => herdr::Conn::spawn(command, CORE_TIMEOUT).await,
        };
        answered.map(Arc::new).map_err(|err| Error::core(&err))
    }

    fn socket(&self, session: &str) -> Option<PathBuf> {
        if one_socket(&self.home()?) {
            return None;
        }
        Some(self.state(session)?.join(format!("{session}.sock")))
    }

    async fn list_own(&self, session: &str, labels: &Value) -> Result<Vec<Value>, Error> {
        let reply = self.own_conn(session).await?.list(json!({})).await?.reply;
        let terminals = terminals_of(&reply);
        if let [only] = terminals
            && let Some(held) = only.get("labels")
        {
            self.remember(session, held.clone());
        }
        Ok(terminals
            .iter()
            .filter(|terminal| has_labels(terminal.get("labels").unwrap_or(&Value::Null), labels))
            .filter_map(|terminal| {
                let mut terminal = terminal.clone();
                let address = terminal.get_mut("address")?;
                *address = Value::String(joined(Some(session), address.as_str()?));
                Some(terminal)
            })
            .collect())
    }
}

impl Programs for Arc<Core> {
    async fn list(&self, labels: Value) -> Result<Listing, Error> {
        let mut asked = tokio::task::JoinSet::new();
        let mut sessions = self.own_sessions();
        sessions.retain(|session| self.may_hold(session, &labels));
        for session in sessions {
            let (core, labels) = (Arc::clone(self), labels.clone());
            asked.spawn(async move {
                let listed = tokio::time::timeout(CORE_TIMEOUT, core.list_own(&session, &labels));
                let listed = listed
                    .await
                    .unwrap_or_else(|_| Err(Error::core(&herdr::Error::TimedOut)));
                (listed, session)
            });
        }
        let mut terminals = if self.shared_may_exist().await {
            terminals_of(&self.conn().await?.list(labels).await?.reply).to_vec()
        } else {
            Vec::new()
        };
        let (mut own, mut silent) = (BTreeMap::new(), None);
        while let Some(answered) = asked.join_next().await {
            match answered.map_err(Error::internal)? {
                (Ok(listed), session) => {
                    own.insert(session, listed);
                }
                (Err(err), _) if err.is_not_found() => {}
                (Err(err), session) => {
                    log::warn!("session {session} did not answer: {err}");
                    silent = Some(err);
                }
            }
        }
        terminals.extend(own.into_values().flatten());
        Ok(Listing {
            reply: json!({ "terminals": terminals }),
            silent,
        })
    }

    async fn step(&self, step: &Step) -> Result<(), Error> {
        let address = match step {
            Step::End(address) | Step::Remove(address) => address,
            Step::Attach(_) | Step::Start(_) => return Ok(()),
        };
        let (Some(session), id) = split(address) else {
            return self.conn().await?.step(step).await;
        };
        if matches!(step, Step::Remove(_)) {
            return self.end_finished(session).await;
        }
        if let Ok(conn) = self.own_conn(session).await {
            let _ = conn.call("terminal.kill", json!({"terminal": id})).await;
        }
        self.end(session).await
    }
}

fn terminals_of(reply: &Value) -> &[Value] {
    reply
        .get("terminals")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn one_socket(home: &Path) -> bool {
    let config = home.join(".config/herdr-core/config.toml");
    match std::fs::read_to_string(&config) {
        Ok(body) => body.lines().any(|line| {
            line.split('#')
                .next()
                .is_some_and(|set| set.contains("socket"))
        }),
        Err(_) => config.exists(),
    }
}

fn core_session_may_exist(
    core_bin: Option<&Path>,
    home: Option<&Path>,
    tmpdir: Option<&Path>,
    session: &str,
) -> bool {
    if core_bin != Some(Path::new("herdr-core")) {
        return true;
    }
    if tmpdir.is_some_and(|dir| dir.join("herdr-core-persist").exists()) {
        return true;
    }
    let Some(home) = home.filter(|dir| !dir.as_os_str().is_empty()) else {
        return true;
    };
    one_socket(home) || home.join(".local/state/herdr-core").join(session).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mc52_empty_core_session_skips_open_reconcile() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let tmp = dir.path().join("tmp");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        let default = Some(Path::new("herdr-core"));

        assert!(!core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        assert!(core_session_may_exist(
            Some(Path::new("/custom/core")),
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        assert!(core_session_may_exist(default, None, Some(&tmp), "roundup"));

        let config_dir = home.join(".config/herdr-core");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.toml"), "notes = false\n").unwrap();
        assert!(!core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));

        std::fs::write(config_dir.join("config.toml"), "socket = \"/tmp/x.sock\"\n").unwrap();
        assert!(core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        std::fs::remove_file(config_dir.join("config.toml")).unwrap();

        std::fs::write(tmp.join("herdr-core-persist"), "").unwrap();
        assert!(core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
        std::fs::remove_file(tmp.join("herdr-core-persist")).unwrap();

        std::fs::create_dir_all(home.join(".local/state/herdr-core/roundup")).unwrap();
        assert!(core_session_may_exist(
            default,
            Some(&home),
            Some(&tmp),
            "roundup"
        ));
    }
}
