use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::ci::{CiKind, CiPayload, CiReport};

use super::{fail, ref_safe};

pub(super) const PUSH_EVERY: Duration = Duration::from_secs(3);

const NO_AGENT: &str = "step";

const FILE: &str = "reports.jsonl";

pub(super) const CONVERSATIONS: &str = "refs/roundup/conversations/";

#[derive(Default)]
struct Lane {
    synced: bool,
    seq: u64,
    text: String,
    parent: Option<String>,
    queued: Vec<CiKind>,
    unpushed: String,
    bytes: Pending,
}

#[derive(Default)]
struct Pending {
    at: u64,
    bytes: Vec<u8>,
    sealed: Vec<CiKind>,
}

impl Pending {
    fn absorb(&mut self, at: u64, bytes: &[u8]) {
        if self.bytes.is_empty() {
            self.at = at;
        }
        self.bytes.extend_from_slice(bytes);
    }

    fn gap(&mut self, at: u64, from: u64, resumes: u64) {
        self.seal();
        self.sealed.push(CiKind::TerminalGap { at, from, resumes });
    }

    fn seal(&mut self) {
        if !self.bytes.is_empty() {
            let chunk = CiKind::Terminal {
                at: self.at,
                bytes: STANDARD.encode(std::mem::take(&mut self.bytes)),
            };
            self.sealed.push(chunk);
        }
    }

    fn chunks(&mut self) -> Vec<CiKind> {
        self.seal();
        std::mem::take(&mut self.sealed)
    }

    fn is_empty(&self) -> bool {
        self.bytes.is_empty() && self.sealed.is_empty()
    }

    fn take_from(&mut self, mut early: Pending) {
        let mut sealed = std::mem::take(&mut early.sealed);
        early.seal();
        sealed.append(&mut early.sealed);
        self.sealed.splice(0..0, sealed);
    }
}

pub(super) struct Outbox {
    repo: PathBuf,
    run_key: String,
    hold: String,
    run_id: Option<String>,
    lanes: BTreeMap<String, Lane>,
    homeless: Vec<CiKind>,
    homeless_bytes: Pending,
    last_agent: Option<String>,
    last_push: Option<Instant>,
}

fn lane_name(agent: &str) -> String {
    let name: String = agent
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_start_matches('.');
    if ref_safe(name) {
        name.to_owned()
    } else {
        NO_AGENT.to_owned()
    }
}

impl Outbox {
    pub(super) fn new(payload: &CiPayload, run_id: Option<String>, repo: PathBuf) -> Self {
        Self {
            repo,
            run_key: payload.run_key.clone(),
            hold: payload.hold.clone(),
            run_id,
            lanes: BTreeMap::new(),
            homeless: Vec::new(),
            homeless_bytes: Pending::default(),
            last_agent: None,
            last_push: None,
        }
    }

    pub(super) fn report(&mut self, agent: Option<&str>, kind: CiKind) {
        if let Some(agent) = agent {
            let lane = lane_name(agent);
            let early = std::mem::take(&mut self.homeless);
            let early_bytes = std::mem::take(&mut self.homeless_bytes);
            let entry = self.lanes.entry(lane.clone()).or_default();
            entry.queued.extend(early);
            entry.bytes.take_from(early_bytes);
            self.last_agent = Some(lane);
        }
        match self.last_agent.clone() {
            Some(lane) => self.lanes.entry(lane).or_default().queued.push(kind),
            None => self.homeless.push(kind),
        }
    }

    pub(super) fn terminal(&mut self, agent: Option<&str>, at: u64, bytes: &[u8]) {
        let lane = agent.map(lane_name).or_else(|| self.last_agent.clone());
        match lane {
            Some(lane) => self.lanes.entry(lane).or_default().bytes.absorb(at, bytes),
            None => self.homeless_bytes.absorb(at, bytes),
        }
    }

    pub(super) fn terminal_gap(&mut self, agent: Option<&str>, at: u64, from: u64, resumes: u64) {
        let lane = agent.map(lane_name).or_else(|| self.last_agent.clone());
        match lane {
            Some(lane) => self
                .lanes
                .entry(lane)
                .or_default()
                .bytes
                .gap(at, from, resumes),
            None => self.homeless_bytes.gap(at, from, resumes),
        }
    }

