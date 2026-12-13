#![allow(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use contracts::ci::{CiExtension, CiPayload, CiTodo};
use contracts::extension::Capability;
use serde_json::json;

const BOUND: Duration = Duration::from_secs(40);

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

fn mac_payload(name: &str) -> CiPayload {
    CiPayload {
        run_key: "k1".into(),
        hold: "h1".into(),
        todo: CiTodo {
            id: 77,
            title: "Mend the sprocket".into(),
            body: "body".into(),
            change: 5,
            comments: Vec::new(),
        },
        pads: Vec::new(),
        step: "build".into(),
        branch: "hum/todo-77".into(),
        extension: CiExtension {
            dir: String::new(),
            name: name.into(),
            grants: vec![
                Capability::Service,
                Capability::TodosOwn,
                Capability::Ci,
                Capability::Github,
            ],
        },
        settings: json!({}),
        retries: 0,
        answer: None,
        resume_of: None,
        base: None,
    }
}

const STAND_IN: &str = r#"import { writeFileSync } from "node:fs";
export function register(on) {
  on("action", { name: "ci.step", label: "Step" }, async ($, { args }) => {
    writeFileSync(new URL("stepped", import.meta.url), args.step);
    await $.agents.spawn({ cwd: args.project, prompt: "Do the step" });
  });
  on("action", { name: "hum.step-ended", label: "Report how a step went" }, async () => {});
  for (const name of ["hum.setup", "hum.runs-on", "hum.default-kind"]) on("action", { name, label: name }, async () => {});
}
"#;

struct Layout {
    root: tempfile::TempDir,
    child: std::process::Child,
}

impl Layout {
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking() {
            use std::io::Read;
            let mut log = String::new();
            if let Some(mut pipe) = self.child.stderr.take() {
                let _ = pipe.read_to_string(&mut log);
            }
            eprintln!("rupd --ci stderr:\n{log}");
        }
    }
}

fn start(name: &str) -> Layout {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();

    let hum = base.join("tmp/roundup/extensions/hum");
    std::fs::create_dir_all(hum.join("dist")).unwrap();
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hum/rup-extension.json");
    std::fs::copy(manifest, hum.join("rup-extension.json")).unwrap();
    std::fs::write(hum.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(hum.join("dist/index.js"), STAND_IN).unwrap();

    let origin = base.join("origin.git");
    git(&base, &["init", "--bare", "-q", origin.to_str().unwrap()]);
    let seed = base.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    git(&seed, &["init", "-q"]);
    std::fs::write(
        seed.join("payload.json"),
        serde_json::to_string(&mac_payload(name)).unwrap(),
    )
    .unwrap();
    git(&seed, &["add", "."]);
    git(&seed, &["commit", "-q", "-m", "payload"]);
    git(
        &seed,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(
        &seed,
        &["push", "-q", "origin", "HEAD:refs/roundup/inbox/k1"],
    );

    let workspace = base.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    git(&workspace, &["init", "-q"]);
    git(
        &workspace,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );

    let built = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = built.with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let bin = base.join("home/.roundup/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(&built, bin.join("rupd")).unwrap();
    let core = built.with_file_name("herdr-core-test");
    std::fs::copy(&core, bin.join("herdr-core-test")).expect("cargo build -p terminal first");

    let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
    let wrapper = base.join("claude");
    std::fs::write(
        &wrapper,
        format!("#!/bin/sh\nexec {} \"$@\"\n", fake.display()),
    )
    .unwrap();
    std::fs::set_permissions(
        &wrapper,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();

    let child = Command::new(bin.join("rupd"))
        .args(["--ci", "--run", "k1", "--out"])
        .arg(base.join("out"))
        .current_dir(&workspace)
        .env("HOME", base.join("home"))
        .env("RUNNER_TEMP", base.join("tmp"))
        .env("GITHUB_RUN_ID", "run-1")
        .env("RUPD_SOCKET", base.join("rupd.sock"))
        .env("ROUNDUP_DATA_DIR", base.join("data"))
        .env("ROUNDUP_RUP_BIN", &rup)
        .env("ROUNDUP_CLAUDE_BIN", &wrapper)
        .env("ROUNDUP_SIDECAR_DIR", base.join("unused-sidecar"))
        .env("CLAUDE_CONFIG_DIR", base.join("config"))
        .env("FAKE_CLAUDE_LAUNCH_LOG", base.join("launches"))
        .env("CLAUDE_CODE_OAUTH_TOKEN", "t")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    Layout { root, child }
}

async fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let begun = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while begun.elapsed() < BOUND {
        tick.tick().await;
        if let Some(value) = found() {
            return value;
        }
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn hu71_the_runner_loads_the_bundled_extension_by_name() {
    let sent = serde_json::to_value(mac_payload("hum")).unwrap();
    assert_eq!(sent["extension"]["name"], "hum");
    assert!(sent["extension"].get("dir").is_none(), "{sent}");
}

#[tokio::test]
async fn hu71_an_unbundled_extension_is_refused() {
    let mut run = start("stranger");
    let status = until("the runner to refuse", || run.child.try_wait().unwrap()).await;
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut run.child.stderr.take().unwrap(), &mut stderr).unwrap();
    assert!(!status.success());
    assert!(stderr.contains("stranger"));
    assert!(!run.path("launches").exists());
}

#[tokio::test]
async fn hu71_a_mac_payload_runs_hum_on_the_runner_layout() {
    let run = start("hum");
    let step = until("ci.step to run from the checkout", || {
        std::fs::read_to_string(run.path("tmp/roundup/extensions/hum/dist/stepped")).ok()
    })
    .await;
    assert_eq!(step, "build");
    until("ci.step to start the Agent", || {
        run.path("launches").exists().then_some(())
    })
    .await;
}

#[test]
fn hu71_the_workflow_builds_the_bundled_extensions_and_caches_them() {
    let flow = include_str!("../../rup/src/ci_setup/roundup-ci.yml");
    let jobs = flow.split("\n  resume:").collect::<Vec<_>>();
    assert_eq!(jobs.len(), 2);
    for job in jobs {
        let miss = job.split("cache-hit != 'true'").nth(1).unwrap();
        let cargo = miss.find("cargo build --release -p rupd").unwrap();
        let install = miss.find("pnpm install --frozen-lockfile").unwrap();
        let build = miss.find("run build").unwrap();
        assert!(cargo < install && install < build);
        assert!(job.contains("${{ runner.temp }}/roundup/extensions"));
        assert!(job.contains("~/.roundup/bin"));
    }
}
