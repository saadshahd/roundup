use std::time::Duration;

use rpc::RpcError;
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

const POLL: Duration = Duration::from_millis(50);
const GRACE: Duration = Duration::from_secs(2);

pub(super) type Found = Vec<(u32, u64)>;

pub(super) async fn below(root: u32) -> Found {
    crate::lane::unlaned()
        .blocking(move || {
            let mut system = System::new();
            system.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing(),
            );
            let mut found: Found = Vec::new();
            let mut frontier = vec![root];
            while let Some(parent) = frontier.pop() {
                for (pid, process) in system.processes() {
                    let pid = pid.as_u32();
                    if process.parent().map(Pid::as_u32) == Some(parent)
                        && !found.iter().any(|(seen, _)| *seen == pid)
                    {
                        found.push((pid, process.start_time()));
                        frontier.push(pid);
                    }
                }
            }
            found
        })
        .await
}

async fn alive(found: &Found) -> Found {
    let found = found.clone();
    crate::lane::unlaned()
        .blocking(move || {
            let ids: Vec<Pid> = found.iter().map(|(pid, _)| Pid::from_u32(*pid)).collect();
            let mut system = System::new();
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&ids),
                true,
                ProcessRefreshKind::nothing(),
            );
            found
                .into_iter()
                .filter(|(pid, start)| {
                    system.process(Pid::from_u32(*pid)).is_some_and(|process| {
                        process.start_time() == *start && process.status() != ProcessStatus::Zombie
                    })
                })
                .collect()
        })
        .await
}

fn signal(found: &Found, signal: rustix::process::Signal) {
    for (pid, _) in found {
        if let Some(pid) = i32::try_from(*pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process(pid, signal);
        }
    }
}

async fn gone_within(found: &Found, within: Duration) -> Found {
    let deadline = tokio::time::Instant::now() + within;
    let mut ticks = tokio::time::interval(POLL);
    loop {
        let left = alive(found).await;
        if left.is_empty() || tokio::time::Instant::now() >= deadline {
            return left;
        }
        ticks.tick().await;
    }
}

pub(super) async fn end_all(found: Found) -> Result<(), RpcError> {
    let left = alive(&found).await;
    if left.is_empty() {
        return Ok(());
    }
    signal(&left, rustix::process::Signal::TERM);
    let left = gone_within(&left, GRACE).await;
    if left.is_empty() {
        return Ok(());
    }
    signal(&left, rustix::process::Signal::KILL);
    let left = gone_within(&left, GRACE).await;
    if left.is_empty() {
        Ok(())
    } else {
        Err(RpcError::internal(format!(
            "{} child programs are still running",
            left.len()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rsr1c_a_child_program_left_behind_is_ended() {
        let mut parent = std::process::Command::new("sh")
            .args(["-c", "sleep 30 & wait"])
            .spawn()
            .unwrap();
        let mut ticks = tokio::time::interval(POLL);
        let found = loop {
            let found = below(parent.id()).await;
            if !found.is_empty() {
                break found;
            }
            ticks.tick().await;
        };
        parent.kill().unwrap();
        parent.wait().unwrap();

        end_all(found.clone()).await.unwrap();

        assert!(alive(&found).await.is_empty());
    }
}
