use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use contracts::ci::{CiKind, CiPayload, CiReport};
use serde::Deserialize;

use super::outbox::{Outbox, git_in};
use super::{fail, ref_safe};
use crate::github;
use crate::github_send::WORKFLOW;

const DEFAULT_CAP: u64 = 3;

#[derive(Debug, PartialEq, Eq)]
pub enum After {
    NotCutOff,
    Resumed(String),
    Capped,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Finished {
    conclusion: String,
    display_title: String,
}

fn split(run_key: &str) -> (&str, u64) {
    run_key
        .rsplit_once("-r")
        .and_then(|(base, n)| Some((base, n.parse().ok()?)))
        .unwrap_or((run_key, 0))
}

fn closes(kind: &CiKind) -> bool {
    matches!(
        kind,
        CiKind::Question { .. } | CiKind::Landed | CiKind::Capped
    )
}

fn reported_end(repo: &PathBuf, run_key: &str) -> io::Result<bool> {
    let pattern = format!("refs/roundup/runs/{run_key}/*");
    let listed = git_in(repo, &["ls-remote", "origin", &pattern], None)?;
    for refname in listed.lines().filter_map(|line| line.split('\t').nth(1)) {
        git_in(
            repo,
            &["fetch", "--no-tags", "--quiet", "origin", refname],
            None,
        )?;
        let text = git_in(repo, &["show", "FETCH_HEAD:reports.jsonl"], None)?;
        let last = text
            .lines()
            .filter_map(|line| serde_json::from_str::<CiReport>(line).ok())
            .rfind(|report| !matches!(report.kind, CiKind::Terminal { .. }));
        if last.is_some_and(|report| closes(&report.kind)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn commit(repo: &PathBuf, tree_entry: &str) -> io::Result<String> {
    let tree = git_in(repo, &["mktree"], Some(tree_entry))?;
    let commit = git_in(
        repo,
        &[
            "-c",
            "user.name=roundup",
            "-c",
            "user.email=roundup@localhost",
            "commit-tree",
            tree.trim(),
            "-m",
            "ci",
        ],
        None,
    )?;
    Ok(commit.trim().to_owned())
}

pub async fn after(gh: &OsStr, repo: &Path, run_id: &str) -> io::Result<After> {
    let repo = repo.to_path_buf();
    if run_id.is_empty() || !run_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(fail("the run id is not a number"));
    }
    let shown = github::run_paused(
        gh,
        &repo,
        &["run", "view", run_id, "--json", "conclusion,displayTitle"],
        None,
    )
    .await
    .map_err(|_| fail("gh could not read the run"))?;
    let finished: Finished =
        serde_json::from_str(&shown).map_err(|_| fail("gh gave no conclusion for the run"))?;
    let run_key = finished.display_title;
    if finished.conclusion == "success" || !ref_safe(&run_key) {
        return Ok(After::NotCutOff);
    }

    let inbox = format!("refs/roundup/inbox/{run_key}");
    git_in(
        &repo,
        &["fetch", "--no-tags", "--quiet", "origin", &inbox],
        None,
    )
    .map_err(|_| fail("the inbox ref could not be fetched from origin"))?;
    let payload = git_in(&repo, &["show", "FETCH_HEAD:payload.json"], None)?;
    let mut payload: CiPayload =
        serde_json::from_str(&payload).map_err(|_| fail("the payload is not a CiPayload"))?;
    if payload.run_key != run_key || !ref_safe(&payload.hold) {
        return Err(fail("the payload names another run or an unsafe hold"));
    }

    let stop = format!("refs/roundup/stop/{}", payload.hold);
    if !git_in(&repo, &["ls-remote", "origin", &stop], None)?
        .trim()
        .is_empty()
        || reported_end(&repo, &run_key)?
    {
        return Ok(After::NotCutOff);
    }

    let (base, done) = split(&run_key);
    let next = done + 1;
    let cap = payload
        .settings
        .get("ciRetryCap")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(DEFAULT_CAP);
    if next > cap {
        let mut outbox = Outbox::new(&payload, None, repo);
        outbox.report(None, CiKind::Capped);
        outbox.push(true)?;
        return Ok(After::Capped);
    }

    let resume = format!("{base}-r{next}");
    let resumed = format!("refs/roundup/inbox/{resume}");
    if !git_in(&repo, &["ls-remote", "origin", &resumed], None)?
        .trim()
        .is_empty()
    {
        return Ok(After::Resumed(resume));
    }
    payload.run_key.clone_from(&resume);
    payload.retries = u32::try_from(next).unwrap_or(u32::MAX);
    payload.resume_of = Some(run_key);
    let text = serde_json::to_string(&payload).map_err(io::Error::other)?;
    let blob = git_in(&repo, &["hash-object", "-w", "--stdin"], Some(&text))?;
    let commit = commit(
        &repo,
        &format!("100644 blob {}\tpayload.json\n", blob.trim()),
    )?;
    git_in(
        &repo,
        &[
            "push",
            "--quiet",
            "--force",
            "origin",
            &format!("{commit}:refs/roundup/inbox/{resume}"),
        ],
        None,
    )?;
    let dispatched = github::run_paused(
        gh,
        &repo,
        &["workflow", "run", WORKFLOW, "-f", &format!("run={resume}")],
        None,
    )
    .await;
    if dispatched.is_err() {
        let _ = git_in(
            &repo,
            &["push", "--quiet", "origin", &format!(":{resumed}")],
            None,
        );
        return Err(fail("the resume could not be dispatched"));
    }
    Ok(After::Resumed(resume))
}
