//! U3523a, U3523f: the Project's saved and live Claude Code sessions, listed through the bundled
//! Node sidecar (TypeScript Agent SDK) and `claude agents --json`. Vendor storage and paths stay
//! here (P4). The sidecar runs only while a listing does and is reaped when it ends or is dropped.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use rpc::RpcError;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;

use contracts::project::ImportExclusionCause;

use super::discovery::{ImportExclusion, io_error, source_revision};
use super::{Launcher, is_uuid};
use crate::worktree::canonical_path;

const BUDGET: Duration = Duration::from_secs(18);
const MAX_RECORD: u64 = 8 * 1024 * 1024;
const MAX_CWDS: usize = 64;
/// How much of an unrelated-Project session with no SDK cwd is read to find one (U3523h).
const PROBE_BYTES: u64 = 256 * 1024;
const MAX_NOTICE_BYTES: u64 = 64 * 1024;

/// A running program `claude agents --json` reported; each field only when it supplied one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub pid: Option<u32>,
    pub cwd: Option<String>,
    pub name: Option<String>,
    pub busy: Option<bool>,
    pub started_at_ms: Option<i64>,
}

/// One session offered once. `revision` binds an approval to the source file facts listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub source: String,
    pub title: String,
    /// The first recorded directory inside the Project, relative to it.
    pub cwd: PathBuf,
    pub last_activity_ms: i64,
    pub revision: String,
    pub live: Option<Live>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Newest first, equal times by source identity.
    pub candidates: Vec<Listed>,
    pub excluded: Vec<ImportExclusion>,
    /// What the sidecar printed on stderr, kept for the reader.
    pub notices: Vec<String>,
    pub sdk: String,
}

/// The bundled runtime: `<dir>/node` and `<dir>/list.mjs` beside its `node_modules`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sidecar {
    pub dir: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    session_id: String,
    summary: Option<String>,
    custom_title: Option<String>,
    last_modified: i64,
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct Found {
    sdk: String,
    #[serde(default)]
    path: Option<PathBuf>,
    #[serde(default)]
    scoped: Vec<Row>,
    #[serde(default)]
    others: Vec<Row>,
    #[serde(default)]
    found: Option<bool>,
    #[serde(default)]
    released: Option<bool>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    commands: Vec<contracts::agent::SessionCommand>,
}

/// The sidecar child: killed if dropped, so a cancelled or superseded listing reaps it.
struct Running {
    child: tokio::process::Child,
    stdin: tokio::process::ChildStdin,
    stdout: tokio::io::BufReader<tokio::process::ChildStdout>,
    /// Taken by the first reader of the notices; a JoinHandle answers once.
    notices: Option<tokio::task::JoinHandle<Vec<String>>>,
    deadline: Instant,
}

impl Running {
    async fn ask(&mut self, request: &Value) -> Result<Found, RpcError> {
        let mut line = request.to_string();
        line.push('\n');
        let mut reply = String::new();
        let exchange = async {
            self.stdin.write_all(line.as_bytes()).await?;
            self.stdin.flush().await?;
            self.stdout.read_line(&mut reply).await
        };
        match tokio::time::timeout_at(self.deadline, exchange).await {
            Err(_) => return Err(too_slow()),
            Ok(Ok(0)) | Ok(Err(_)) => return Err(self.died().await),
            Ok(Ok(_)) => {}
        }
        let found: Found = serde_json::from_str(&reply).map_err(|err| {
            RpcError::internal(format!(
                "the listing sidecar answered something unreadable ({err}); reinstall roundup"
            ))
        })?;
        match found.error {
            Some(error) => Err(RpcError::conflict(format!(
                "the Claude Agent SDK refused the listing: {error}; update roundup and Claude Code"
            ))),
            None => Ok(found),
        }
    }

    async fn died(&mut self) -> RpcError {
        let status = tokio::time::timeout(Duration::from_secs(2), self.child.wait()).await;
        let _ = self.child.start_kill();
        let notices = Self::read(self.notices.take()).await.join(" ");
        RpcError::internal(format!(
            "the listing sidecar stopped early ({}): {notices}; reinstall roundup",
            match status {
                Ok(Ok(status)) => status.to_string(),
                _ => "no exit status".into(),
            }
        ))
    }

