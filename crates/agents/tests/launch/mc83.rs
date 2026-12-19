use super::mc78::{Core, PROJECT};
use super::*;
use agents::claude_code::inbox::Entry;
use agents::claude_code::{Folders, Request};
use agents::worktree::Machines;
use contracts::agent::Inbox;
use std::process::Output;
use std::sync::Mutex;

const SESSIONS: &str = "/home/m/.claude/sessions";

struct Machine {
    core: Arc<Core>,
    away: Mutex<bool>,
    delivered: Mutex<Vec<String>>,
}

impl Machines for Machine {
    fn exec(
        &self,
        machine: &str,
        cwd: &Path,
        argv: &[String],
        limit: std::time::Duration,
    ) -> Result<Output, String> {
        let script = argv.get(2).map_or("", String::as_str);
        let ok = |stdout: &str| {
            let mut out = self
                .core
                .exec(machine, cwd, &["true".into()], limit)
                .unwrap();
            out.stdout = stdout.as_bytes().to_vec();
            Ok(out)
        };
        if script == "ls -1 \"$1\"" {
            return ok("55.json\n55.abc.key\n");
        }
        if script.starts_with("socat") {
            if *self.away.lock().unwrap() {
                return Err("away".into());
            }
            let file = PathBuf::from(&argv[4]);
            let body = self.core.files.lock().unwrap().remove(&file).unwrap();
            self.delivered.lock().unwrap().push(body);
            return ok("");
        }
        self.core.exec(machine, cwd, argv, limit)
    }

    fn read_file(&self, machine: &str, path: &Path) -> std::io::Result<String> {
        self.core.read_file(machine, path)
    }

    fn write_file(&self, machine: &str, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.core.write_file(machine, path, bytes)
    }
}

fn started(s: &Setup) -> (Arc<Machine>, Launcher, String) {
    let machine = Arc::new(Machine {
        core: Core::on_m(&["/srv/m/proj/work"]),
        away: Mutex::new(false),
        delivered: Mutex::default(),
    });
    let launcher = s
        .launcher()
        .on_machine(Some("m"), Arc::clone(&machine), Some("m"));
    let argv = launcher
        .prepare_on(&Request {
            folders: Folders {
                project: Path::new(PROJECT),
                data: &s.dir,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd: Path::new("/srv/m/proj/work"),
            resume: None,
            role: Role::Agent,
            facts: &Default::default(),
        })
        .unwrap();
    let at = argv
        .iter()
        .position(|word| word == "--messaging-socket-path")
        .unwrap();
    (machine, launcher, argv[at + 1].clone())
}

fn listen(machine: &Machine, socket: &str) {
    let mut files = machine.core.files.lock().unwrap();
    files.insert(
        format!("{SESSIONS}/55.json").into(),
        json!({"pid": 1, "sessionId": "s", "peerProtocol": 1, "messagingSocketPath": socket})
            .to_string(),
    );
    files.insert(
        format!("{SESSIONS}/55.abc.key").into(),
        json!({"peerToken": "tok"}).to_string(),
    );
}

fn note(id: u32) -> Entry {
    Entry {
        id,
        kind: contracts::message::MessageKind::Note,
        from: "me".into(),
        text: "hello".into(),
        one_line: false,
    }
}

#[test]
fn mc83_a_remote_socket_path_is_on_its_machine() {
    let s = setup();
    let (_, _, socket) = started(&s);
    assert_eq!(socket, format!("{PROJECT}/.roundup/agents/run/7.sock"));
    assert!(!socket.starts_with(&s.root.path().to_string_lossy().into_owned()));
}

#[test]
fn mc83_a_note_reaches_a_remote_agents_socket() {
    let s = setup();
    let (machine, launcher, socket) = started(&s);
    assert_eq!(launcher.inbox_check("7"), Inbox::Missing);
    listen(&machine, &socket);
    assert_eq!(launcher.inbox_check("7"), Inbox::Ok);
    launcher.inbox_write("7", &[note(1)], false).unwrap();
    let delivered = machine.delivered.lock().unwrap().clone();
    let lines: Vec<Value> = delivered[0]
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["token"], "tok");
    assert_eq!(lines[1]["type"], "user");
}

#[test]
fn mc83_a_note_sent_away_is_delivered_once_on_return() {
    let s = setup();
    let (machine, launcher, socket) = started(&s);
    listen(&machine, &socket);
    *machine.away.lock().unwrap() = true;
    assert_eq!(
        launcher.inbox_write("7", &[note(1)], false),
        Err(Inbox::Missing)
    );
    assert!(machine.delivered.lock().unwrap().is_empty());
    *machine.away.lock().unwrap() = false;
    launcher.inbox_write("7", &[note(1)], false).unwrap();
    assert_eq!(machine.delivered.lock().unwrap().len(), 1);
}
