use super::{child_run::Run, door_terminals::recorded_bytes};
use serde_json::{Value, json};

const FAKE_CODEX: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, tty
if sys.argv[1:2] == ['--version']:
    print('codex-cli 0.174.0'); sys.exit(0)
tty.setraw(0)
with open('codex-launches.jsonl', 'a') as out:
    out.write(str(os.getpid()) + '\n')
if not os.path.isfile('blank-screen'):
    sys.stdout.write('\033]7501;state=idle\007')
    sys.stdout.flush()
pending = b''
while True:
    data = os.read(0, 1)
    if not data: break
    print('BARRIER' if data == b'\x00' else 'BYTE:' + data.hex(), flush=True)
    if data == b'\r':
        sys.stdout.write('\033]7501;state=working\007')
        sys.stdout.flush()
        payload = {'hook_event_name': 'UserPromptSubmit', 'turn_id': 't1', 'prompt': pending.decode()}
        subprocess.run(['rup', 'signal', os.environ['ROUNDUP_AGENT_ID']], input=json.dumps(payload), text=True, stdout=subprocess.DEVNULL)
        sys.stdout.write('\033]7501;state=idle\007')
        sys.stdout.flush()
        pending = b''
    else:
        pending += data
"#;

async fn codex_mode(prompt: &str) -> Run {
    let mut run = Run::start_with(|dir| {
        use std::os::unix::fs::PermissionsExt;
        let fake = dir.join("codex");
        std::fs::write(&fake, FAKE_CODEX).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    })
    .await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    let node = run
        .user
        .request("agent.createMode", json!({"name":"team","prompt":prompt}))
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().to_owned();
    run
}

async fn restart_codex(run: &mut Run, request: &str) -> Result<Value, rpc::RpcError> {
    let node = run
        .user
        .request(
            "agent.restartMode",
            json!({"id":run.child,"request":request,"engine":"codex"}),
        )
        .await?;
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    Ok(node)
}

#[tokio::test]
async fn a10127_a_codex_mode_restart_completes_without_session_start() {
    let prompt = "  /compose codex\nKeep spacing  ";
    let mut run = codex_mode(prompt).await;
    let node = restart_codex(&mut run, "codex-restart").await.unwrap();
    assert!(node["attempt"].is_string(), "{node}");
    let expected = format!("\x1b[200~{prompt}\x1b[201~\r").into_bytes();
    assert_eq!(recorded_bytes(&run).await, expected);
    let launches = std::fs::read_to_string(run.dir.path().join("codex-launches.jsonl")).unwrap();
    assert_eq!(launches.lines().count(), 1);
    let retried = restart_codex(&mut run, "codex-restart").await.unwrap();
    assert_eq!(retried["attempt"], node["attempt"]);
    assert_eq!(recorded_bytes(&run).await, expected);
    run.finish().await;
}

#[tokio::test]
async fn a10127_a_codex_mode_that_never_shows_its_prompt_fails_and_retries() {
    let prompt = "  /compose codex\nKeep spacing  ";
    let mut run = codex_mode(prompt).await;
    let blank = run.dir.path().join("blank-screen");
    std::fs::write(&blank, "hold").unwrap();
    let error = restart_codex(&mut run, "codex-blank").await.unwrap_err();
    assert!(
        error
            .message
            .contains("Mode Agent did not start a session within 15s"),
        "{error}"
    );
    let terminals = run.user.request("terminal.list", ()).await.unwrap();
    assert!(
        terminals
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["running"] == false)
    );
    std::fs::remove_file(&blank).unwrap();
    restart_codex(&mut run, "codex-blank").await.unwrap();
    let expected = format!("\x1b[200~{prompt}\x1b[201~\r").into_bytes();
    assert_eq!(recorded_bytes(&run).await, expected);
    let launches = std::fs::read_to_string(run.dir.path().join("codex-launches.jsonl")).unwrap();
    assert_eq!(launches.lines().count(), 2);
    run.finish().await;
}
