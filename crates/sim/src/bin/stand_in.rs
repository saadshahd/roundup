//! The real process behind each pretend program of the world: `herdr-core` or an agent, by the name it is started as.
//!
//! It holds no logic. `herdr-core connect` hands its two pipes to the world and stays until the world lets go of it.
//! An agent tells the world how it was started, then starts, listens and ends as the world says, so that hooks, MCP
//! servers and sockets belong to a process where roundup looks for them.

use nix::cmsg_space;
use nix::sys::socket::{
    AddressFamily, ControlMessage, ControlMessageOwned, MsgFlags, SockFlag, SockType, UnixAddr,
    connect, recvmsg, sendmsg, socket,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Error, IoSlice, IoSliceMut};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio, exit};

const PACKET: usize = 256 * 1024;

fn fail(what: &str, error: impl std::fmt::Display) -> ! {
    eprintln!("sim-stand-in: {what}: {error}");
    exit(97)
}

fn world_place() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|error| fail("HOME", error));
    std::path::Path::new(&home).join("../..")
}

struct World(OwnedFd);

impl World {
    fn join() -> Self {
        let path = world_place().join("world.sock");
        let socket = socket(
            AddressFamily::Unix,
            SockType::SeqPacket,
            SockFlag::SOCK_CLOEXEC,
            None,
        )
        .unwrap_or_else(|error| fail("socket", error));
        let address = UnixAddr::new(&path).unwrap_or_else(|error| fail("address", error));
        connect(socket.as_raw_fd(), &address).unwrap_or_else(|error| fail("connect", error));
        Self(socket)
    }

    fn tell(&self, message: &Value, fds: &[RawFd]) {
        let text = message.to_string();
        let rights = [ControlMessage::ScmRights(fds)];
        let rights = if fds.is_empty() { &[][..] } else { &rights[..] };
        if sendmsg::<()>(
            self.0.as_raw_fd(),
            &[IoSlice::new(text.as_bytes())],
            rights,
            MsgFlags::MSG_NOSIGNAL,
            None,
        )
        .is_err()
        {
            exit(0);
        }
    }

    /// The next order of the world; ends the program when the world has let go of it.
    fn hear(&self) -> (Value, Vec<OwnedFd>) {
        let mut buffer = vec![0; PACKET];
        let mut space = cmsg_space!([RawFd; 4]);
        let mut parts = [IoSliceMut::new(&mut buffer)];
        let message = recvmsg::<()>(
            self.0.as_raw_fd(),
            &mut parts,
            Some(&mut space),
            MsgFlags::MSG_CMSG_CLOEXEC,
        )
        .unwrap_or_else(|error| fail("recvmsg", error));
        let mut fds = Vec::new();
        for control in message.cmsgs() {
            if let ControlMessageOwned::ScmRights(received) = control {
                fds.extend(
                    received
                        .into_iter()
                        .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) }),
                );
            }
        }
        let length = message.bytes;
        if length == 0 {
            exit(0);
        }
        (
            serde_json::from_slice(&buffer[..length]).unwrap_or_else(|error| fail("order", error)),
            fds,
        )
    }
}

fn text(value: &Value, key: &str) -> String {
    value[key]
        .as_str()
        .unwrap_or_else(|| fail("order without", key))
        .to_owned()
}

fn core(args: &[String]) -> ! {
    match args.first().map(String::as_str) {
        Some("connect") => {
            let world = World::join();
            world.tell(&json!({"role": "core", "args": args}), &[0, 1]);
            unsafe {
                libc::close(0);
                libc::close(1);
            }
            world.hear();
            exit(0)
        }
        Some("--version") => {
            println!("herdr-core 0.1.21");
            exit(0)
        }
        _ => fail("herdr-core does not know", args.join(" ")),
    }
}

/// A descriptor that is readable once the child has ended.
fn watch(child: &Child) -> OwnedFd {
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, child.id(), 0) };
    if fd < 0 {
        fail("pidfd_open", Error::last_os_error());
    }
    unsafe { OwnedFd::from_raw_fd(fd as RawFd) }
}

/// Tells of each child that ends, until the world has an order.
fn bury(world: &World, children: &mut Vec<(Value, OwnedFd, Child)>) {
    loop {
        let fds = std::iter::once(world.0.as_raw_fd())
            .chain(children.iter().map(|(_, ended, _)| ended.as_raw_fd()));
        let mut polled: Vec<_> = fds
            .map(|fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        if unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, -1) } < 0 {
            fail("poll", Error::last_os_error());
        }
        for index in (0..children.len())
            .rev()
            .filter(|index| polled[index + 1].revents != 0)
        {
            let (id, _, mut child) = children.remove(index);
            let code = child.wait().ok().and_then(|status| status.code());
            world.tell(&json!({"ev": "exited", "id": id, "code": code}), &[]);
        }
        if polled[0].revents != 0 {
            return;
        }
    }
}

