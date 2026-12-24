#![allow(clippy::disallowed_methods)]
use super::host::CORE_TIMEOUT;
use super::*;

#[derive(Default)]
pub(super) struct Core {
    pub(super) bin: Option<std::path::PathBuf>,
    pub(super) session: String,
    #[cfg(feature = "test-support")]
    pub(super) scratch: std::sync::OnceLock<tempfile::TempDir>,
    #[cfg(feature = "test-support")]
    pub(super) away: AtomicBool,
    pub(super) conn: tokio::sync::Mutex<Option<Arc<herdr::Conn>>>,
}

impl Core {
    pub(super) async fn conn(&self) -> Result<Arc<herdr::Conn>, Error> {
        let mut slot = self.conn.lock().await;
        if let Some(conn) = slot.as_ref().filter(|conn| !conn.is_closed()) {
            return Ok(Arc::clone(conn));
        }
        #[cfg(feature = "test-support")]
        if self.away.load(Ordering::Relaxed) {
            return Err(Error::core(&herdr::Error::Closed));
        }
        let Some(core_bin) = &self.bin else {
            return Err(Error::internal(
                "test_core_missing: herdr-core-test is not beside the test binary",
            ));
        };
        #[cfg(feature = "test-support")]
        let (scratch, session) = {
            let home = match self.scratch.get() {
                Some(home) => home,
                None => {
                    let home = host::scratch_home().map_err(Error::internal)?;
                    self.scratch.get_or_init(|| home)
                }
            };
            (
                Some(home.path()),
                format!("{}-test-{}", self.session, std::process::id()),
            )
        };
        #[cfg(not(feature = "test-support"))]
        let (scratch, session) = (None, self.session.clone());
        let vars = host::core_vars(scratch);
        if which::which_in(
            core_bin,
            vars.get("PATH"),
            std::env::current_dir().unwrap_or_default(),
        )
        .is_err()
        {
            return Err(Error::core(&herdr::Error::Missing));
        }
        let argv = host::core_command(&core_bin.to_string_lossy(), &vars, &session);
        let mut command = rpc::busy::async_command("env");
        command.args(argv.iter().skip(1));
        let conn = herdr::Conn::spawn(command, CORE_TIMEOUT)
            .await
            .map(Arc::new)
            .map_err(|err| Error::core(&err))?;
        *slot = Some(Arc::clone(&conn));
        Ok(conn)
    }
}
