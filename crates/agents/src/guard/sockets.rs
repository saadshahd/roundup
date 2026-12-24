use super::idle::{Socket, State};

#[cfg(target_os = "linux")]
pub fn tcp() -> Option<Vec<Socket>> {
    use procfs::net::TcpState;
    use procfs::process::{FDTarget, all_processes};
    use std::collections::{HashMap, HashSet};

    let mut holders: HashMap<u64, HashSet<u32>> = HashMap::new();
    for process in all_processes().ok()?.flatten() {
        let Ok(files) = process.fd() else { continue };
        for file in files.flatten() {
            if let FDTarget::Socket(inode) = file.target {
                holders
                    .entry(inode)
                    .or_default()
                    .insert(process.pid().unsigned_abs());
            }
        }
    }
    let entries = procfs::net::tcp().ok()?;
    Some(
        entries
            .into_iter()
            .chain(procfs::net::tcp6().unwrap_or_default())
            .filter_map(|entry| {
                let state = match entry.state {
                    TcpState::Listen => State::Listen,
                    TcpState::Established => State::Established,
                    _ => return None,
                };
                Some(Socket {
                    pids: holders
                        .get(&entry.inode)
                        .into_iter()
                        .flatten()
                        .copied()
                        .collect(),
                    port: entry.local_address.port(),
                    state,
                })
            })
            .collect(),
    )
}

#[cfg(target_os = "linux")]
pub fn listening(pids: &[u32]) -> Vec<(u32, u16)> {
    use procfs::net::TcpState;
    use procfs::process::{FDTarget, Process};
    use std::collections::HashMap;

    let mut owners: HashMap<u64, Vec<u32>> = HashMap::new();
    for pid in pids {
        let Some(process) = i32::try_from(*pid).ok().and_then(|p| Process::new(p).ok()) else {
            continue;
        };
        let Ok(files) = process.fd() else { continue };
        for file in files.flatten() {
            if let FDTarget::Socket(inode) = file.target {
                owners.entry(inode).or_default().push(*pid);
            }
        }
    }
    if owners.is_empty() {
        return Vec::new();
    }
    let entries = procfs::net::tcp()
        .unwrap_or_default()
        .into_iter()
        .chain(procfs::net::tcp6().unwrap_or_default());
    entries
        .filter(|entry| entry.state == TcpState::Listen)
        .flat_map(|entry| {
            owners
                .get(&entry.inode)
                .into_iter()
                .flatten()
                .map(|pid| (*pid, entry.local_address.port()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn listening(pids: &[u32]) -> Vec<(u32, u16)> {
    tcp()
        .into_iter()
        .flatten()
        .filter(|socket| socket.state == State::Listen)
        .flat_map(|socket| {
            socket
                .pids
                .into_iter()
                .filter(|pid| pids.contains(pid))
                .map(|pid| (pid, socket.port))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn tcp() -> Option<Vec<Socket>> {
    use listeners::{Protocol, SocketState};
    Some(
        listeners::get_all()
            .ok()?
            .into_iter()
            .filter(|socket| socket.protocol == Protocol::TCP)
            .filter_map(|socket| {
                let state = match socket.state {
                    SocketState::Listen => State::Listen,
                    SocketState::Established => State::Established,
                    _ => return None,
                };
                Some(Socket {
                    pids: vec![socket.process.pid],
                    port: socket.socket.port(),
                    state,
                })
            })
            .collect(),
    )
}

#[allow(clippy::unwrap_used)]
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::os::fd::OwnedFd;
    use std::process::{Command, Stdio};

    #[test]
    fn amg13_a_port_names_every_process_that_holds_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let _client = TcpStream::connect(address).unwrap();
        let _served = listener.accept().unwrap();
        let shared = OwnedFd::from(listener.try_clone().unwrap());
        let mut child = Command::new("sleep")
            .arg("60")
            .stdin(Stdio::from(shared))
            .spawn()
            .unwrap();

        let sockets = tcp();
        child.kill().unwrap();
        child.wait().unwrap();

        let holding = |state: State| -> Vec<u32> {
            let mut pids: Vec<u32> = sockets
                .iter()
                .flatten()
                .filter(|socket| socket.port == address.port() && socket.state == state)
                .flat_map(|socket| socket.pids.clone())
                .collect();
            pids.sort_unstable();
            pids.dedup();
            pids
        };
        let me = std::process::id();
        let mut both = vec![me, child.id()];
        both.sort_unstable();
        assert_eq!(holding(State::Listen), both);
        assert_eq!(holding(State::Established), vec![me]);
    }
}
