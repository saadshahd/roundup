use std::ffi::OsString;
use std::path::{Path, PathBuf};

use contracts::ci::CiPayload;
use rpc::RpcError;
use rusqlite::{Connection, TransactionBehavior, params};

use crate::github;
use crate::github_channel::git;

pub(crate) const WORKFLOW: &str = "roundup-ci.yml";

const ATTEMPTS: i64 = 3;

static SENDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub struct RepoView {
    pub public: bool,
    pub name: String,
}

pub struct Sender {
    db: parking_lot::Mutex<Connection>,
    dir: PathBuf,
    gh: OsString,
}

pub fn mint_run_key() -> Result<String, RpcError> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(RpcError::internal)?;
    Ok(format!("r{}", hex::encode(bytes)))
}

pub(crate) fn note_run(db: &Connection, run_key: &str, run_id: &str) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE ci_run SET run_id = ?2 WHERE run_key = ?1 AND run_id IS NULL",
        params![run_key, run_id],
    )
    .map(drop)
}

fn internal(err: impl std::fmt::Display) -> RpcError {
    RpcError::internal(err)
}

impl Sender {
    pub fn open(data: &Path, dir: PathBuf, gh: OsString) -> Result<Self, RpcError> {
        Ok(Self {
            db: parking_lot::Mutex::new(storage::connect(data).map_err(internal)?),
            dir,
            gh,
        })
    }

    pub async fn repo_view(&self) -> Result<RepoView, RpcError> {
        let out = github::run_paused(
            &self.gh,
            &self.dir,
            &["repo", "view", "--json", "visibility,nameWithOwner"],
            None,
        )
        .await?;
        let seen: serde_json::Value = serde_json::from_str(&out)
            .map_err(|_| RpcError::internal("gh printed a repo view that is not JSON"))?;
        let text = |key: &str| seen.get(key).and_then(serde_json::Value::as_str);
        Ok(RepoView {
            public: text("visibility").is_none_or(|v| {
                !v.eq_ignore_ascii_case("private") && !v.eq_ignore_ascii_case("internal")
            }),
            name: text("nameWithOwner").unwrap_or_default().to_owned(),
        })
    }

    pub fn note_repo(&self, run_key: &str, repo: &str) -> Result<(), RpcError> {
        self.db
            .lock()
            .execute(
                "UPDATE ci_run SET repo = ?2 WHERE run_key = ?1",
                params![run_key, repo],
            )
            .map(drop)
            .map_err(internal)
    }

    pub fn runs_of(&self, todo: u32, step: &str) -> Result<u32, RpcError> {
        let n: i64 = self
            .db
            .lock()
            .query_row(
                "SELECT count(*) FROM ci_run WHERE todo = ?1 AND step = ?2",
                params![todo, step],
                |row| row.get(0),
            )
            .map_err(internal)?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    pub fn owe_start(&self, payload: &CiPayload) -> Result<(), RpcError> {
        let text = serde_json::to_string(payload).map_err(internal)?;
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(internal)?;
        tx.execute(
            "INSERT INTO ci_run(run_key, hold, todo, step, branch) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                payload.run_key,
                payload.hold,
                payload.todo.id,
                payload.step,
                payload.branch
            ],
        )
        .map_err(internal)?;
        tx.execute(
            "INSERT INTO ci_owed(kind, hold, run_key, payload) VALUES ('start', ?1, ?2, ?3)",
            params![payload.hold, payload.run_key, text],
        )
        .map_err(internal)?;
        tx.commit().map_err(internal)
    }

    pub fn owe_stop_of_todo(&self, todo: u32) -> Result<usize, RpcError> {
        self.owe_stop("todo = ?1", i64::from(todo))
    }

    pub fn owe_stop_of_hold(&self, hold: &str) -> Result<usize, RpcError> {
        self.owe_stop("hold = ?1", hold.to_owned())
    }

    fn owe_stop(&self, filter: &str, key: impl rusqlite::ToSql) -> Result<usize, RpcError> {
        let mut db = self.db.lock();
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(internal)?;
        let holds: Vec<String> = tx
            .prepare(&format!(
                "SELECT DISTINCT hold FROM ci_run WHERE stopped = 0 AND {filter}"
            ))
            .and_then(|mut stmt| {
                stmt.query_map([&key as &dyn rusqlite::ToSql], |row| row.get(0))?
                    .collect()
            })
            .map_err(internal)?;
        for hold in &holds {
            tx.execute(
                "INSERT INTO ci_owed(kind, hold) VALUES ('stop', ?1)",
                [hold],
            )
            .map_err(internal)?;
            tx.execute("UPDATE ci_run SET stopped = 1 WHERE hold = ?1", [hold])
                .map_err(internal)?;
        }
        tx.commit().map_err(internal)?;
        Ok(holds.len())
    }

