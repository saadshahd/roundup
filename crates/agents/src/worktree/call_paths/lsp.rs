use std::io::BufReader;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use lsp_server::{Message, Notification, Request, RequestId, Response};
use serde_json::{Value, json};

#[derive(Debug)]
pub(super) enum Stop {
    Timeout,
    Cancelled,
    Cargo(String),
    Error(String),
}

pub(super) struct Client {
    child: Child,
    stdin: ChildStdin,
    inbox: Receiver<Message>,
    next: i32,
    deadline: Instant,
    cancel: Arc<AtomicBool>,
    pub(super) capabilities: Value,
    pub(super) cargo_failure: Option<String>,
}

impl Client {
    pub(super) fn start(
        program: &Path,
        args: &[&str],
        root: &Path,
        (env, options): (&[(String, String)], Value),
        deadline: Instant,
        cancel: Arc<AtomicBool>,
        await_quiescent: bool,
    ) -> Result<Self, Stop> {
        let mut child = rpc::busy::command(program)
            .args(args)
            .current_dir(root)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|err| Stop::Error(format!("{}: {err}", program.display())))?;
        let stdin = child.stdin.take().ok_or(Stop::Error("no stdin".into()))?;
        let stdout = child.stdout.take().ok_or(Stop::Error("no stdout".into()))?;
        let (send, inbox) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(message)) = Message::read(&mut reader) {
                if send.send(message).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            stdin,
            inbox,
            next: 0,
            deadline,
            cancel,
            capabilities: Value::Null,
            cargo_failure: None,
        };
        let uri = uri(root);
        let init = client.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": uri,
                "workspaceFolders": [{"uri": uri, "name": "root"}],
                "initializationOptions": options,
                "capabilities": {
                    "textDocument": {
                        "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                        "callHierarchy": {"dynamicRegistration": false},
                    },
                    "experimental": {"serverStatusNotification": true},
                },
            }),
        )?;
        client.capabilities = init.get("capabilities").cloned().unwrap_or(Value::Null);
        client.notify("initialized", json!({}))?;
        if await_quiescent {
            client.wait_quiescent()?;
        }
        Ok(client)
    }

    pub(super) fn notify(&mut self, method: &str, params: Value) -> Result<(), Stop> {
        Message::from(Notification::new(method.into(), params))
            .write(&mut self.stdin)
            .map_err(|err| Stop::Error(err.to_string()))
    }

    pub(super) fn request(&mut self, method: &str, params: Value) -> Result<Value, Stop> {
        self.next += 1;
        let id = RequestId::from(self.next);
        Message::from(Request::new(id.clone(), method.into(), params))
            .write(&mut self.stdin)
            .map_err(|err| Stop::Error(err.to_string()))?;
        let got = self.pump(
            |message| matches!(message, Message::Response(Response { id: got, .. }) if *got == id),
        )?;
        match got {
            Message::Response(Response {
                response_result, ..
            }) => response_result.map_err(|err| Stop::Error(err.message)),
            _ => unreachable!("pump returns only the message `take` accepted"),
        }
    }

    /// rust-analyzer answers call hierarchy as empty until it has loaded the workspace.
    fn wait_quiescent(&mut self) -> Result<(), Stop> {
        self.pump(|message| {
            matches!(message, Message::Notification(note)
                if note.method == "experimental/serverStatus"
                    && note.params.get("quiescent").and_then(Value::as_bool) == Some(true))
        })
        .map(drop)
    }

    fn pump(&mut self, take: impl Fn(&Message) -> bool) -> Result<Message, Stop> {
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Stop::Cancelled);
            }
            let left = self.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Stop::Timeout);
            }
            match self.inbox.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(message) if take(&message) => return Ok(message),
                Ok(Message::Request(ask)) => {
                    Message::from(Response::new_ok(ask.id, Value::Null))
                        .write(&mut self.stdin)
                        .map_err(|err| Stop::Error(err.to_string()))?;
                }
                Ok(Message::Notification(note))
                    if note.method == "window/showMessage"
                        || note.method == "window/logMessage" =>
                {
                    let text = note
                        .params
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if text.contains("offline") || text.contains("no matching package") {
                        self.cargo_failure.get_or_insert_with(|| text.to_owned());
                    }
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Stop::Error("the language server exited".into()));
                }
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // The child leads its own group, so a server's helpers die with it.
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(self.child.id() as i32),
            nix::sys::signal::Signal::SIGKILL,
        );
        let _ = self.child.wait();
    }
}

pub(super) fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

pub(super) fn path_of(uri: &str) -> Option<PathBuf> {
    uri.strip_prefix("file://").map(PathBuf::from)
}
