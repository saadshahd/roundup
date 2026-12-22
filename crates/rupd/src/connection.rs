use super::*;

pub(crate) fn failure(id: &Value, err: &RpcError) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": err })
}

/// One line for the socket writer: a `Value`, or a frame already written as JSON text.
pub(crate) enum Frame {
    Value(Value),
    Json(String),
    /// TF8931a: a Terminal's bytes, the header and the chunk the Terminal already holds, written
    /// as they are.
    Output([u8; rpc::output_frame::HEAD], Arc<[u8]>),
    Shared(bytes::Bytes),
    /// EO1b: a reply whose sender hears when the socket took it. A caller that hung up never
    /// takes it, and the dropped sender says so.
    Answer(Value, tokio::sync::oneshot::Sender<()>),
}

impl From<Value> for Frame {
    fn from(value: Value) -> Self {
        Self::Value(value)
    }
}

impl Frame {
    /// The frame as the client reads it.
    pub(crate) fn into_value(self) -> serde_json::Result<Value> {
        match self {
            Self::Value(value) | Self::Answer(value, _) => Ok(value),
            Self::Json(text) => serde_json::from_str(&text),
            Self::Output(..) => Err(serde::de::Error::custom(
                "a binary output frame is not JSON",
            )),
            Self::Shared(line) => serde_json::from_slice(&line),
        }
    }

    pub(super) fn into_line(self) -> io::Result<bytes::Bytes> {
        let mut bytes = match self {
            Self::Shared(line) => return Ok(line),
            Self::Value(value) | Self::Answer(value, _) => {
                serde_json::to_vec(&value).map_err(io::Error::other)?
            }
            Self::Json(text) => text.into_bytes(),
            Self::Output(head, bytes) => [&head[..], &bytes].concat(),
        };
        bytes.push(b'\n');
        Ok(bytes.into())
    }
}

/// Start the Daemon's watchers once and accept connections until the listener fails. A watcher
/// that ends first fails the serve: a panicked watcher would otherwise vanish. An Extension host
/// starts after the socket is bound and never delays it (UA1).
pub async fn serve(
    listener: UnixListener,
    daemon: Arc<Daemon>,
    watchers: Watchers,
) -> io::Result<()> {
    let mut running = watchers.spawn(&daemon);
    let reading_dir = listener
        .local_addr()
        .ok()
        .and_then(|addr| {
            addr.as_pathname()?
                .parent()
                .map(std::path::Path::to_path_buf)
        })
        .unwrap_or_else(|| daemon.data_dir.clone());
    crate::hot::publish(&reading_dir, 0.0);
    tokio::spawn(crate::hot::watch(daemon.data_dir.clone(), reading_dir));
    daemon.extensions.start(&daemon);
    daemon.config.start(&daemon);
    if let Ok(addr) = listener.local_addr()
        && let Some(socket) = addr.as_pathname()
    {
        // MC26: the Machines' bridges relay into the socket this Daemon serves.
        daemon.start_bridges(socket);
        tokio::spawn(keep_bound(
            socket.to_path_buf(),
            Arc::clone(&daemon),
            SOCKET_CHECK,
        ));
    }
    tokio::select! {
        accepted = accept(listener, daemon) => accepted,
        Some(ended) = running.join_next() => Err(io::Error::other(match ended {
            Ok(()) => "a watcher ended while the Daemon served".to_owned(),
            Err(err) => format!("a watcher failed: {err}"),
        })),
    }
}

pub const SOCKET_CHECK: std::time::Duration = std::time::Duration::from_secs(5);

pub async fn keep_bound(path: std::path::PathBuf, daemon: Arc<Daemon>, every: std::time::Duration) {
    let mut tick = tokio::time::interval(every);
    loop {
        tick.tick().await;
        if path.exists() {
            continue;
        }
        match UnixListener::bind(&path) {
            Ok(listener) => {
                log::warn!(
                    "rupd: socket file {} was removed; bound again",
                    path.display()
                );
                tokio::spawn(accept(listener, Arc::clone(&daemon)));
            }
            Err(err) => log::warn!("rupd: cannot bind {} again: {err}", path.display()),
        }
    }
}

/// Accept connections on a further socket (A12a) until the listener fails; `serve` runs the
/// watchers.
pub async fn accept(listener: UnixListener, daemon: Arc<Daemon>) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let daemon = Arc::clone(&daemon);
        tokio::spawn(async move {
            if let Err(err) = handle(stream, daemon).await {
                log::warn!("rupd: connection failed: {err}");
            }
        });
    }
}