    pub async fn send_owed(&self) -> Result<(), RpcError> {
        let _one = SENDING.lock().await;
        let owed: Vec<(i64, String, String, String, String, bool)> = {
            let db = self.db.lock();
            db.prepare("SELECT id, kind, hold, run_key, payload, pushed FROM ci_owed ORDER BY id")
                .and_then(|mut stmt| {
                    stmt.query_map([], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get::<_, i64>(5)? != 0,
                        ))
                    })?
                    .collect()
                })
                .map_err(internal)?
        };
        let mut failed = None;
        for (id, kind, hold, run_key, payload, pushed) in owed {
            let sent = if kind == "start" {
                self.send_start(id, &run_key, &payload, pushed).await
            } else {
                self.send_stop(id, &hold, pushed).await
            };
            match sent {
                Ok(()) => {
                    self.db
                        .lock()
                        .execute("DELETE FROM ci_owed WHERE id = ?1", [id])
                        .map_err(internal)?;
                }
                Err(err) => {
                    self.db
                        .lock()
                        .execute(
                            "UPDATE ci_owed SET attempts = attempts + 1 WHERE id = ?1",
                            [id],
                        )
                        .map_err(internal)?;
                    self.db
                        .lock()
                        .execute(
                            "DELETE FROM ci_owed WHERE id = ?1 AND attempts >= ?2",
                            params![id, ATTEMPTS],
                        )
                        .map_err(internal)?;
                    failed.get_or_insert(err);
                }
            }
        }
        failed.map_or(Ok(()), Err)
    }

    fn mark_pushed(&self, id: i64) -> Result<(), RpcError> {
        self.db
            .lock()
            .execute("UPDATE ci_owed SET pushed = 1 WHERE id = ?1", [id])
            .map(drop)
            .map_err(internal)
    }

    async fn send_start(
        &self,
        id: i64,
        run_key: &str,
        payload: &str,
        pushed: bool,
    ) -> Result<(), RpcError> {
        let runs = format!("refs/roundup/runs/{run_key}/*");
        let started = git(&self.dir, &["ls-remote", "origin", &runs], None).await?;
        if !started.trim().is_empty() {
            return Ok(());
        }
        if !pushed {
            let blob = git(&self.dir, &["hash-object", "-w", "--stdin"], Some(payload)).await?;
            let tree = git(
                &self.dir,
                &["mktree"],
                Some(&format!("100644 blob {}\tpayload.json\n", blob.trim())),
            )
            .await?;
            let commit = self.commit(tree.trim()).await?;
            git(
                &self.dir,
                &[
                    "push",
                    "--quiet",
                    "--force",
                    "origin",
                    &format!("{commit}:refs/roundup/inbox/{run_key}"),
                ],
                None,
            )
            .await?;
            self.mark_pushed(id)?;
        }
        github::run(
            &self.gh,
            &self.dir,
            &["workflow", "run", WORKFLOW, "-f", &format!("run={run_key}")],
            None,
        )
        .await
        .map(drop)
    }

    async fn send_stop(&self, id: i64, hold: &str, pushed: bool) -> Result<(), RpcError> {
        if !pushed {
            let tree = git(&self.dir, &["mktree"], Some("")).await?;
            let commit = self.commit(tree.trim()).await?;
            git(
                &self.dir,
                &[
                    "push",
                    "--quiet",
                    "--force",
                    "origin",
                    &format!("{commit}:refs/roundup/stop/{hold}"),
                ],
                None,
            )
            .await?;
            self.mark_pushed(id)?;
        }
        let runs: Vec<String> = {
            let db = self.db.lock();
            db.prepare("SELECT DISTINCT run_id FROM ci_run WHERE hold = ?1 AND run_id IS NOT NULL")
                .and_then(|mut stmt| stmt.query_map([hold], |row| row.get(0))?.collect())
                .map_err(internal)?
        };
        for run in runs {
            github::run(&self.gh, &self.dir, &["run", "cancel", &run], None).await?;
        }
        Ok(())
    }

    async fn commit(&self, tree: &str) -> Result<String, RpcError> {
        commit_tree(&self.dir, tree).await
    }
}

pub(crate) async fn commit_tree(dir: &Path, tree: &str) -> Result<String, RpcError> {
    git(
        dir,
        &[
            "-c",
            "user.name=roundup",
            "-c",
            "user.email=roundup@localhost",
            "commit-tree",
            tree,
            "-m",
            "ci",
        ],
        None,
    )
    .await
    .map(|sha| sha.trim().to_owned())
}