/// What a program says to a question that roundup asks it before it starts an agent.
fn answer(program: &str, words: &[&str]) -> Option<&'static str> {
    Some(match (program, words) {
        ("claude", ["--version"]) => "2.1.358 (Claude Code)",
        ("claude", ["auth", "status", ..]) => r#"{"loggedIn": true}"#,
        ("claude", ["plugin", "list", ..]) => "[]",
        ("claude", ["plugin", "test", ..]) => "Q11 runtime hook closure: 1 pass",
        ("codex", ["--version"]) => "codex-cli 0.150.0",
        ("codex", ["login", "status"]) => "Logged in using ChatGPT",
        ("opencode", ["--version"]) => "2.5.1",
        ("opencode", ["models", ..]) => "opencode/pretend",
        ("agy", ["--version"]) => "1.6.1",
        ("agy", ["login", "--status"]) => "Signed in",
        ("agy", ["models"]) => "gemini-pretend\tPretend",
        ("agy", ["usage", ..]) => r#"{"command": {"data": {"groups": []}}}"#,
        _ => return None,
    })
}

/// The part of `codex app-server` that tells how much of the plan is used.
fn app_server() -> ! {
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let call: Value = serde_json::from_str(&line).unwrap_or_else(|error| fail("call", error));
        let result = match call["method"].as_str() {
            Some("initialize") => json!({"userAgent": "codex"}),
            Some("account/rateLimits/read") => json!({"rateLimits": {}}),
            _ => continue,
        };
        println!("{}", json!({"id": call["id"], "result": result}));
    }
    exit(0)
}

fn agent(program: &str, args: &[String]) -> ! {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if (program, &words[..]) == ("codex", &["app-server"][..]) {
        app_server();
    }
    let answer = answer(program, &words);
    if let Some(answer) = answer {
        println!("{answer}");
        exit(0);
    }
    if program == "claude" && words.contains(&"-p") {
        println!(r#"{{"type":"result","subtype":"success","is_error":false,"result":""}}"#);
        exit(0);
    }
    let world = World::join();
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let cwd = std::env::current_dir().unwrap_or_else(|error| fail("cwd", error));
    world.tell(
        &json!({"role": program, "pid": std::process::id(), "args": args, "env": env, "cwd": cwd}),
        &[],
    );
    let mut listeners = Vec::new();
    let mut children = Vec::new();
    loop {
        bury(&world, &mut children);
        let (order, mut fds) = world.hear();
        match text(&order, "op").as_str() {
            "spawn" => {
                let argv: Vec<String> = order["argv"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                let mut fds = fds.drain(..);
                let mut stream = || {
                    Stdio::from(
                        fds.next()
                            .unwrap_or_else(|| fail("spawn", "a descriptor is missing")),
                    )
                };
                let mut command = Command::new(&argv[0]);
                command
                    .args(&argv[1..])
                    .stdin(stream())
                    .stdout(stream())
                    .stderr(stream());
                for (name, value) in order["env"].as_object().into_iter().flatten() {
                    command.env(name, value.as_str().unwrap_or_default());
                }
                let id = order["id"].clone();
                let child = command.spawn();
                drop(command);
                match child {
                    Ok(child) => {
                        world.tell(&json!({"ev": "started", "id": id, "pid": child.id()}), &[]);
                        children.push((id, watch(&child), child));
                    }
                    Err(error) => world.tell(
                        &json!({"ev": "exited", "id": id, "code": 127, "error": error.to_string()}),
                        &[],
                    ),
                }
            }
            "listen" => {
                let path = text(&order, "path");
                match UnixListener::bind(&path) {
                    Ok(listener) => {
                        world.tell(&json!({"ev": "listening"}), &[listener.as_raw_fd()]);
                        listeners.push(listener);
                    }
                    Err(error) => {
                        world.tell(&json!({"ev": "deaf", "error": error.to_string()}), &[])
                    }
                }
            }
            "exit" => exit(order["code"].as_i64().unwrap_or(0) as i32),
            other => fail("unknown order", other),
        }
    }
}

/// roundup starts herdr-core with a few variables only, so without the shim; the world refuses a program without it.
fn take_shim() {
    if std::env::var_os("LD_PRELOAD").is_some() {
        return;
    }
    let world = world_place();
    let mut args = std::env::args();
    let error = Command::new("/proc/self/exe")
        .arg0(args.next().unwrap_or_default())
        .args(args)
        .env(sim_page::ENV_PAGE, world.join("page"))
        .env("LD_PRELOAD", world.join("shim.so"))
        .exec();
    fail("the shim", error)
}

fn main() {
    take_shim();
    let mut args = std::env::args();
    let name = args.next().unwrap_or_default();
    let args: Vec<String> = args.collect();
    match std::path::Path::new(&name)
        .file_name()
        .and_then(|name| name.to_str())
    {
        Some("herdr-core") => core(&args),
        Some(program @ ("claude" | "codex" | "opencode" | "agy")) => agent(program, &args),
        _ => fail("started as", Error::other(name)),
    }
}