    /// End the child by closing its input; the notices it printed come back.
    async fn finish(self) -> Vec<String> {
        let Self {
            mut child,
            stdin,
            notices,
            ..
        } = self;
        drop(stdin);
        if tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .is_err()
        {
            let _ = child.kill().await;
        }
        Self::read(notices).await
    }

    async fn read(notices: Option<tokio::task::JoinHandle<Vec<String>>>) -> Vec<String> {
        match notices {
            Some(notices) => notices.await.unwrap_or_default(),
            None => Vec::new(),
        }
    }
}

fn too_slow() -> RpcError {
    RpcError::unknown_outcome("listing took too long; Refresh to try again")
}

impl Sidecar {
    /// `ROUNDUP_SIDECAR_DIR`, else the `sidecar` folder beside the running Daemon.
    pub(super) fn beside(exe: &Path, var: Option<std::ffi::OsString>) -> Option<Self> {
        Some(Self {
            dir: var.map_or_else(|| exe.with_file_name("sidecar"), PathBuf::from),
        })
    }

    /// Synchronous conversation/Mark callers share the bounded, reaped sidecar transport.
    pub(super) fn path(&self, config: &Path, request: Value) -> Result<PathBuf, RpcError> {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(RpcError::internal)?
                        .block_on(async {
                            let mut running = self.start(config, Instant::now() + BUDGET).await?;
                            let result = running.ask(&request).await;
                            running.finish().await;
                            result?.path.ok_or_else(|| {
                                RpcError::internal(
                                    "SDK returned no storage path; reinstall roundup",
                                )
                            })
                        })
                })
                .join()
                .map_err(|_| RpcError::internal("SDK storage worker stopped"))?
        })
    }

    /// U8825b: whether the SDK finds a saved transcript for session `id`; one that Claude Code
    /// never wrote is `false`, any other failure of the lookup is an error.
    pub(super) async fn saved(&self, config: &Path, id: &str) -> Result<bool, RpcError> {
        let mut running = self.start(config, Instant::now() + BUDGET).await?;
        let found = running
            .ask(&json!({"op": "resolve", "sessionId": id, "missingOk": true}))
            .await;
        running.finish().await;
        Ok(found?.path.is_some())
    }

    pub(super) async fn release(
        &self,
        config: &Path,
        id: &str,
        dir: &Path,
    ) -> Result<bool, RpcError> {
        let mut running = self.start(config, Instant::now() + BUDGET).await?;
        let found = running
            .ask(&json!({"op": "release", "sessionId": id, "dir": dir}))
            .await;
        running.finish().await;
        Ok(found?.released.unwrap_or(false))
    }

    /// HU34: the `/` commands and skills of the session `cwd` and `settings` start, from the SDK's
    /// initialize handshake alone, which sends the Model no turn.
    pub(super) async fn commands(
        &self,
        config: &Path,
        cwd: &Path,
        settings: &Path,
        claude: &str,
    ) -> Result<Vec<contracts::agent::SessionCommand>, RpcError> {
        let mut running = self.start(config, Instant::now() + BUDGET).await?;
        let found = running
            .ask(&json!({"op": "commands", "cwd": cwd, "settings": settings, "claude": claude}))
            .await;
        running.finish().await;
        Ok(found?.commands)
    }

    fn node(&self) -> PathBuf {
        #[cfg(any(test, feature = "test-support"))]
        if self.dir.canonicalize().ok()
            == Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../packages/sidecar")
                .canonicalize()
                .ok()
        {
            return PathBuf::from("node");
        }
        self.dir.join("node")
    }

    async fn start(&self, config: &Path, deadline: Instant) -> Result<Running, RpcError> {
        let node = self.node();
        let script = self.dir.join("list.mjs");
        if let Some(missing) = [&node, &script]
            .into_iter()
            .find(|p| p.components().count() > 1 && !p.is_file())
        {
            let repair = if cfg!(debug_assertions) {
                // Shell quoting keeps the repair usable for checkout paths containing spaces.
                let dir = self.dir.to_string_lossy().replace('\'', "'\"'\"'");
                format!(
                    "from the checkout root run `pnpm install` then `tools/sidecar/bundle.sh '{dir}' --local-node`"
                )
            } else {
                "reinstall roundup".to_owned()
            };
            return Err(RpcError::not_found(format!(
                "roundup's bundled Node runtime is incomplete: {} is missing; {repair} (or point ROUNDUP_SIDECAR_DIR at a complete sidecar folder)",
                missing.display()
            )));
        }
        let mut child = rpc::busy::async_command(&node)
            .arg(&script)
            .current_dir(&self.dir)
            .env("CLAUDE_CONFIG_DIR", config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| {
                RpcError::not_found(format!(
                    "cannot start the bundled Node runtime {}: {err}; reinstall roundup",
                    node.display()
                ))
            })?;
        let (Some(stdin), Some(stdout), Some(mut stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(RpcError::internal("Node runtime pipes missing"));
        };
        let stdout = tokio::io::BufReader::new(stdout);
        let notices = tokio::spawn(async move {
            let mut text = Vec::new();
            let _ = (&mut stderr)
                .take(MAX_NOTICE_BYTES)
                .read_to_end(&mut text)
                .await;
            // Keep draining so a chatty SDK never blocks on a full pipe.
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
            String::from_utf8_lossy(&text)
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_owned)
                .collect()
        });
        Ok(Running {
            child,
            stdin,
            stdout,
            notices: Some(notices),
            deadline,
        })
    }
}

