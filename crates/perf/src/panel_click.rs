//! EP17: the time from `panel.click` sent on the attested connection to `panel.changed` for the
//! Extension's next render, against the echo fixture on a `rupd` started as the App starts it.
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rpc::Client;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use crate::launch::finish;
use crate::measure::{ask, field, first_ping, ms};

const WITHIN: Duration = Duration::from_secs(10);
const ECHO: &str = "ep11_echo";
const DIR: &str = "echo";
/// `rupd-bound <secret>\n`, the line `--notify-bound` writes once the Daemon listens.
const BOUND_LINE: usize = 76;

pub const CLICKS: usize = 200;
pub const DISCARDED: usize = 10;

fn fixture() -> io::Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rupd/tests/extensions");
    for entry in std::fs::read_dir(&root)? {
        let folder = entry?.path();
        let Ok(manifest) = std::fs::read(folder.join("rup-extension.json")) else {
            continue;
        };
        let manifest: Value = serde_json::from_slice(&manifest).map_err(io::Error::other)?;
        if field(&manifest, "name") == ECHO {
            return Ok(folder);
        }
    }
    Err(io::Error::other(format!(
        "no `{ECHO}` fixture under {}",
        root.display()
    )))
}

async fn within<T>(what: &str, future: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    tokio::time::timeout(WITHIN, future)
        .await
        .map_err(|_| io::Error::other(format!("timed out: {what}")))?
}

/// The render `panel.read` holds for the Extension once it is not `after`.
async fn render_after(client: &Client, after: Option<&str>) -> io::Result<String> {
    within("the Extension's first panel", async {
        let mut tick = tokio::time::interval(Duration::from_millis(5));
        loop {
            tick.tick().await;
            let read = ask(client, "panel.read", json!({ "dir": DIR })).await?;
            if let Some(render) = field(&read, "render").as_str()
                && Some(render) != after
            {
                return Ok(render.to_owned());
            }
        }
    })
    .await
}

fn daemon_command(
    rupd: &Path,
    base: &Path,
) -> io::Result<(tokio::process::Command, crate::launch::Scratch)> {
    let (mut command, scratch) = crate::launch::daemon(rupd, &base.join("project"))?;
    let extension = scratch.home().join(".roundup/extensions").join(DIR);
    std::fs::create_dir_all(&extension)?;
    let fixture = fixture()?;
    for name in ["index.mjs", "rup-extension.json"] {
        std::fs::copy(fixture.join(name), extension.join(name))?;
    }
    command
        .args(["--attached", "--notify-bound"])
        .env("RUPD_SOCKET", base.join("rupd.sock"))
        .env("ROUNDUP_DATA_DIR", base.join("data"))
        .env("CLAUDE_CONFIG_DIR", base.join("config"));
    Ok((command, scratch))
}

/// Milliseconds of each click after the first `discarded`, over `clicks` clicks.
pub async fn click_latencies(rupd: &Path, clicks: usize, discarded: usize) -> io::Result<Vec<f64>> {
    let dir = tempfile::tempdir()?;
    let base = dir.path().canonicalize()?;
    let project = base.join("project");
    std::fs::create_dir_all(&project)?;
    let socket = base.join("rupd.sock");

    let (mut command, _home) = daemon_command(rupd, &base)?;
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| io::Error::other(format!("{}: {err}", rupd.display())))?;
    let mut stdout = child.stdout.take();
    let _stdin = child.stdin.take();

    let result = async {
        let mut line = [0u8; BOUND_LINE];
        within("the bound line", async {
            stdout
                .as_mut()
                .ok_or_else(|| io::Error::other("rupd has no stdout"))?
                .read_exact(&mut line)
                .await
                .map(drop)
        })
        .await?;
        let secret = std::str::from_utf8(&line)
            .ok()
            .and_then(|text| text.strip_prefix("rupd-bound "))
            .and_then(|rest| rest.strip_suffix('\n'))
            .ok_or_else(|| io::Error::other("rupd printed no bound line"))?
            .to_owned();
        first_ping(&socket, &mut child).await?;

        let mut app = Client::connect(&socket).await?;
        ask(&app, "app.attest", json!({ "secret": secret })).await?;

        within("the Extension's pending approval", async {
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            loop {
                tick.tick().await;
                let listed = ask(&app, "extension.capabilities", Value::Null).await?;
                if listed
                    .get(0)
                    .is_some_and(|row| field(row, "waiting") == &json!(["panel"]))
                {
                    return Ok(());
                }
            }
        })
        .await?;
        ask(
            &app,
            "extension.approve",
            json!({ "dir": DIR, "name": ECHO, "uses": ["panel"] }),
        )
        .await?;
        let mut render = render_after(&app, None).await?;

        ask(&app, "events.subscribe", json!({})).await?;
        let mut taken = Vec::with_capacity(clicks);
        for _ in 0..clicks {
            let started = Instant::now();
            ask(
                &app,
                "panel.click",
                json!({ "render": render, "element": "again", "inputs": { "name": "ada" } }),
            )
            .await?;
            let next = within("panel.changed", async {
                loop {
                    let event = app
                        .next_event()
                        .await
                        .ok_or_else(|| io::Error::other("the event stream ended"))?;
                    let event = serde_json::to_value(event).map_err(io::Error::other)?;
                    let data = field(&event, "data");
                    if field(&event, "name") == "panel.changed"
                        && field(data, "dir") == DIR
                        && let Some(next) = field(data, "render").as_str()
                        && next != render
                    {
                        return Ok(next.to_owned());
                    }
                }
            })
            .await?;
            taken.push(ms(started.elapsed()));
            render = next;
        }
        Ok(taken.split_off(discarded.min(taken.len())))
    }
    .await;
    finish(dir, &mut child, false, result).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn mc59d_the_panel_click_daemon_is_stopped_in_its_own_home() {
        let base = tempfile::tempdir().unwrap();
        let (command, scratch) = daemon_command(Path::new("rupd"), base.path()).unwrap();
        let set: std::collections::HashMap<_, _> = command.as_std().get_envs().collect();
        assert_eq!(set[OsStr::new("HOME")], Some(scratch.home().as_os_str()));
        assert!(
            scratch
                .home()
                .join(".roundup/extensions")
                .join(DIR)
                .join("index.mjs")
                .exists()
        );
    }
}
