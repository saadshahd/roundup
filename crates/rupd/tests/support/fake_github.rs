#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct FakeGithub {
    root: tempfile::TempDir,
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

impl FakeGithub {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let this = Self { root };
        git(this.root.path(), &["init", "--bare", "-q", "origin.git"]);
        git(this.root.path(), &["init", "-q", "project"]);
        git(
            &this.project(),
            &["remote", "add", "origin", this.origin().to_str().unwrap()],
        );
        std::fs::create_dir(this.root.path().join("runs")).unwrap();
        let script = format!(
            r#"#!/bin/sh
echo "$@" >> '{log}'
case "$1 $2" in
"api -i")
  prefix="refs/${{3#*matching-refs/}}"
  list=$(git --git-dir='{origin}' for-each-ref --format='%(objectname) %(refname)' "$prefix")
  etag="\"$(printf %s "$list" | git hash-object --stdin)\""
  shift 3
  while [ $# -gt 0 ]; do
    [ "$1" = -H ] && [ "$2" = "If-None-Match: $etag" ] && {{ echo "gh: HTTP 304" >&2; exit 1; }}
    shift
  done
  printf 'HTTP/2.0 200 OK\r\nEtag: %s\r\n\r\n[' "$etag"
  sep=
  printf '%s\n' "$list" | while read sha name; do
    [ -n "$name" ] || continue
    printf '%s{{"ref":"%s","object":{{"sha":"%s"}}}}' "$sep" "$name" "$sha"; sep=,
  done
  printf ']'
  ;;
"workflow run") [ -f '{fail_dispatch}' ] && {{ rm '{fail_dispatch}'; echo "gh: HTTP 502" >&2; exit 1; }}; true ;;
"run cancel") ;;
"run view") cat '{runs}'/"$3" ;;
"repo view") printf '{{"visibility":"%s","nameWithOwner":"acme/app"}}' "$(cat '{visibility}' 2>/dev/null || echo PRIVATE)" ;;
*) echo "gh: the fake does not know $1 $2" >&2; exit 1 ;;
esac
"#,
            runs = this.root.path().join("runs").display(),
            log = this.log_path().display(),
            fail_dispatch = this.root.path().join("fail_dispatch").display(),
            visibility = this.root.path().join("visibility").display(),
            origin = this.origin().display(),
        );
        let gh = this.gh();
        std::fs::write(&gh, script).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        this
    }

    pub fn origin(&self) -> PathBuf {
        self.root.path().join("origin.git")
    }

    pub fn project(&self) -> PathBuf {
        self.root.path().join("project")
    }

    pub fn gh(&self) -> PathBuf {
        self.root.path().join("gh")
    }

    pub fn fail_next_dispatch(&self) {
        std::fs::write(self.root.path().join("fail_dispatch"), "").unwrap();
    }

    pub fn set_visibility(&self, visibility: &str) {
        std::fs::write(self.root.path().join("visibility"), visibility).unwrap();
    }

    pub fn set_run(&self, id: &str, conclusion: &str, run_key: &str) {
        let body = serde_json::json!({"conclusion": conclusion, "displayTitle": run_key});
        std::fs::write(self.root.path().join("runs").join(id), body.to_string()).unwrap();
    }

    pub fn push_ref(&self, refname: &str, file: Option<(&str, &str)>) {
        let project = self.project();
        let tree = match file {
            Some((name, text)) => {
                std::fs::write(project.join(name), text).unwrap();
                let blob = git(&project, &["hash-object", "-w", name]);
                let mut mktree = Command::new("git")
                    .args(["mktree"])
                    .current_dir(&project)
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                writeln!(mktree.stdin.take().unwrap(), "100644 blob {blob}\t{name}").unwrap();
                String::from_utf8(mktree.wait_with_output().unwrap().stdout).unwrap()
            }
            None => git(&project, &["hash-object", "-t", "tree", "-w", "/dev/null"]),
        };
        let commit = git(&project, &["commit-tree", tree.trim(), "-m", "ref"]);
        git(
            &project,
            &[
                "push",
                "--quiet",
                "--force",
                "origin",
                &format!("{commit}:{refname}"),
            ],
        );
    }

    fn log_path(&self) -> PathBuf {
        self.root.path().join("gh.log")
    }

    pub fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.log_path())
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub fn listings(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|call| call.starts_with("api -i "))
            .collect()
    }

    pub fn push_reports(&self, run_key: &str, agent: &str, lines: &[String]) {
        let project = self.project();
        std::fs::write(project.join("reports.jsonl"), lines.join("\n") + "\n").unwrap();
        let blob = git(&project, &["hash-object", "-w", "reports.jsonl"]);
        let mut mktree = Command::new("git")
            .args(["mktree"])
            .current_dir(&project)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            mktree.stdin.take().unwrap(),
            "100644 blob {blob}\treports.jsonl"
        )
        .unwrap();
        let tree = String::from_utf8(mktree.wait_with_output().unwrap().stdout).unwrap();
        let commit = git(&project, &["commit-tree", tree.trim(), "-m", "reports"]);
        git(
            &project,
            &[
                "push",
                "--quiet",
                "--force",
                "origin",
                &format!("{commit}:refs/roundup/runs/{run_key}/{agent}"),
            ],
        );
    }
}

pub fn report(hold: &str, run_key: &str, agent: &str, seq: u64, kind: serde_json::Value) -> String {
    serde_json::json!({
        "hold": hold,
        "report": format!("{run_key}/{agent}:{seq}"),
        "kind": kind,
    })
    .to_string()
}