pub(crate) async fn handle(stream: UnixStream, daemon: Arc<Daemon>) -> io::Result<()> {
    daemon.me.get_or_init(|| Arc::downgrade(&daemon));
    let stream_pid = stream
        .peer_cred()
        .ok()
        .and_then(|cred| cred.pid())
        .and_then(|pid| u32::try_from(pid).ok());
    let stream = BufReader::new(stream);
    let (read, write) = tokio::io::split(stream);
    let (frames, outbox) = mpsc::unbounded_channel::<Frame>();
    let (port, selected_output) = output::Port::new();
    let (finished, finish) = tokio::sync::oneshot::channel();
    let writer = tokio::spawn(write_frames(write, outbox, selected_output, finish));
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor::user(),
        peer: stream_pid,
        peer_key: None,
        events: frames.clone(),
        output: Some(port),
    };
    let mut lines = BufReader::new(read).lines();
    let mut ordinary = tokio::task::JoinSet::new();
    let mut greeted = false;
    let read_result = loop {
        // SH15: a refused Guest call ends the connection.
        let cut = async {
            match crate::route::guest::cut_signal(&conn) {
                Some(cut) => cut.notified().await,
                None => std::future::pending().await,
            }
        };
        let line = tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => line,
                Ok(None) => break Ok(()),
                Err(err) => break Err(err),
            },
            () = cut => break Ok(()),
        };
        let request = serde_json::from_str::<Value>(&line).ok();
        // SH13: `rup share-pipe` opens with the peer's node key, once.
        if !greeted {
            greeted = true;
            if let Some(key) = request
                .as_ref()
                .filter(|line| line.get("method").is_none())
                .and_then(|line| line["peer"].as_str())
                .filter(|key| !key.is_empty())
            {
                conn.peer_key = Some(key.to_owned());
                continue;
            }
        }
        // The App's answer to a relayed action call (NA6): a reply line, not a request.
        if let Some(answer) = request.as_ref().filter(|line| {
            line.get("method").is_none()
                && (line.get("result").is_some() || line.get("error").is_some())
        }) {
            daemon.actions.answer(&frames, answer);
            continue;
        }
        let row = request
            .as_ref()
            .and_then(|request| request["method"].as_str())
            .and_then(crate::route::policy::policy);
        // Actor and subscription changes must commit before the next wire request is read.
        if row.is_some_and(|row| row.settles) {
            if let Some(reply) = daemon.dispatch(&mut conn, &line, None).await {
                let _ = frames.send(reply);
            }
            continue;
        }
        use crate::route::policy::Actor as Caller;
        let actor = match row.map(|row| row.actor).filter(|_| conn.guest.is_none()) {
            Some(Caller::TerminalWriter) => {
                let writer = daemon.terminal_writer(&conn);
                if writer.kind == ActorKind::Agent {
                    writer
                } else {
                    conn.actor.clone()
                }
            }
            Some(Caller::Caller) => daemon.action_actor(&conn),
            Some(Caller::Connection) | None => conn.actor.clone(),
        };
        let once =
            row.is_some_and(|row| row.once) && conn.guest.is_none() && conn.peer_key.is_none();
        let mut request_conn = conn.clone();
        let daemon = Arc::clone(&daemon);
        ordinary.spawn(async move {
            let reply = match request {
                Some(request) if once && request.get("id").is_some() => {
                    let replies = request_conn.events.clone();
                    let run = daemon.dispatch_parsed(
                        &mut request_conn,
                        request.clone(),
                        Some(actor.clone()),
                    );
                    daemon.unread.answer(&actor, &request, &replies, run).await;
                    None
                }
                Some(request) => {
                    daemon
                        .dispatch_parsed(&mut request_conn, request, Some(actor))
                        .await
                }
                None => daemon.dispatch(&mut request_conn, &line, Some(actor)).await,
            };
            if let Some(reply) = reply {
                let _ = request_conn.events.send(reply);
            }
            // H7200b: a handoff's caller ends only after its reply is queued.
            daemon.finish_handoff(&request_conn.actor.id).await;
        });
        while let Some(joined) = ordinary.try_join_next() {
            joined.map_err(io::Error::other)?;
        }
    };
    daemon.actions.closed(&frames);
    // Accepted calls survive a write-side half-close and can still send their replies.
    while let Some(joined) = ordinary.join_next().await {
        joined.map_err(io::Error::other)?;
    }
    drop(conn);
    drop(frames);
    let _ = finished.send(());
    writer.await.map_err(io::Error::other)??;
    read_result
}

pub(super) async fn write_frames(
    mut write: impl tokio::io::AsyncWrite + Unpin,
    mut outbox: mpsc::UnboundedReceiver<Frame>,
    mut selected_output: crate::output::Pending,
    mut finish: tokio::sync::oneshot::Receiver<()>,
) -> io::Result<()> {
    loop {
        let frame = tokio::select! {
            biased;
            _ = &mut finish, if !outbox.is_closed() => {
                outbox.close();
                continue;
            }
            frame = outbox.recv() => match frame {
                Some(frame) => frame,
                None => break,
            },
            // Behind replies, so a flood of selected output cannot starve them.
            Some(frame) = selected_output.recv() => frame,
        };
        write_frame(&mut write, frame).await?;
    }
    io::Result::Ok(())
}

pub(super) async fn write_frame(
    write: &mut (impl tokio::io::AsyncWrite + Unpin),
    frame: Frame,
) -> io::Result<()> {
    match frame {
        Frame::Output(head, bytes) => {
            write.write_all(&head).await?;
            write.write_all(&bytes).await
        }
        Frame::Answer(value, told) => {
            write.write_all(&Frame::Value(value).into_line()?).await?;
            let _ = told.send(());
            Ok(())
        }
        frame => write.write_all(&frame.into_line()?).await,
    }
}