/// `claude agents --json --cwd <path>`: the running programs started under `path`.
async fn live_rows(
    bin: &str,
    path: &Path,
    deadline: Instant,
) -> Result<Vec<(String, Live)>, RpcError> {
    let output = tokio::time::timeout_at(
        deadline,
        rpc::busy::async_command(bin)
            .args(["agents", "--json", "--cwd"])
            .arg(path)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| too_slow())?
    .map_err(|err| {
        RpcError::not_found(format!(
            "cannot run Claude Code `{bin}` to read live sessions: {err}; install Claude Code or set ROUNDUP_CLAUDE_BIN"
        ))
    })?;
    let incompatible = |why: String| {
        RpcError::conflict(format!(
            "`{bin} agents --json` is not usable ({why}); update Claude Code"
        ))
    };
    if !output.status.success() {
        return Err(incompatible(format!(
            "{}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let rows: Vec<Value> =
        serde_json::from_slice(&output.stdout).map_err(|err| incompatible(err.to_string()))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let id = ["sessionId", "session_id", "id"]
                .iter()
                .find_map(|key| row[key].as_str())?
                .to_ascii_lowercase();
            let text = |keys: &[&str]| {
                keys.iter()
                    .find_map(|key| row[key].as_str())
                    .map(str::to_owned)
            };
            let busy = row["busy"].as_bool().or_else(|| {
                match row["status"].as_str().or_else(|| row["state"].as_str())? {
                    "busy" | "working" | "running" => Some(true),
                    "idle" | "waiting" => Some(false),
                    _ => None,
                }
            });
            let started = &row["startedAt"];
            let started_at_ms = started.as_i64().or_else(|| {
                started.as_str().and_then(|text| {
                    let at = time::OffsetDateTime::parse(
                        text,
                        &time::format_description::well_known::Rfc3339,
                    )
                    .ok()?;
                    i64::try_from((at - time::OffsetDateTime::UNIX_EPOCH).whole_milliseconds()).ok()
                })
            });
            Some((
                id,
                Live {
                    pid: row["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()),
                    cwd: text(&["cwd"]),
                    name: text(&["name"]),
                    busy,
                    started_at_ms,
                },
            ))
        })
        .collect())
}

/// `cwd` below `root` by path components (never string prefixes), as a path relative to it.
fn below<'a>(cwd: &'a Path, root: &Path) -> Option<&'a Path> {
    cwd.strip_prefix(root).ok()
}

