#![allow(dead_code)]
use super::rupd_harness;

use base64::{Engine, engine::general_purpose::STANDARD};
use rpc::{Client, RpcError};
use rupd::test_support::Call;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub const BOUND: Duration = Duration::from_secs(15);

pub struct Run {
    pub daemon: rupd_harness::Rupd,
    pub dir: tempfile::TempDir,
    pub data: tempfile::TempDir,
    pub user: Arc<Client>,
    pub child: String,
    pub door: Option<String>,
    pub terminal: Value,
    pub attempt: Value,
}

impl Run {
    pub async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    pub async fn start_with(prepare: impl FnOnce(&Path)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let fake = dir.path().join("claude");
        std::fs::write(&fake, r#"#!/usr/bin/env python3
import json, os, socket, subprocess, sys, threading, time, tty
if sys.argv[1:2] == ['--version']:
    print('2.1.300 (Claude Code)'); sys.exit(0)
if sys.argv[1:3] == ['plugin', 'list']:
    print('[]'); sys.exit(0)
if sys.argv[1:3] == ['plugin', 'test']:
    print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
tty.setraw(0)
print('\033]0;✳ Ready\007', flush=True)
settings = json.load(open(sys.argv[sys.argv.index('--settings') + 1]))
def hook(event, fields):
    fields['hook_event_name'] = event
    for group in settings['hooks'][event]:
        for item in group['hooks']:
            subprocess.run(item['command'], shell=True, input=json.dumps(fields), text=True, check=True, stdout=subprocess.DEVNULL)
# A4665: record actual launches and overlapping live programs, before any hook.
agent = settings['hooks']['Stop'][0]['hooks'][0]['command'].split()[-1].strip("'")
launches = 'launches-' + agent + '.jsonl'
live = []
if os.path.isfile(launches):
    for line in open(launches):
        pid = json.loads(line)['pid']
        try: os.kill(pid, 0); live.append(pid)
        except ProcessLookupError: pass
with open(launches, 'a') as out:
    out.write(json.dumps({'pid':os.getpid(), 'live':live, 'argv':sys.argv[1:]}) + '\n')
if '--resume' in sys.argv and os.path.isfile('turn-start-on-resume'):
    hook('UserPromptSubmit', {'prompt':'seen during the resume'})
if not os.path.isfile('missing-session-start'):
    if os.path.isfile('session-start-delay'): time.sleep(float(open('session-start-delay').read()))
    hook('SessionStart', {'session_id':'00000000-0000-4000-8000-000000000006','source':'resume' if '--resume' in sys.argv else 'startup'})
# B50: Claude Code listens on its messaging socket, lists its session with a token, records each
# message it takes up in its transcript and takes a turn on it.
def flag(name): return sys.argv[sys.argv.index(name) + 1]
agent = settings['hooks']['Stop'][0]['hooks'][0]['command'].split()[-1].strip("'")
sessions = os.path.join(os.environ.get('CLAUDE_CONFIG_DIR', os.getcwd() + '/config'), 'sessions')
transcript = os.path.join(os.getcwd(), 'transcript-' + agent + '.jsonl')
token = 'peer-token-' + str(os.getpid())
os.makedirs(sessions, exist_ok=True)
server = socket.socket(socket.AF_UNIX)
server.bind(flag('--messaging-socket-path'))
server.listen()
json.dump({'sessionId': '00000000-0000-4000-8000-000000000006', 'pid': os.getpid(), 'messagingSocketPath': flag('--messaging-socket-path'), 'peerProtocol': 1}, open(sessions + '/%d.json' % os.getpid(), 'w'))
json.dump({'peerToken': token}, open(sessions + '/%d.abc.key' % os.getpid(), 'w'))
seen = {}
def take(conn):
  try:
    lines = conn.makefile()
    if json.loads(lines.readline()).get('token') != token: return
    for line in lines:
        msg = json.loads(line)
        content = msg['message']['content']
        if time.monotonic() - seen.get(content, float('-inf')) < 30: continue
        seen[content] = time.monotonic()
        with open('received-' + agent + '.jsonl', 'a') as out: out.write(line)
        with open(transcript, 'a') as out: out.write(json.dumps({'type': 'user', 'origin': {'kind': 'peer', 'from': msg['from'], 'msg_id': msg['msg_id']}}) + '\n')
        hook('PostToolUse', {'transcript_path': transcript})
        hook('Stop', {'transcript_path': transcript})
  except BaseException: pass
def watch():
  try:
    while True:
        conn, _ = server.accept()
        threading.Thread(target=take, args=(conn,), daemon=True).start()
  except BaseException: pass
threading.Thread(target=watch, daemon=True).start()
hook('Stop', {})
print('READY', flush=True)
pending = b''
while True:
    data = os.read(0, 1)
    if not data: break
    if data == b'\x03':  # Claude Code's exit key
        if os.path.isfile('exit-delay'): time.sleep(float(open('exit-delay').read()))
        os._exit(0)
    if data == b'\x01':
        call = json.load(open('door-call.json'))
        conn = socket.socket(socket.AF_UNIX)
        conn.connect(os.environ['RUPD_SOCKET'])
        conn.sendall((json.dumps({'jsonrpc':'2.0','id':1, **call}) + '\n').encode())
        reply = json.loads(conn.makefile('r').readline())
        conn.close()
        with open('door-reply.tmp', 'w') as out: json.dump(reply, out)
        os.rename('door-reply.tmp', 'door-reply.json')
        continue
    if data == b'\x02':
        def call():
            with socket.socket(socket.AF_UNIX) as client:
                client.connect('rupd.sock')
                stream = client.makefile('rwb')
                request = json.load(open('peer-request'))
                if isinstance(request, list):
                    for frame in request: stream.write(json.dumps(frame).encode() + b'\n')
                    stream.flush()
                    replies = []
                    for frame in request:
                        reply = json.loads(stream.readline())
                        replies.append(reply)
                        if reply.get('id') == 111: open('peer-barrier', 'w').write('scheduled')
                    with open('peer-result', 'w') as result: json.dump(replies, result)
                else:
                    stream.write(json.dumps(request).encode() + b'\n')
                    stream.flush()
                    with open('peer-result', 'w') as result: result.write(stream.readline().decode())
        threading.Thread(target=call, daemon=True).start()
        continue
    print('BARRIER' if data == b'\x00' else 'BYTE:' + data.hex(), flush=True)
    if data != b'\x00': pending += data
    if data == b'\r' and (os.path.isfile('order-submit')):
        text = pending.decode().replace('\x1b[200~','').replace('\x1b[201~','').removeprefix('Follow this instruction: ').strip()
        # Claude Code submits nothing when Enter reaches an empty input line.
        if not text:
            pending = b''
            print('EMPTY-ENTER', flush=True)
            continue
        # A7498a: with `drop-first-enter`, the first Enter is dropped and the text stays held.
        if os.path.isfile('drop-first-enter'):
            os.remove('drop-first-enter')
            pending = pending[:-1]
            print('ENTER-DROPPED', flush=True)
            continue
        pending = b''
        deadline = time.monotonic() + 10
        while 'occupying steer' in text and os.path.isfile('background-gate'):
            if time.monotonic() >= deadline: raise RuntimeError('background Steer was not released')
            time.sleep(0.005)
        hook('UserPromptSubmit', {'prompt':text})
        hook('Stop', {})
        print('SUBMITTED', flush=True)
"#).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        prepare(dir.path());
        let daemon = launch(dir.path(), data.path());
        let user = Arc::new(Client::connect(&daemon.socket).await.unwrap());
        let mut run = Self {
            daemon,
            dir,
            data,
            user,
            child: String::new(),
            door: None,
            terminal: Value::Null,
            attempt: Value::Null,
        };
        run.spawn().await;
        run
    }

    pub async fn spawn(&mut self) {
        assert!(self.data.path().is_dir());
        let node = self
            .user
            .call(
                "agent.spawn",
                json!({"name":"child","cwd":self.dir.path(),"parent":self.door,"engine":"claude-code"}),
            )
            .await
            .unwrap();
        self.child = node["id"].as_str().unwrap().to_owned();
        self.terminal = node["terminal_id"].clone();
        self.attempt = node["attempt"].clone();
        tokio::time::timeout(BOUND, async {
            loop {
                if self.screen().await.contains("READY") {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    pub async fn screen(&self) -> String {
        self.user
            .call("terminal.read", json!({"id":self.terminal,"after":0}))
            .await
            .unwrap()["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub async fn clear(&self) {
        self.user.call("agent.signal", json!({"id":self.child,"attempt":self.attempt,"payload":{"hook_event_name":"PostToolUse"}})).await.unwrap();
    }

    pub async fn write(&self, identity: Value, bytes: &[u8]) -> Result<Value, RpcError> {
        self.user
            .call(
                "terminal.write",
                json!({"id":self.terminal,"data":STANDARD.encode(bytes),"identity":identity}),
            )
            .await
    }

    pub async fn resumed(&mut self) {
        let node = self
            .user
            .call("agent.resume", json!({"id":self.child}))
            .await
            .unwrap();
        self.terminal = node["terminal_id"].clone();
        self.attempt = node["attempt"].clone();
        tokio::time::timeout(BOUND, async {
            loop {
                if self.screen().await.contains("READY") {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    pub async fn paused(&self) {
        let arrival = self.dir.path().join("effect-gate.arrived");
        tokio::time::timeout(BOUND, async {
            loop {
                if arrival.is_file() {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    pub fn pause(&self) {
        let arrival = self.dir.path().join("effect-gate.arrived");
        if arrival.exists() {
            std::fs::remove_file(arrival).unwrap();
        }
        std::fs::write(self.dir.path().join("effect-gate"), "before").unwrap();
    }

    pub fn release(&self) {
        std::fs::remove_file(self.dir.path().join("effect-gate")).unwrap();
    }

    pub async fn recorded_input(&self) -> String {
        let before = self.screen().await.matches("BARRIER").count();
        let observer = Client::connect(&self.daemon.socket).await.unwrap();
        observer
            .call(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":"b6-observer"}}),
            )
            .await
            .unwrap();
        observer
            .call(
                "terminal.write",
                json!({"id":self.terminal,"data":STANDARD.encode(b"\0")}),
            )
            .await
            .unwrap();
        tokio::time::timeout(BOUND, async {
            loop {
                let recorded = self.screen().await;
                if recorded.matches("BARRIER").count() == before + 1 {
                    return recorded;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    }

    pub async fn finish(self) {
        self.user
            .call("agent.stop", json!({"id":self.child}))
            .await
            .unwrap();
    }
}

#[allow(clippy::disallowed_methods)]
pub fn launch(project: &Path, data: &Path) -> rupd_harness::Rupd {
    let rup = Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let settings = rupd::data::project_data(data, project).unwrap();
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("spare.json"), r#"{"count": 0}"#).unwrap();
    rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project,
        true,
        |command| {
            command
                .env("TOKIO_WORKER_THREADS", "16")
                .envs(
                    project
                        .join("core-tmp")
                        .is_dir()
                        .then(|| ("TMPDIR", project.join("core-tmp"))),
                )
                .env(
                    "PATH",
                    format!(
                        "{}:{}",
                        project.join("bin").display(),
                        std::env::var("PATH").unwrap_or_default()
                    ),
                )
                .env("RUPD_PROMPT_EFFECT_GATE", project.join("effect-gate"))
                .env("RUPD_MESSAGES_FAULT_FILE", project.join("messages-fault"))
                .env("RUPD_ORDER_EFFECT_GATE", project.join("order-effect-gate"))
                .env(
                    "RUPD_ORDER_PAUSE_MS",
                    std::fs::read_to_string(project.join("order-pause-ms"))
                        .unwrap_or_else(|_| "50".to_owned()),
                )
                .envs(
                    std::fs::read_to_string(project.join("note-repeat-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_NOTE_REPEAT_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("note-repeat-by-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_NOTE_REPEAT_BY_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("channel-deadline-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_CHANNEL_DEADLINE_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("first-prompt-bound-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_FIRST_PROMPT_BOUND_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("steer-bound-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_STEER_BOUND_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("interrupt-bound-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_INTERRUPT_BOUND_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("receipt-bound-ms"))
                        .ok()
                        .map(|ms| ("ROUNDUP_RECEIPT_BOUND_MS", ms)),
                )
                .envs(
                    std::fs::read_to_string(project.join("hot-cpu"))
                        .ok()
                        .map(|percent| ("RUPD_HOT_CPU", percent)),
                )
                .env("RUPD_TERMINAL_INPUT_GATE", project.join("input-gate"))
                .env("ROUNDUP_DATA_DIR", data)
                .env("ROUNDUP_CLAUDE_BIN", project.join("claude"))
                .env("ROUNDUP_CODEX_BIN", project.join("codex"))
                .env("ROUNDUP_AGY_BIN", project.join("agy"))
                .env("ROUNDUP_AGY_DIR", std::env::temp_dir())
                .env("ROUNDUP_OPENCODE_BIN", project.join("opencode"))
                .env("ROUNDUP_RUP_BIN", rup)
                .env("ROUNDUP_SIDECAR_DIR", project.join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", project.join("config"))
                .stderr(std::process::Stdio::null());
        },
    )
}
