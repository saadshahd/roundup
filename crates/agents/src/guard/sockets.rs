use super::idle::{Socket, State};
use std::collections::{HashMap, HashSet};

#[cfg(target_os = "linux")]
pub fn listening(pids: &HashSet<u32>) -> Option<HashMap<u32, HashSet<u16>>> {
    use procfs::net::TcpState;
    use procfs::process::{FDTarget, Process};

    let mut bound: HashMap<u64, Vec<u32>> = HashMap::new();
    for pid in pids {
        let Ok(raw) = i32::try_from(*pid) else {
            continue;
        };
        let Ok(process) = Process::new(raw) else {
            continue;
        };
        let Ok(files) = process.fd() else { continue };
        for file in files.flatten() {
            if let FDTarget::Socket(inode) = file.target {
                bound.entry(inode).or_default().push(*pid);
            }
        }
    }
    let mut ports: HashMap<u32, HashSet<u16>> = HashMap::new();
    for entry in procfs::net::tcp()
        .ok()?
        .into_iter()
        .chain(procfs::net::tcp6().unwrap_or_default())
        .filter(|entry| entry.state == TcpState::Listen)
    {
        for pid in bound.get(&entry.inode).into_iter().flatten() {
            ports
                .entry(*pid)
                .or_default()
                .insert(entry.local_address.port());
        }
    }
    Some(ports)
}

#[cfg(not(target_os = "linux"))]
pub fn listening(pids: &HashSet<u32>) -> Option<HashMap<u32, HashSet<u16>>> {
    let mut ports: HashMap<u32, HashSet<u16>> = HashMap::new();
    for socket in tcp()?
        .into_iter()
        .filter(|socket| socket.state == State::Listen)
    {
        for pid in socket.pids.iter().filter(|pid| pids.contains(pid)) {
            ports.entry(*pid).or_default().insert(socket.port);
        }
    }
    Some(ports)
}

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

    #[test]
    fn lks2_a_listening_port_names_only_the_pids_asked_about() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let me = std::process::id();
        let found = listening(&HashSet::from([me])).unwrap();
        assert!(found[&me].contains(&port));
        let other = listening(&HashSet::from([u32::MAX - 1])).unwrap();
        assert!(other.is_empty());
    }

    #[test]
    fn lks6_a_stopped_listener_leaves_the_next_read() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let me = HashSet::from([std::process::id()]);
        assert!(listening(&me).unwrap()[&me.iter().next().copied().unwrap()].contains(&port));
        drop(listener);
        let after = listening(&me).unwrap();
        assert!(after.values().all(|ports| !ports.contains(&port)));
    }
}
