use std::path::PathBuf;
use std::sync::Arc;

use tokio::net::UnixListener;

pub struct Project {
    pub dir: tempfile::TempDir,
    pub socket: PathBuf,
}

pub fn start_daemon() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    Project { dir, socket }
}