    fn waiting(&self) -> bool {
        self.lanes.values().any(|lane| {
            !lane.queued.is_empty() || !lane.unpushed.is_empty() || !lane.bytes.is_empty()
        })
    }

    pub(super) fn due(&self) -> Option<tokio::time::Instant> {
        if !self.waiting() {
            return None;
        }
        let at = self
            .last_push
            .map_or_else(Instant::now, |at| at + PUSH_EVERY);
        Some(tokio::time::Instant::from_std(at))
    }

    pub(super) fn push(&mut self, last: bool) -> io::Result<()> {
        self.last_push = Some(Instant::now());
        if last && self.last_agent.is_none() && !self.homeless.is_empty() {
            let kinds = std::mem::take(&mut self.homeless);
            let bytes = std::mem::take(&mut self.homeless_bytes);
            let lane = self.lanes.entry(NO_AGENT.to_owned()).or_default();
            lane.queued = kinds;
            lane.bytes.take_from(bytes);
        }
        let mut failed = None;
        let names: Vec<String> = self.lanes.keys().cloned().collect();
        for name in names {
            if let Err(err) = self.push_lane(&name) {
                failed = Some(err);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    pub(super) fn save_conversation(
        &mut self,
        agent: &str,
        session: &str,
        records: &[u8],
    ) -> io::Result<()> {
        let text =
            std::str::from_utf8(records).map_err(|_| fail("the conversation is not text"))?;
        let blob = git_in(&self.repo, &["hash-object", "-w", "--stdin"], Some(text))?;
        let tree = git_in(
            &self.repo,
            &["mktree"],
            Some(&format!("100644 blob {}\t{session}.jsonl\n", blob.trim())),
        )?;
        let commit = git_in(
            &self.repo,
            &[
                "-c",
                "user.name=roundup",
                "-c",
                "user.email=roundup@localhost",
                "commit-tree",
                tree.trim(),
                "-m",
                "conversation",
            ],
            None,
        )?;
        let refname = format!("{CONVERSATIONS}{}/{}", self.run_key, lane_name(agent));
        git_in(
            &self.repo,
            &[
                "push",
                "--quiet",
                "--force",
                "origin",
                &format!("{}:{refname}", commit.trim()),
            ],
            None,
        )?;
        self.report(
            Some(agent),
            CiKind::ConversationSaved {
                session: session.to_owned(),
            },
        );
        Ok(())
    }

    fn push_lane(&mut self, name: &str) -> io::Result<()> {
        let refname = format!("refs/roundup/runs/{}/{name}", self.run_key);
        let repo = self.repo.clone();
        let (run_key, hold) = (self.run_key.clone(), self.hold.clone());
        let lane = self.lanes.entry(name.to_owned()).or_default();
        if !lane.synced {
            sync(&repo, &refname, lane)?;
        }
        let chunks = lane.bytes.chunks();
        for kind in chunks.into_iter().chain(std::mem::take(&mut lane.queued)) {
            lane.seq += 1;
            let report = CiReport {
                hold: hold.clone(),
                report: format!("{run_key}/{name}:{}", lane.seq),
                run: self.run_id.take(),
                kind,
            };
            lane.unpushed
                .push_str(&serde_json::to_string(&report).map_err(io::Error::other)?);
            lane.unpushed.push('\n');
        }
        if lane.unpushed.is_empty() {
            return Ok(());
        }
        let text = format!("{}{}", lane.text, lane.unpushed);
        let commit = commit(&repo, &text, lane.parent.as_deref())?;
        git_in(
            &repo,
            &["push", "--quiet", "origin", &format!("{commit}:{refname}")],
            None,
        )?;
        lane.text = text;
        lane.unpushed.clear();
        lane.parent = Some(commit);
        Ok(())
    }
}

fn sync(repo: &PathBuf, refname: &str, lane: &mut Lane) -> io::Result<()> {
    let listed = git_in(repo, &["ls-remote", "origin", refname], None)?;
    if !listed.trim().is_empty() {
        git_in(
            repo,
            &["fetch", "--no-tags", "--quiet", "origin", refname],
            None,
        )?;
        let text = git_in(repo, &["show", &format!("FETCH_HEAD:{FILE}")], None)?;
        lane.seq = text
            .lines()
            .filter_map(|line| serde_json::from_str::<CiReport>(line).ok())
            .filter_map(|report| report.report.rsplit(':').next()?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        lane.parent = Some(
            git_in(repo, &["rev-parse", "FETCH_HEAD"], None)?
                .trim()
                .to_owned(),
        );
        lane.text = text;
    }
    lane.synced = true;
    Ok(())
}

fn commit(repo: &PathBuf, text: &str, parent: Option<&str>) -> io::Result<String> {
    let blob = git_in(repo, &["hash-object", "-w", "--stdin"], Some(text))?;
    let tree = git_in(
        repo,
        &["mktree"],
        Some(&format!("100644 blob {}\t{FILE}\n", blob.trim())),
    )?;
    let mut args = vec![
        "-c",
        "user.name=roundup",
        "-c",
        "user.email=roundup@localhost",
        "commit-tree",
        tree.trim(),
        "-m",
        "reports",
    ];
    if let Some(parent) = parent {
        args.extend(["-p", parent]);
    }
    Ok(git_in(repo, &args, None)?.trim().to_owned())
}

pub(super) fn git_in(repo: &PathBuf, args: &[&str], input: Option<&str>) -> io::Result<String> {
    let mut child = rpc::busy::command("git")
        .args(args)
        .current_dir(repo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take()
        && let Some(input) = input
    {
        stdin.write_all(input.as_bytes())?;
    }
    let done = child.wait_with_output()?;
    if !done.status.success() {
        return Err(fail("a git call for the outbox failed"));
    }
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::ci::{CiExtension, CiTodo};

    fn payload() -> CiPayload {
        CiPayload {
            run_key: "k9".into(),
            hold: "h9".into(),
            todo: CiTodo {
                id: 1,
                title: "t".into(),
                body: "b".into(),
                change: 1,
                comments: Vec::new(),
            },
            pads: vec![],
            step: "s".into(),
            branch: "b".into(),
            extension: CiExtension {
                dir: String::new(),
                name: "x".into(),
                grants: vec![],
            },
            settings: serde_json::Value::Null,
            retries: 0,
            answer: None,
            resume_of: None,
            base: None,
        }
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        git_in(&dir.to_path_buf(), args, None).unwrap();
    }

    fn ids(origin: &std::path::Path) -> Vec<String> {
        let shown = git_in(
            &origin.to_path_buf(),
            &["show", &format!("refs/roundup/runs/k9/a-1:{FILE}")],
            None,
        )
        .unwrap();
        shown
            .lines()
            .map(|line| serde_json::from_str::<CiReport>(line).unwrap().report)
            .collect()
    }

    #[test]
    fn hu11b_no_report_id_repeats_across_a_resume() {
        let root = tempfile::tempdir().unwrap();
        let origin = root.path().join("origin.git");
        let runner = root.path().join("runner");
        std::fs::create_dir_all(&runner).unwrap();
        git(
            root.path(),
            &["init", "--bare", "-q", origin.to_str().unwrap()],
        );
        git(&runner, &["init", "-q"]);
        git(
            &runner,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        for round in 0..2 {
            let mut outbox = Outbox::new(&payload(), Some(format!("run-{round}")), runner.clone());
            outbox.report(Some("a-1"), CiKind::StepDone);
            outbox.report(None, CiKind::Capped);
            outbox.push(true).unwrap();
        }
        assert_eq!(
            ids(&origin),
            ["k9/a-1:1", "k9/a-1:2", "k9/a-1:3", "k9/a-1:4"]
        );
    }

    #[test]
    fn hu38_a_gap_record_sits_between_the_chunks_it_separates() {
        let mut outbox = Outbox::new(&payload(), None, PathBuf::new());
        outbox.terminal(Some("a-1"), 1, b"one");
        outbox.terminal_gap(Some("a-1"), 2, 3, 900);
        outbox.terminal(Some("a-1"), 3, b"two");
        let lane = outbox.lanes.get_mut("a-1").unwrap();
        let kinds = lane.bytes.chunks();
        let [
            CiKind::Terminal { bytes: one, .. },
            CiKind::TerminalGap { from, resumes, .. },
            CiKind::Terminal { bytes: two, .. },
        ] = kinds.as_slice()
        else {
            panic!("{kinds:?}");
        };
        assert_eq!(STANDARD.decode(one).unwrap(), b"one");
        assert_eq!((*from, *resumes), (3, 900));
        assert_eq!(STANDARD.decode(two).unwrap(), b"two");
    }
}
