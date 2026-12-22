use serde_json::json;
use tokio::io::{self, AsyncWriteExt};
use tokio::net::UnixStream;

pub async fn run() -> Result<(), String> {
    let key = std::env::var("TAILCAT_PEER_KEY")
        .ok()
        .filter(|key| !key.is_empty())
        .ok_or("TAILCAT_PEER_KEY is not set")?;
    let socket = rpc::socket_path().map_err(|err| err.to_string())?;
    let stream = UnixStream::connect(&socket)
        .await
        .map_err(|err| format!("no Daemon at {}: {err}", socket.display()))?;
    let (mut from_daemon, mut to_daemon) = stream.into_split();
    let first = format!("{}\n", json!({ "peer": key }));
    to_daemon
        .write_all(first.as_bytes())
        .await
        .map_err(|err| err.to_string())?;
    tokio::spawn(async move {
        let _ = io::copy(&mut io::stdin(), &mut to_daemon).await;
        let _ = to_daemon.shutdown().await;
    });
    let mut out = io::stdout();
    io::copy(&mut from_daemon, &mut out)
        .await
        .map_err(|err| err.to_string())?;
    out.flush().await.map_err(|err| err.to_string())
}
