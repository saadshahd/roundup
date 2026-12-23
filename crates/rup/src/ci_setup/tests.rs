#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use serde_json::json;
use serde_norway::Value;

use super::{Options, setup};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn repo(settings: Option<&serde_json::Value>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if let Some(settings) = settings {
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        std::fs::write(
            dir.path().join(".claude/settings.json"),
            settings.to_string(),
        )
        .unwrap();
    }
    dir
}

fn opts(args: &[&str]) -> Options {
    Options::parse(args).unwrap()
}

fn written(dir: &tempfile::TempDir) -> String {
    std::fs::read_to_string(dir.path().join(".github/workflows/roundup-ci.yml")).unwrap()
}

fn parsed(text: &str) -> Value {
    serde_norway::from_str(text).unwrap()
}

fn two_plugins() -> serde_json::Value {
    json!({
        "enabledPlugins": {"sound@moo.md": true, "off@moo.md": false, "lint@tools": true},
        "extraKnownMarketplaces": {
            "moo.md": {"source": {"source": "github", "repo": "saadshahd/moo.md"}},
            "tools": {"source": {"source": "git", "url": "https://example.com/tools.git"}}
        }
    })
}

fn run_lines(job: &Value) -> String {
    job["steps"]
        .as_sequence()
        .unwrap()
        .iter()
        .filter_map(|step| step["run"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn hu21_setup_writes_the_workflow_with_both_jobs() {
    let dir = repo(None);
    let said = setup(dir.path(), &Options::default(), A).unwrap();
    assert!(said.contains(".github/workflows/roundup-ci.yml"));
    let file = parsed(&written(&dir));
    let jobs = &file["jobs"];
    assert!(run_lines(&jobs["dispatch"]).contains("rupd --ci --run"));
    assert!(run_lines(&jobs["resume"]).contains("rupd --ci --after"));
    let on = &file["on"];
    assert_eq!(
        on["workflow_dispatch"]["inputs"]
            .as_mapping()
            .unwrap()
            .len(),
        1
    );
    assert!(on["workflow_dispatch"]["inputs"]["run"].is_mapping());
    assert_eq!(on["workflow_run"]["types"][0], "completed");
    assert_eq!(
        file["run-name"],
        "${{ inputs.run || github.event.workflow_run.display_title }}"
    );
    assert_eq!(file["permissions"]["contents"], "write");
    assert_eq!(file["permissions"]["actions"], "write");
}

#[test]
fn hu21_the_job_builds_rupd_at_the_setup_commit_and_caches_it() {
    let dir = repo(None);
    setup(dir.path(), &Options::default(), A).unwrap();
    let first = written(&dir);
    assert_eq!(parsed(&first)["env"]["ROUNDUP_COMMIT"], A);
    for job in ["dispatch", "resume"] {
        let steps = parsed(&first)["jobs"][job]["steps"].clone();
        let cache = steps
            .as_sequence()
            .unwrap()
            .iter()
            .find(|s| {
                s["uses"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("actions/cache@"))
            })
            .unwrap();
        assert!(
            cache["with"]["key"]
                .as_str()
                .unwrap()
                .contains("env.ROUNDUP_COMMIT")
        );
        assert!(run_lines(&parsed(&first)["jobs"][job]).contains("cargo build --release -p rupd"));
    }
    setup(dir.path(), &Options::default(), B).unwrap();
    assert_eq!(first.replace(A, B), written(&dir));
}

#[test]
fn hu21_the_job_installs_node_and_plugins_and_signs_in_from_the_secret() {
    let dir = repo(Some(&two_plugins()));
    setup(dir.path(), &opts(&["--secret", "MY_TOKEN"]), A).unwrap();
    let text = written(&dir);
    let dispatch = &parsed(&text)["jobs"]["dispatch"];
    assert!(dispatch["steps"].as_sequence().unwrap().iter().any(|s| {
        s["uses"]
            .as_str()
            .is_some_and(|u| u.starts_with("actions/setup-node@"))
    }));
    let lines = run_lines(dispatch);
    for want in [
        "claude plugin marketplace add saadshahd/moo.md",
        "claude plugin marketplace add https://example.com/tools.git",
        "claude plugin install sound@moo.md",
        "claude plugin install lint@tools",
    ] {
        assert!(lines.contains(want), "{want}");
    }
    assert!(!lines.contains("off@moo.md"));
    let signing = dispatch["steps"]
        .as_sequence()
        .unwrap()
        .iter()
        .find(|s| s["env"]["CLAUDE_CODE_OAUTH_TOKEN"].is_string())
        .unwrap();
    assert_eq!(
        signing["env"]["CLAUDE_CODE_OAUTH_TOKEN"],
        "${{ secrets.MY_TOKEN }}"
    );
    assert_eq!(text.matches("secrets.").count(), 1);
    assert!(!text.contains("set -x") && !text.contains("echo"));
}

#[test]
fn hu21_the_workflow_has_no_schedule() {
    let dir = repo(Some(&two_plugins()));
    setup(dir.path(), &Options::default(), A).unwrap();
    let file = parsed(&written(&dir));
    assert!(file["on"].get("schedule").is_none());
    assert!(!written(&dir).contains("schedule:"));
}

fn signing_env(file: &Value, job: &str) -> Value {
    file["jobs"][job]["steps"]
        .as_sequence()
        .unwrap()
        .iter()
        .find(|s| s["env"]["CLAUDE_CODE_OAUTH_TOKEN"].is_string())
        .unwrap()["env"]
        .clone()
}

#[test]
fn hu99_setup_writes_runner_container_and_env_into_both_jobs() {
    let dir = repo(None);
    let options = opts(&[
        "--runner",
        "gha-production-large",
        "--container",
        "mcr.microsoft.com/playwright:v1.64.1-noble",
        "--env",
        "CLAUDE_CODE_USE_BEDROCK=1",
        "--env",
        "ANTHROPIC_BEDROCK_BASE_URL=https://gw.example.com/v1",
    ]);
    setup(dir.path(), &options, A).unwrap();
    let file = parsed(&written(&dir));
    for job in ["dispatch", "resume"] {
        assert_eq!(file["jobs"][job]["runs-on"], "gha-production-large");
        assert_eq!(
            file["jobs"][job]["container"],
            "mcr.microsoft.com/playwright:v1.64.1-noble"
        );
    }
    let env = signing_env(&file, "dispatch");
    assert_eq!(env["CLAUDE_CODE_USE_BEDROCK"], "1");
    assert_eq!(
        env["ANTHROPIC_BEDROCK_BASE_URL"],
        "https://gw.example.com/v1"
    );
    assert_eq!(
        env["CLAUDE_CODE_OAUTH_TOKEN"],
        "${{ secrets.CLAUDE_CODE_OAUTH_TOKEN }}"
    );
    assert_eq!(env["RUN_KEY"], "${{ inputs.run }}");
}

#[test]
fn hu99_setup_without_flags_writes_the_default_file() {
    let dir = repo(None);
    setup(dir.path(), &opts(&[]), A).unwrap();
    let text = written(&dir);
    assert_eq!(text.matches("runs-on: ubuntu-latest\n").count(), 2);
    assert!(!text.contains("container:"));
    let env = signing_env(&parsed(&text), "dispatch");
    assert_eq!(env.as_mapping().unwrap().len(), 2);
    let again = repo(None);
    setup(again.path(), &opts(&[]), A).unwrap();
    assert_eq!(text, written(&again));
}

#[test]
fn hu99_a_malformed_flag_writes_nothing() {
    for args in [
        &["--runner"][..],
        &["--env", "NOEQUALS"],
        &["--env", "1BAD=x"],
        &["--env", "A-B=x"],
        &["--env", "A=x\ny"],
        &["--container", "img\nx"],
        &["--env", "A=1", "--env", "A=2"],
        &["--bogus", "x"],
    ] {
        let err = Options::parse(args).unwrap_err();
        assert!(err.contains("usage: rup ci setup"), "{args:?}");
    }
    let dir = repo(None);
    let options = opts(&["--env", "CLAUDE_CODE_OAUTH_TOKEN=x"]);
    assert!(setup(dir.path(), &options, A).is_err());
    assert!(!dir.path().join(".github").exists());
}

#[test]
fn hu99_env_values_are_quoted_yaml_strings() {
    let dir = repo(None);
    let options = opts(&[
        "--env",
        "TOKEN=${{ secrets.X }}",
        "--env",
        "H=a: b # c",
        "--env",
        "EQ=k=v",
    ]);
    setup(dir.path(), &options, A).unwrap();
    let env = signing_env(&parsed(&written(&dir)), "dispatch");
    assert_eq!(env["TOKEN"], "${{ secrets.X }}");
    assert_eq!(env["H"], "a: b # c");
    assert_eq!(env["EQ"], "k=v");
    assert!(written(&dir).contains("TOKEN: \"${{ secrets.X }}\""));
}

#[test]
fn hu107_a_value_holding_a_placeholder_is_written_literally() {
    let dir = repo(Some(&two_plugins()));
    let options = opts(&[
        "--runner",
        "@COMMIT@",
        "--container",
        "@ENV@",
        "--secret",
        "@PLUGINS@",
        "--env",
        "X=@PLUGINS@",
        "--env",
        "Y=@SECRET@",
        "--env",
        "Z=@COMMIT@@ENV@",
    ]);
    setup(dir.path(), &options, A).unwrap();
    let text = written(&dir);
    let file = parsed(&text);
    for job in ["dispatch", "resume"] {
        assert_eq!(file["jobs"][job]["runs-on"], "@COMMIT@");
        assert_eq!(file["jobs"][job]["container"], "@ENV@");
    }
    let env = signing_env(&file, "dispatch");
    assert_eq!(env["X"], "@PLUGINS@");
    assert_eq!(env["Y"], "@SECRET@");
    assert_eq!(env["Z"], "@COMMIT@@ENV@");
    assert!(text.contains("secrets.@PLUGINS@ }}"));
    assert_eq!(text.matches(&format!("\"{A}\"")).count(), 1);
    assert_eq!(
        text.matches("claude plugin install sound@moo.md").count(),
        1
    );
}