/// Where a recorded directory lands in the Project: the folder itself or a descendant, or the
/// same place under one of the Project's registered Worktrees. roundup's own `.roundup/` is
/// never a place. The folder need not exist.
fn map_into_project(
    cwd: &Path,
    project: &Path,
    worktrees: &[PathBuf],
) -> Result<Option<PathBuf>, &'static str> {
    let cwd = canonical_path(cwd);
    if let Some(inside) = below(&cwd, project) {
        return if inside.starts_with(".roundup") {
            Err("inside roundup's own folder")
        } else {
            Ok(Some(inside.to_path_buf()))
        };
    }
    Ok(worktrees
        .iter()
        .filter(|root| root.as_path() != project)
        .find_map(|root| below(&cwd, root))
        .map(Path::to_path_buf))
}

/// Worktree folders the Project's Git still records but that no longer exist: the one place a
/// session's SDK cwd is gone yet its records may hold a later cwd inside the Project (U3523b).
fn removed_worktrees(project: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(project.join(".git/worktrees")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("gitdir")).ok())
        .filter_map(|g| Path::new(g.trim()).parent().map(canonical_path))
        .filter(|dir| !dir.exists())
        .collect()
}

/// The directories one saved session recorded, in order, and what else decides eligibility.
struct Records {
    cwds: Vec<PathBuf>,
    sidechain: bool,
    foreign_identity: bool,
}

fn read_records(
    path: &Path,
    stem: &str,
    limit: u64,
    deadline: Instant,
) -> Result<Records, RpcError> {
    let file = std::fs::File::open(path).map_err(|err| io_error(path, err))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file.take(limit));
    let mut out = Records {
        cwds: Vec::new(),
        sidechain: false,
        foreign_identity: false,
    };
    let mut line = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err(too_slow());
        }
        line.clear();
        let size = reader
            .by_ref()
            .take(MAX_RECORD + 1)
            .read_until(b'\n', &mut line)
            .map_err(|err| io_error(path, err))?;
        if size == 0 {
            return Ok(out);
        }
        if line.len() as u64 > MAX_RECORD {
            // A record this long carries a payload, not the few fields read here; skip its rest.
            while line.last() != Some(&b'\n') {
                line.clear();
                let more = reader
                    .by_ref()
                    .take(MAX_RECORD)
                    .read_until(b'\n', &mut line)
                    .map_err(|err| io_error(path, err))?;
                if more == 0 {
                    break;
                }
            }
            continue;
        }
        // Only a record naming a directory or a subagent matters; the rest is never parsed.
        let mentions = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        if !(mentions(b"\"cwd\"") || mentions(b"\"isSidechain\"") || mentions(b"\"sessionId\"")) {
            continue;
        }
        #[derive(Deserialize, Default)]
        #[serde(default, rename_all = "camelCase")]
        struct Record {
            cwd: Option<String>,
            session_id: Option<String>,
            is_sidechain: Option<bool>,
        }
        let Ok(record) = serde_json::from_slice::<Record>(&line) else {
            continue;
        };
        out.sidechain |= record.is_sidechain == Some(true);
        out.foreign_identity |= record.session_id.as_deref().is_some_and(|id| id != stem);
        if let Some(cwd) = record.cwd.filter(|cwd| !cwd.is_empty()) {
            let cwd = PathBuf::from(cwd);
            if !out.cwds.contains(&cwd) && out.cwds.len() < MAX_CWDS {
                out.cwds.push(cwd);
            }
        }
    }
}

impl Launcher {
    /// The bundled sidecar, found beside the running Daemon unless `ROUNDUP_SIDECAR_DIR` says.
    #[must_use]
    pub fn with_sidecar(mut self, dir: PathBuf) -> Self {
        self.sidecar = Some(Sidecar { dir });
        self
    }

    /// The Project's sessions active in `[now_ms - period_ms, now_ms]`: saved ones from the SDK,
    /// live ones from `claude agents --json`, merged on session id. `worktrees` are the Project's
    /// registered Worktree roots. A missing runtime or CLI is an error, never an empty list.
    pub async fn list_vendor(
        &self,
        project: &Path,
        worktrees: &[PathBuf],
        window: (i64, i64),
    ) -> Result<Listing, RpcError> {
        self.list_current(project, worktrees, window, true).await
    }

