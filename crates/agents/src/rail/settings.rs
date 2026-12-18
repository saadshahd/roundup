//! Stored Project configuration for Worktrees, MCP and Models.
use super::*;

pub(crate) fn merge_worktrees_in(
    path: &Path,
    on: Option<bool>,
    check: Option<String>,
) -> Result<(), StoreError> {
    let mut db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let current = tx
        .query_row(
            "SELECT worktrees_on, worktrees_check FROM settings WHERE id = 0",
            [],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?
        .unwrap_or((false, None));
    tx.execute(
        "INSERT INTO settings (id, worktrees_on, worktrees_check) VALUES (0, ?, ?)
             ON CONFLICT (id) DO UPDATE SET worktrees_on = excluded.worktrees_on,
                worktrees_check = excluded.worktrees_check",
        params![on.unwrap_or(current.0), check.or(current.1)],
    )?;
    tx.commit()?;
    Ok(())
}

impl Rail {
    pub fn save_conversation_yolo(&mut self, id: AgentId, yolo: bool) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE nodes SET conversation_yolo = ? WHERE id = ?",
            params![yolo, id.get()],
        )?;
        Ok(())
    }

    pub fn conversation_yolo(&self, id: AgentId) -> Result<bool, StoreError> {
        self.db
            .query_row(
                "SELECT conversation_yolo FROM nodes WHERE id = ?",
                [id.get()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::not_found(GONE_AGENT))
    }

    /// The Project's `worktrees` setting; `{on: false, check: null}` for a Project that never
    /// had it set (G1).
    pub fn get_worktrees(&self) -> Result<Worktrees, StoreError> {
        Ok(self
            .db
            .query_row(
                "SELECT worktrees_on, worktrees_check FROM settings WHERE id = 0",
                [],
                |row| {
                    Ok(Worktrees {
                        on: row.get(0)?,
                        check: row.get(1)?,
                    })
                },
            )
            .optional()?)
        .map(|found| {
            found.unwrap_or(Worktrees {
                on: false,
                check: None,
            })
        })
    }

    pub fn set_worktrees(&mut self, worktrees: &Worktrees) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO settings (id, worktrees_on, worktrees_check) VALUES (0, ?, ?)
                 ON CONFLICT (id) DO UPDATE SET worktrees_on = excluded.worktrees_on,
                    worktrees_check = excluded.worktrees_check",
            params![worktrees.on, worktrees.check],
        )?;
        Ok(())
    }

    /// M2219: the Project's `mcp` setting; `{on: true}` for a Project that never set it.
    pub fn get_mcp(&self) -> Result<Mcp, StoreError> {
        Ok(self
            .db
            .query_row("SELECT mcp_on FROM settings WHERE id = 0", [], |row| {
                Ok(Mcp { on: row.get(0)? })
            })
            .optional()?)
        .map(|found| found.unwrap_or(Mcp { on: true }))
    }

    pub fn set_mcp(&mut self, mcp: &Mcp) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO settings (id, mcp_on) VALUES (0, ?)
                 ON CONFLICT (id) DO UPDATE SET mcp_on = excluded.mcp_on",
            params![mcp.on],
        )?;
        Ok(())
    }

    /// HU9: whether the Extension in folder `dir` is on in this Project; off until turned on.
    pub fn get_extension_on(&self, dir: &str) -> Result<bool, StoreError> {
        Ok(self
            .db
            .query_row("SELECT on_ FROM extension_on WHERE dir = ?", [dir], |row| {
                row.get(0)
            })
            .optional()?
            .unwrap_or(false))
    }

    pub fn set_extension_on(&mut self, dir: &str, on: bool) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO extension_on (dir, on_) VALUES (?, ?)
                 ON CONFLICT (dir) DO UPDATE SET on_ = excluded.on_",
            params![dir, on],
        )?;
        Ok(())
    }

    /// HU9: the values this Project set for the Extension in folder `dir`, by setting name.
    pub fn get_extension_settings(
        &self,
        dir: &str,
    ) -> Result<std::collections::BTreeMap<String, serde_json::Value>, StoreError> {
        let mut query = self
            .db
            .prepare("SELECT name, value FROM extension_setting WHERE dir = ?")?;
        let rows = query.query_map([dir], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut values = std::collections::BTreeMap::new();
        for row in rows {
            let (name, text) = row?;
            values.insert(name, serde_json::from_str(&text)?);
        }
        Ok(values)
    }

    pub fn set_extension_setting(
        &mut self,
        dir: &str,
        name: &str,
        value: &serde_json::Value,
    ) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO extension_setting (dir, name, value) VALUES (?, ?, ?)
                 ON CONFLICT (dir, name) DO UPDATE SET value = excluded.value",
            params![dir, name, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    /// MC30: the Machine the Project's folder is on; `None` is this Mac.
    pub fn get_machine(&self) -> Result<Option<String>, StoreError> {
        Ok(self
            .db
            .query_row("SELECT machine FROM settings WHERE id = 0", [], |row| {
                row.get(0)
            })
            .optional()?
            .flatten())
    }

    pub fn set_machine(&mut self, machine: Option<&str>) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO settings (id, machine) VALUES (0, ?)
                 ON CONFLICT (id) DO UPDATE SET machine = excluded.machine",
            params![machine],
        )?;
        Ok(())
    }

    /// G2542: the Project's prepared-directory configuration; empty for a Project that never set it.
    pub fn get_prepared(&self) -> Result<Prepared, StoreError> {
        let (readiness, timeout_ms, setup) = self
            .db
            .query_row(
                "SELECT readiness, timeout_ms, setup FROM prepared_config WHERE id = 0",
                [],
                |row| Ok((row.get(0)?, row.get::<_, Option<i64>>(1)?, row.get(2)?)),
            )
            .optional()?
            .unwrap_or((None, None, None));
        let mut query = self
            .db
            .prepare("SELECT path FROM prepared_dirs ORDER BY ord")?;
        let enrolled = query
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(Prepared {
            enrolled,
            readiness,
            timeout_ms: timeout_ms.and_then(|ms| u64::try_from(ms).ok()),
            setup,
        })
    }

    /// Replace the configuration in one transaction; a directory kept keeps its unavailable mark.
    pub fn set_prepared(&mut self, prepared: &Prepared) -> Result<(), StoreError> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO prepared_config (id, readiness, timeout_ms, setup) VALUES (0, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET readiness = excluded.readiness,
                timeout_ms = excluded.timeout_ms, setup = excluded.setup",
            params![
                prepared.readiness,
                prepared
                    .timeout_ms
                    .map(|ms| i64::try_from(ms).unwrap_or(i64::MAX)),
                prepared.setup
            ],
        )?;
        tx.execute("DELETE FROM prepared_dirs WHERE ord < 0 OR path NOT IN (SELECT value FROM json_each(?))", [serde_json::to_string(&prepared.enrolled)?])?;
        for (ord, path) in prepared.enrolled.iter().enumerate() {
            tx.execute(
                "INSERT INTO prepared_dirs (path, ord) VALUES (?, ?)
                 ON CONFLICT (path) DO UPDATE SET ord = excluded.ord",
                params![path, i64::try_from(ord).unwrap_or(i64::MAX)],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Why an enrolled directory is unavailable, or `None` when it is not.
    pub fn prepared_unavailable(&self, path: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .db
            .query_row(
                "SELECT unavailable FROM prepared_dirs WHERE path = ?",
                [path],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_prepared_unavailable(
        &mut self,
        path: &str,
        reason: Option<&str>,
    ) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE prepared_dirs SET unavailable = ? WHERE path = ?",
            params![reason, path],
        )?;
        Ok(())
    }

    /// The node that holds `path` as its Worktree, whatever its state.
    pub fn worktree_owner_of(&self, path: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .db
            .query_row(
                "SELECT id FROM nodes WHERE worktree_path = ?",
                [path],
                |row| row.get::<_, i64>(0).map(|id| id.to_string()),
            )
            .optional()?)
    }

    /// G2542c: persist `plan` for `id` only if no node holds its directory and the directory is
    /// available, in one statement, so two starts never both win. `false` when taken.
    pub fn reserve_prepared(
        &mut self,
        id: AgentId,
        plan: &crate::worktree::Provision,
    ) -> Result<bool, StoreError> {
        self.closed_recovery_ready(Some(id))?;
        let path = plan.worktree.path.to_string_lossy();
        let changed = self
            .db
            .execute(
                "UPDATE nodes SET worktree_state='provisioning', worktree_path=?1, worktree_branch=?2,
                    worktree_base=?3, worktree_owner=?4, worktree_commit=?5,
                    worktree_location=NULL
                 WHERE id=?6
                   AND NOT EXISTS (SELECT 1 FROM nodes WHERE worktree_path = ?1)
                   AND EXISTS (SELECT 1 FROM prepared_dirs WHERE path = ?1 AND unavailable IS NULL)",
                params![
                    path,
                    plan.worktree.branch,
                    plan.worktree.base,
                    plan.owner,
                    plan.commit,
                    id.get()
                ],
            )
            ?;
        Ok(changed == 1)
    }

    /// A36: the Models and Efforts set per Role, one entry for each of `roles` in order (`None`s
    /// for one never set), and the Models a Door may use.
    pub fn get_models(&self, roles: &[&str]) -> Result<ProjectModels, StoreError> {
        let mut set = self
            .db
            .prepare("SELECT role, engine, model, effort FROM role_models")?;
        let set: Vec<RoleModels> = set
            .query_map([], |row| {
                Ok(RoleModels {
                    role: row.get(0)?,
                    engine: row.get(1)?,
                    model: row.get(2)?,
                    effort: row.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let roles = roles
            .iter()
            .map(|role| {
                set.iter()
                    .find(|found| found.role == *role)
                    .cloned()
                    .unwrap_or_else(|| RoleModels {
                        role: (*role).to_owned(),
                        engine: None,
                        model: None,
                        effort: None,
                    })
            })
            .collect();
        Ok(ProjectModels { roles })
    }

    /// A36: replace the Project's Models whole.
    pub fn set_models(&mut self, models: &ProjectModels) -> Result<(), StoreError> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM role_models", [])?;
        for role in &models.roles {
            tx.execute(
                "INSERT INTO role_models (role, engine, model, effort) VALUES (?, ?, ?, ?)",
                params![role.role, role.engine, role.model, role.effort],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// A36, U3802: store the Engine, Model and Effort node `id` runs on.
    pub fn set_pair(
        &mut self,
        id: AgentId,
        engine: Option<&str>,
        model: Option<&str>,
        effort: Option<&str>,
        route_reason: Option<&str>,
    ) -> Result<(), StoreError> {
        let changed = self.db.execute(
            "UPDATE nodes SET engine = ?, model = ?, effort = ?, route_reason = ? WHERE id = ?",
            params![engine, model, effort, route_reason, id.get()],
        )?;
        if changed == 0 {
            return Err(StoreError::not_found(GONE_AGENT));
        }
        Ok(())
    }
}
