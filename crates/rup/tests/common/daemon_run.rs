use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use tokio::io::AsyncWriteExt;

use super::common::Served;

pub const BOUND: Duration = Duration::from_secs(30);

pub struct Run {
    socket: PathBuf,
    agent: Option<String>,
    stdin: Option<Vec<u8>>,
}

pub fn on(socket: &Path) -> Run {
    Run {
        socket: socket.to_owned(),
        agent: Some("a1".into()),
        stdin: None,
    }
}

impl Run {
    pub fn acting_as(self, agent: Option<&str>) -> Self {
        Run {
            agent: agent.map(str::to_owned),
            ..self
        }
    }

    pub fn with_stdin(self, stdin: &[u8]) -> Self {
        Run {
            stdin: Some(stdin.to_vec()),
            ..self
        }
    }

    pub async fn rup(&self, args: &[&str]) -> Output {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
        command
            .args(args)
            .env("RUPD_SOCKET", &self.socket)
            .env_remove("ROUNDUP_AGENT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(agent) = &self.agent {
            command.env("ROUNDUP_AGENT", agent);
        }
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        if let Some(bytes) = &self.stdin {
            stdin.write_all(bytes).await.unwrap();
        }
        drop(stdin);
        tokio::time::timeout(BOUND, child.wait_with_output())
            .await
            .expect("rup ended")
            .unwrap()
    }
}

pub struct Project {
    _served: Served,
    pub socket: PathBuf,
}

pub async fn start_daemon() -> Project {
    let served = Served::start("#!/bin/sh\nexit 0\n", &[]).await;
    let socket = served.socket();
    Project {
        _served: served,
        socket,
    }
}