    pub(super) async fn list_current(
        &self,
        project: &Path,
        worktrees: &[PathBuf],
        window: (i64, i64),
        include_live: bool,
    ) -> Result<Listing, RpcError> {
        // One listing is active: a newer one drops this one, which reaps its child, so a late
        // result never arrives.
        let mut mine = 0;
        self.listings.send_modify(|count| {
            *count += 1;
            mine = *count;
        });
        let mut newer = self.listings.subscribe();
        tokio::select! {
            found = self.list_once(project, worktrees, window, include_live) => found,
            _ = newer.wait_for(|count| *count != mine) => Err(RpcError::conflict(
                "a newer listing replaced this one; Refresh to see its result",
            )),
        }
    }

    /// Commit rechecks saved membership without requiring the external live program to remain.
    pub(crate) async fn list_saved(
        &self,
        project: &Path,
        worktrees: &[PathBuf],
        window: (i64, i64),
    ) -> Result<Listing, RpcError> {
        self.list_once(project, worktrees, window, false).await
    }

    async fn list_once(
        &self,
        project: &Path,
        worktrees: &[PathBuf],
        window: (i64, i64),
        include_live: bool,
    ) -> Result<Listing, RpcError> {
        let (now_ms, period_ms) = window;
        let deadline = Instant::now() + BUDGET;
        let sidecar = self.sidecar.as_ref().ok_or_else(|| {
            RpcError::not_found(
                "roundup's bundled Node runtime was not found; reinstall roundup (or set ROUNDUP_SIDECAR_DIR)",
            )
        })?;
        let project = canonical_path(project);
        let mut roots = vec![project.clone()];
        roots.extend(
            worktrees
                .iter()
                .filter(|root| **root != project && !root.starts_with(project.join(".roundup")))
                .cloned(),
        );
        let mut live: HashMap<String, Live> = HashMap::new();
        if include_live {
            for root in &roots {
                for (id, row) in live_rows(&self.bin, root, deadline).await? {
                    live.entry(id).or_insert(row);
                }
            }
        }
        let mut running = sidecar.start(&self.conversation_dir, deadline).await?;
        let found = running
            .ask(&json!({
                "op": "list",
                "dirs": roots.iter().map(|root| root.to_string_lossy()).collect::<Vec<_>>(),
                "since": now_ms.saturating_sub(period_ms),
                // A running program is listed however long ago its file last changed.
                "include": live.keys().collect::<Vec<_>>(),
            }))
            .await?;
        let sdk = found.sdk.clone();
        let rows: Vec<(Row, bool)> = found
            .scoped
            .into_iter()
            .map(|row| (row, true))
            .chain(found.others.into_iter().map(|row| (row, false)))
            .collect();
        let removed = removed_worktrees(&project);
        let mut files = HashMap::new();
        let mut eligible = Vec::new();
        let mut failures = Vec::new();
        for (row, scoped) in rows {
            let mapped = row
                .cwd
                .as_deref()
                .map(Path::new)
                .map(|cwd| map_into_project(cwd, &project, &roots));
            let unrelated = !scoped
                && matches!(mapped, Some(Ok(None)))
                && row
                    .cwd
                    .as_deref()
                    .is_some_and(|cwd| !removed.contains(&canonical_path(Path::new(cwd))))
                && !live.contains_key(&row.session_id);
            if unrelated {
                continue;
            }
            match running
                .ask(&json!({"op":"resolve", "sessionId":row.session_id}))
                .await
            {
                Ok(found) => {
                    let path = found.path.ok_or_else(|| {
                        RpcError::internal("SDK returned no storage path; reinstall roundup")
                    })?;
                    files.insert(row.session_id.clone(), vec![path]);
                    eligible.push((row, scoped));
                }
                Err(error) => {
                    if !error
                        .message
                        .to_ascii_lowercase()
                        .contains("duplicate source identity")
                    {
                        return Err(error);
                    }
                    live.remove(&row.session_id);
                    failures.push(ImportExclusion {
                        source: row.session_id,
                        cause: if error
                            .message
                            .to_ascii_lowercase()
                            .contains("duplicate source identity")
                        {
                            ImportExclusionCause::DuplicateSource
                        } else {
                            ImportExclusionCause::SdkUnreadable
                        },
                        reason: error.message,
                        modified_ms: Some(row.last_modified),
                    });
                }
            }
        }
        let (mut listing, reads) = tokio::task::spawn_blocking({
            let project = project.clone();
            let roots = roots.clone();
            move || assemble(files, &project, &roots, eligible, live, now_ms, deadline)
        })
        .await
        .map_err(RpcError::internal)??;
        // A session the compatibility projection admitted must also be readable through the SDK.
        for source in reads {
            let read = running
                .ask(&json!({"op": "read", "sessionId": source}))
                .await?;
            if read.found == Some(false) {
                listing.candidates.retain(|c| c.source != source);
                listing.excluded.push(ImportExclusion {
                    source,
                    cause: ImportExclusionCause::SdkUnreadable,
                    reason: "the SDK cannot read this session".into(),
                    modified_ms: None,
                });
            }
        }
        listing.excluded.extend(failures);
        listing.notices = running.finish().await;
        listing.sdk = sdk;
        listing.excluded.sort_by(|a, b| a.source.cmp(&b.source));
        Ok(listing)
    }
}

