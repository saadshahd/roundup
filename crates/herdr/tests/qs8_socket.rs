#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::{Path, PathBuf};
use std::time::Duration;

use herdr::{Conn, Error, Ev};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::process::Command;

const T: Duration = Duration::from_secs(5);
const HELLO: &str = r#"{"jsonrpc":"2.0","id":0,"result":{"generation":1,"version":"0.1.21","framed":true,"methods":[]}}"#;
const OLD: &str = r#"{"jsonrpc":"2.0","id":0,"result":{"generation":1,"version":"0.1.20","framed":true,"methods":[]}}"#;

struct Place(tempfile::TempDir);

impl Place {
    fn new() -> Self {
        Self(tempfile::tempdir_in("/tmp").unwrap())
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn dead_socket(&self) -> PathBuf {
        drop(UnixListener::bind(self.at("s")).unwrap());
        self.at("s")
    }

    fn start(&self, then: &str, hello: &str) -> Command {
        let mut start = Command::new("sh");
        start.current_dir(self.0.path()).args([
            "-c",
            &format!("echo x >> starts; {then}; echo '{hello}'; exec cat > /dev/null"),
        ]);
        start
    }

    fn starts(&self) -> usize {
        std::fs::read_to_string(self.at("starts")).map_or(0, |starts| starts.lines().count())
    }

    async fn refused(&self, socket: &Path, then: &str, hello: &str) -> Error {
        let limit = Duration::from_millis(500);
        Conn::local(socket, self.start(then, hello), limit)
            .await
            .err()
            .unwrap()
    }
}

fn server(path: &Path, hello: impl Into<String>) -> tokio::task::JoinHandle<UnixStream> {
    let listener = UnixListener::bind(path).unwrap();
    let hello = hello.into();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        stream.read_line(&mut String::new()).await.unwrap();
        stream.write_all(hello.as_bytes()).await.unwrap();
        stream.into_inner()
    })
}

#[tokio::test]
async fn qs8_a_running_server_is_reached_with_no_process() {
    let place = Place::new();
    let served = server(&place.at("s"), format!("{HELLO}\n"));
    let conn = Conn::local(&place.at("s"), place.start("true", HELLO), T)
        .await
        .unwrap();
    assert_eq!((conn.hello.version.as_str(), place.starts()), ("0.1.21", 0));

    let mut served = served.await.unwrap();
    drop(conn);
    let left = tokio::time::timeout(T, served.read(&mut [0; 8])).await;
    assert_eq!(left.expect("the server sees the hang-up").unwrap(), 0);
}

#[tokio::test]
async fn qs8_a_dead_servers_socket_starts_it_once() {
    let place = Place::new();
    let socket = place.dead_socket();
    let _served = server(&place.at("new"), format!("{HELLO}\n"));
    Conn::local(&socket, place.start("mv new s", HELLO), T)
        .await
        .unwrap();
    assert_eq!(place.starts(), 1);

    let place = Place::new();
    let socket = place.dead_socket();
    let refused = place.refused(&socket, "true", HELLO).await;
    assert!(refused.to_string().contains(socket.to_str().unwrap()));
    assert_eq!((refused.code(), place.starts()), ("core_io", 1));
}

#[tokio::test]
async fn qs8_a_server_that_hangs_up_mid_line_starts_once_and_a_silent_one_never() {
    let place = Place::new();
    let (socket, half) = (place.at("s"), server(&place.at("s"), &HELLO[..40]));
    let refused = Conn::local(&socket, place.start("rm s", HELLO), T);
    let hangs_up = async { drop(half.await.unwrap()) };
    let (refused, ()) = tokio::join!(refused, hangs_up);
    assert_eq!(refused.err().unwrap().code(), "core_io");
    assert_eq!(place.starts(), 1);

    let place = Place::new();
    let _half = server(&place.at("s"), &HELLO[..40]);
    let refused = place.refused(&place.at("s"), "true", HELLO).await;
    assert_eq!((refused.code(), place.starts()), ("core_silent", 0));
}

#[tokio::test]
async fn qs8_a_socket_no_start_can_mend_fails_with_its_path() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new();
    let long = place.at(&"l".repeat(104));
    let refused = place.refused(&long, "true", HELLO).await;
    assert!(refused.to_string().contains(long.to_str().unwrap()));
    assert_eq!((refused.code(), place.starts()), ("core_io", 0));

    let closed = place.at("closed");
    std::fs::create_dir(&closed).unwrap();
    let _served = server(&closed.join("s"), format!("{HELLO}\n"));
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o0)).unwrap();
    let permitted = std::fs::read_dir(&closed).is_ok();
    let dialled = Conn::local(&closed.join("s"), place.start("true", HELLO), T).await;
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!((dialled.is_ok(), place.starts()), (permitted, 0));
}

#[tokio::test]
async fn qs8_a_core_too_old_is_named_with_and_without_a_socket() {
    let place = Place::new();
    let _served = server(&place.at("s"), format!("{OLD}\n"));
    let refused = place.refused(&place.at("s"), "true", OLD).await;
    assert!(matches!(refused, Error::TooOld(v) if v == "0.1.20"));
    assert_eq!(place.starts(), 0);

    let refused = place.refused(&place.at("none"), "true", OLD).await;
    assert!(matches!(refused, Error::TooOld(v) if v == "0.1.20"));
    assert_eq!(place.starts(), 1);
}

#[tokio::test]
async fn qs8_a_server_that_stops_closes_its_terminals_and_starts_nothing() {
    let place = Place::new();
    let served = server(&place.at("s"), format!("{HELLO}\n"));
    let conn = Conn::local(&place.at("s"), place.start("true", HELLO), T)
        .await
        .unwrap();
    let mut served = served.await.unwrap();
    let answers = async {
        let mut head = [0; 9];
        served.read_exact(&mut head).await.unwrap();
        let mut asked = vec![0; u32::from_le_bytes(head[5..].try_into().unwrap()) as usize];
        served.read_exact(&mut asked).await.unwrap();
        let reply = json!({"jsonrpc":"2.0","id":serde_json::from_slice::<serde_json::Value>(&asked).unwrap()["id"],"result":{"channel":7}}).to_string();
        head[5..].copy_from_slice(&u32::try_from(reply.len()).unwrap().to_le_bytes());
        served.write_all(&head).await.unwrap();
        served.write_all(reply.as_bytes()).await.unwrap();
        served.write_all(&[7, 0, 0, 0, 0, 200]).await.unwrap();
        drop(served);
    };
    let (attached, ()) = tokio::join!(conn.attach("t1", 80, 24, 0), answers);
    let mut attached = attached.unwrap();
    let ended = tokio::time::timeout(T, attached.next()).await.unwrap();
    assert!(matches!(ended, Some(Ev::Close(why)) if why["reason"] == "connection_lost"));
    let asked = conn.call("terminal.list", json!({})).await;
    assert!(matches!(asked, Err(Error::Closed)) && conn.is_closed());
    assert_eq!(place.starts(), 0);
}