/// Decide each SDK row against the Project. Returns the listing and the sources the compatibility
/// projection admitted, which the SDK is then asked to read.
fn assemble(
    files: HashMap<String, Vec<PathBuf>>,
    project: &Path,
    roots: &[PathBuf],
    rows: Vec<(Row, bool)>,
    mut live: HashMap<String, Live>,
    _now_ms: i64,
    deadline: Instant,
) -> Result<(Listing, Vec<String>), RpcError> {
    let removed_worktrees = removed_worktrees(project);
    let mut out = Listing::default();
    let mut admitted = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (row, scoped) in rows {
        let source = row.session_id.to_ascii_lowercase();
        if !seen.insert(source.clone()) || !is_uuid(&source) {
            continue;
        }
        let exclude = |out: &mut Listing, cause: ImportExclusionCause, reason: &str| {
            out.excluded.push(ImportExclusion {
                source: source.clone(),
                cause,
                reason: reason.into(),
                modified_ms: Some(row.last_modified),
            });
        };
        let paths = files.get(&source).map(Vec::as_slice).unwrap_or_default();
        let path = match paths {
            [path] => path,
            [] => {
                // A session the SDK read from elsewhere than local files cannot be retained.
                if scoped {
                    exclude(
                        &mut out,
                        ImportExclusionCause::RecordsMissing,
                        "saved records not found",
                    );
                }
                continue;
            }
            _ => {
                exclude(
                    &mut out,
                    ImportExclusionCause::DuplicateSource,
                    "duplicate source identity",
                );
                continue;
            }
        };
        let before = path.metadata().map_err(|err| io_error(path, err))?;
        let live_row = live.remove(&source);
        let map = |cwds: &mut dyn Iterator<Item = PathBuf>| {
            let mut internal = false;
            for cwd in cwds {
                match map_into_project(&cwd, project, roots) {
                    Ok(Some(relative)) => return (Some(relative), internal),
                    Ok(None) => {}
                    Err(_) => internal = true,
                }
            }
            (None, internal)
        };
        let live_cwd = live_row
            .iter()
            .filter_map(|l| l.cwd.as_deref())
            .map(PathBuf::from);
        // The SDK's own cwd decides a session its directory query found; only a session it
        // omitted, or whose first cwd maps nowhere, has its records read for a later cwd.
        let (mut relative, mut internal) =
            map(&mut row.cwd.iter().map(PathBuf::from).chain(live_cwd.clone()));
        let mut sidechain = false;
        let mut foreign_identity = false;
        let mut revision = source_revision(&before);
        // An unrelated Project's session whose cwd the SDK reported and which still exists is
        // decided without opening it; one with no cwd, or started in a since-deleted folder (a
        // removed Worktree, U3523b), is probed only at its start (U3523h).
        let placed = row.cwd.as_deref().is_some_and(|cwd| {
            Path::new(cwd).exists() || !removed_worktrees.contains(&canonical_path(Path::new(cwd)))
        }) || live_cwd.clone().next().is_some();
        if relative.is_none() && (scoped || !placed) {
            let limit = if scoped { u64::MAX } else { PROBE_BYTES };
            let records = read_records(path, &source, limit, deadline)?;
            let after = path.metadata().map_err(|err| io_error(path, err))?;
            if source_revision(&before) != source_revision(&after) {
                return Err(RpcError::conflict(format!(
                    "source changed while listing: {source}; Refresh to try again"
                )));
            }
            revision = source_revision(&after);
            sidechain = records.sidechain;
            foreign_identity = records.foreign_identity;
            (relative, internal) = map(&mut records.cwds.iter().cloned().chain(live_cwd));
        }
        let Some(relative) = relative else {
            if internal {
                exclude(
                    &mut out,
                    ImportExclusionCause::InsideRoundup,
                    "inside roundup's own folder",
                );
            }
            continue;
        };
        if sidechain {
            exclude(
                &mut out,
                ImportExclusionCause::SubagentRecord,
                "subagent record",
            );
            continue;
        }
        if foreign_identity {
            exclude(
                &mut out,
                ImportExclusionCause::ForeignIdentity,
                "identity does not match source",
            );
            continue;
        }
        if !scoped {
            admitted.push(source.clone());
        }
        let title = row
            .custom_title
            .filter(|t| !t.trim().is_empty())
            .or(row.summary.filter(|t| !t.trim().is_empty()))
            .unwrap_or_else(|| "Untitled conversation".into());
        out.candidates.push(Listed {
            source,
            title,
            cwd: relative,
            last_activity_ms: row.last_modified,
            revision,
            live: live_row,
        });
    }
    // A running program with no saved records yet cannot be imported; say so.
    for (source, _) in live {
        out.excluded.push(ImportExclusion {
            source,
            cause: ImportExclusionCause::LiveWithoutRecords,
            reason: "live session has no saved records yet".into(),
            modified_ms: None,
        });
    }
    out.candidates.sort_by(|a, b| {
        b.last_activity_ms
            .cmp(&a.last_activity_ms)
            .then_with(|| a.source.cmp(&b.source))
    });
    Ok((out, admitted))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::Sidecar;

    fn script(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[tokio::test]
    async fn rm9814j_a_sidecar_storage_refusal_is_not_not_accepted() {
        let dir = tempfile::tempdir().unwrap();
        script(
            dir.path(),
            "node",
            r#"read line; echo '{"sdk":"0.3.309","error":"SDK storage unavailable: Saved identity already exists"}'"#,
        );
        std::fs::write(dir.path().join("list.mjs"), "").unwrap();
        let sidecar = Sidecar {
            dir: dir.path().to_owned(),
        };
        let refused = sidecar
            .saved(dir.path(), "11111111-1111-1111-1111-111111111111")
            .await
            .unwrap_err();
        let claude = script(dir.path(), "claude", "exit 3");
        let unusable = super::live_rows(
            claude.to_str().unwrap(),
            dir.path(),
            tokio::time::Instant::now() + std::time::Duration::from_secs(10),
        )
        .await
        .unwrap_err();

        for error in [refused, unusable] {
            assert_eq!(error.code, rpc::code::CONFLICT, "{error:?}");
        }
    }

    #[tokio::test]
    async fn u3523f_a_sidecar_that_stops_early_reports_its_cause() {
        let dir = tempfile::tempdir().unwrap();
        let node = dir.path().join("node");
        std::fs::write(&node, "#!/bin/sh\necho 'SDK import failed' >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.path().join("list.mjs"), "").unwrap();
        let sidecar = Sidecar {
            dir: dir.path().to_owned(),
        };

        let err = sidecar
            .saved(dir.path(), "11111111-1111-1111-1111-111111111111")
            .await
            .unwrap_err();

        assert!(
            err.message.contains("stopped early") && err.message.contains("SDK import failed"),
            "{}",
            err.message
        );
    }
}
