use super::*;

pub(crate) struct Keeper {
    pub(crate) workstream: String,
    pub(crate) agent: String,
    pub(crate) name: String,
}

pub(crate) struct Written<'a> {
    pub(crate) repo: &'a str,
    pub(crate) checkout: &'a str,
    pub(crate) path: &'a str,
    pub(crate) before: Option<&'a str>,
    pub(crate) after: Option<&'a str>,
    pub(crate) too_large: bool,
}

impl Rail {
    pub(crate) fn changes_keeper(&self, id: AgentId) -> Option<Keeper> {
        let (workstream, name, mode): (Option<i64>, String, bool) = self
            .db
            .query_row(
                "WITH RECURSIVE up(id,kind,parent,mode,depth) AS (
                    SELECT id,kind,parent,kind='agent' AND opening_prompt IS NOT NULL,0 FROM nodes WHERE id=?1
                    UNION ALL
                    SELECT n.id,n.kind,n.parent,n.kind='agent' AND n.opening_prompt IS NOT NULL,u.depth+1
                    FROM nodes n JOIN up u ON n.id=u.parent)
                 SELECT (SELECT id FROM up WHERE kind='workstream' ORDER BY depth LIMIT 1),
                        (SELECT name FROM nodes WHERE id=?1),
                        COALESCE((SELECT MAX(mode) FROM up),0)",
                [id.get()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()??;
        (!mode).then_some(())?;
        Some(Keeper {
            workstream: workstream?.to_string(),
            agent: id.get().to_string(),
            name,
        })
    }

    pub(crate) fn note_change(
        &self,
        keeper: &Keeper,
        written: &Written<'_>,
    ) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO workstream_changes
                (workstream_id,agent_id,agent_name,repo,path,before_blob,pending_blob,pending,too_large,checkout,first_seq)
             VALUES (?1,?2,?3,?4,?5,?6,?7,1,?8,?9,(SELECT MAX(COALESCE(MAX(first_seq),0),COALESCE(MAX(last_seq),0))+1 FROM workstream_changes))
             ON CONFLICT(workstream_id,agent_id,repo,path,checkout) DO UPDATE SET
                agent_name=excluded.agent_name,
                pending_blob=excluded.pending_blob,
                pending=1,
                too_large=excluded.too_large OR too_large",
            params![
                keeper.workstream,
                keeper.agent,
                keeper.name,
                written.repo,
                written.path,
                written.before,
                written.after,
                written.too_large,
                written.checkout,
            ],
        )?;
        Ok(())
    }
}

pub(crate) struct Part {
    pub(crate) checkout: String,
    pub(crate) agents: Vec<String>,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
    pub(crate) added: Option<i64>,
    pub(crate) removed: Option<i64>,
}

pub(crate) struct RecordFile {
    pub(crate) repo: String,
    pub(crate) path: String,
    pub(crate) too_large: bool,
    pub(crate) parts: Vec<Part>,
}

pub(crate) fn record_groups(files: Vec<RecordFile>) -> Vec<contracts::agent::OwnedGroup> {
    use contracts::agent::{ChangePart, ChangedFile, ChangedStatus, LineCounts, OwnedGroup};
    let mut groups: Vec<OwnedGroup> = Vec::new();
    for file in files {
        let parts: Vec<ChangePart> = file
            .parts
            .iter()
            .map(|part| ChangePart {
                checkout: part.checkout.clone(),
                agents: part.agents.clone(),
                before: part.before.clone(),
                after: part.after.clone(),
                counts: part
                    .added
                    .zip(part.removed)
                    .filter(|_| !file.too_large)
                    .map(|(added, removed)| LineCounts {
                        added: u32::try_from(added).unwrap_or(0),
                        removed: u32::try_from(removed).unwrap_or(0),
                    }),
            })
            .collect();
        let status = if parts.iter().all(|part| part.before.is_none()) {
            ChangedStatus::Added
        } else if parts.iter().all(|part| part.after.is_none()) {
            ChangedStatus::Deleted
        } else {
            ChangedStatus::Modified
        };
        let counts = match parts.as_slice() {
            [only] => only.counts,
            _ => None,
        };
        let changed = ChangedFile {
            path: file.path,
            status,
            line: None,
            counts,
            blob: parts.iter().find_map(|part| part.after.clone()),
            from: None,
            landed: false,
            parts,
        };
        match groups.last_mut().filter(|group| group.repo == file.repo) {
            Some(group) => group.files.push(changed),
            None => groups.push(OwnedGroup {
                repo: file.repo,
                checkout: String::new(),
                branch: String::new(),
                base: String::new(),
                base_commit: String::new(),
                files: vec![changed],
            }),
        }
    }
    groups
}

pub(crate) struct Uncounted {
    pub(crate) workstream: String,
    pub(crate) agent: String,
    pub(crate) repo: String,
    pub(crate) path: String,
    pub(crate) checkout: String,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
}

const NEXT: &str =
    "(SELECT MAX(COALESCE(MAX(first_seq),0),COALESCE(MAX(last_seq),0))+1 FROM workstream_changes)";

impl Rail {
    pub(crate) fn hand_off(&self, agents: &[String]) -> rusqlite::Result<usize> {
        self.db.execute(
            &format!(
                "UPDATE workstream_changes SET after_blob=pending_blob,pending=0,handed=1,
                    added=NULL,removed=NULL,last_seq={NEXT}
                 WHERE pending=1 AND agent_id IN (SELECT value FROM json_each(?1))"
            ),
            [serde_json::to_string(agents).unwrap_or_default()],
        )
    }

    pub(crate) fn hand_off_below(&self, id: AgentId) -> rusqlite::Result<usize> {
        let below: Vec<String> = {
            let mut query = self.db.prepare(
                "WITH RECURSIVE down(id) AS (SELECT id FROM nodes WHERE id=?1
                    UNION SELECT n.id FROM nodes n JOIN down d ON n.parent=d.id)
                 SELECT CAST(id AS TEXT) FROM down",
            )?;
            query
                .query_map([id.get()], |row| row.get(0))?
                .collect::<Result<_, _>>()?
        };
        self.hand_off(&below)
    }

    pub(crate) fn hand_off_pending(&self) -> rusqlite::Result<usize> {
        self.db.execute(
            &format!(
                "UPDATE workstream_changes SET after_blob=pending_blob,pending=0,handed=1,
                    added=NULL,removed=NULL,last_seq={NEXT}
                 WHERE pending=1"
            ),
            [],
        )
    }

    pub(crate) fn claim_fill(&self) -> rusqlite::Result<bool> {
        Ok(self.db.execute(
            "INSERT OR IGNORE INTO workstream_changes_filled(done) VALUES (1)",
            [],
        )? == 1)
    }

    pub(crate) fn kept_fact(&self, id: AgentId) -> rusqlite::Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT facts FROM nodes WHERE id=?", [id.get()], |r| {
                r.get(0)
            })
            .optional()?
            .flatten())
    }

    pub(crate) fn note_earlier(
        &self,
        keeper: &Keeper,
        written: &Written<'_>,
    ) -> rusqlite::Result<()> {
        self.db.execute(
            &format!(
                "INSERT OR IGNORE INTO workstream_changes
                    (workstream_id,agent_id,agent_name,repo,path,before_blob,after_blob,pending_blob,pending,too_large,checkout,handed,first_seq,last_seq)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?7,0,?8,?9,1,{NEXT},{NEXT})"
            ),
            params![
                keeper.workstream,
                keeper.agent,
                keeper.name,
                written.repo,
                written.path,
                written.before,
                written.after,
                written.too_large,
                written.checkout,
            ],
        )?;
        Ok(())
    }

    pub(crate) fn uncounted(&self) -> rusqlite::Result<Vec<Uncounted>> {
        let mut query = self.db.prepare(
            "SELECT workstream_id,agent_id,repo,path,before_blob,after_blob,checkout FROM workstream_changes
             WHERE handed=1 AND added IS NULL AND before_blob IS NOT after_blob",
        )?;
        query
            .query_map([], |r| {
                Ok(Uncounted {
                    workstream: r.get(0)?,
                    agent: r.get(1)?,
                    repo: r.get(2)?,
                    path: r.get(3)?,
                    before: r.get(4)?,
                    after: r.get(5)?,
                    checkout: r.get(6)?,
                })
            })?
            .collect()
    }

    pub(crate) fn set_counts(
        &self,
        of: &Uncounted,
        added: i64,
        removed: i64,
    ) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE workstream_changes SET added=?5,removed=?6
             WHERE workstream_id=?1 AND agent_id=?2 AND repo=?3 AND path=?4 AND checkout=?7 AND handed=1",
            params![of.workstream, of.agent, of.repo, of.path, added, removed, of.checkout],
        )?;
        Ok(())
    }

    pub(crate) fn kept_blobs(
        &self,
        workstream: &str,
    ) -> rusqlite::Result<Vec<(String, Vec<String>)>> {
        let mut query = self.db.prepare(
            "SELECT repo,before_blob,after_blob,pending_blob FROM workstream_changes WHERE workstream_id=?1",
        )?;
        let rows: Vec<(String, [Option<String>; 3])> = query
            .query_map([workstream], |r| {
                Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?]))
            })?
            .collect::<Result<_, _>>()?;
        let mut kept: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (repo, blobs) in rows {
            kept.entry(repo)
                .or_default()
                .extend(blobs.into_iter().flatten());
        }
        Ok(kept.into_iter().collect())
    }

    pub(crate) fn changes_record(&self, workstream: &str) -> rusqlite::Result<Vec<RecordFile>> {
        type Row = (
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            bool,
            Option<i64>,
            Option<i64>,
            i64,
            i64,
        );
        let mut query = self.db.prepare(
            "SELECT repo,path,checkout,agent_name,before_blob,after_blob,too_large,added,removed,first_seq,last_seq
             FROM workstream_changes WHERE workstream_id=?1 AND handed=1 ORDER BY repo,path,checkout,first_seq",
        )?;
        let rows: Vec<Row> = query
            .query_map([workstream], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        let mut files: Vec<RecordFile> = Vec::new();
        let mut at = 0;
        while at < rows.len() {
            let (repo, path) = (&rows[at].0, &rows[at].1);
            let end = rows[at..]
                .iter()
                .position(|r| (&r.0, &r.1) != (repo, path))
                .map_or(rows.len(), |n| at + n);
            let mut file = RecordFile {
                repo: repo.clone(),
                path: path.clone(),
                too_large: rows[at..end].iter().any(|r| r.6),
                parts: Vec::new(),
            };
            let mut from = at;
            while from < end {
                let checkout = &rows[from].2;
                let stop = rows[from..end]
                    .iter()
                    .position(|r| &r.2 != checkout)
                    .map_or(end, |n| from + n);
                let group = &rows[from..stop];
                let earliest = group.iter().min_by_key(|r| r.9).map(|r| r.4.clone());
                let latest = group.iter().max_by_key(|r| r.10).map(|r| r.5.clone());
                let (before, after) = (earliest.flatten(), latest.flatten());
                if before != after {
                    let mut agents: Vec<String> = Vec::new();
                    for r in group {
                        if !agents.contains(&r.3) {
                            agents.push(r.3.clone());
                        }
                    }
                    let single = group.len() == 1;
                    file.parts.push(Part {
                        checkout: checkout.clone(),
                        agents,
                        before,
                        after,
                        added: single.then_some(group[0].7).flatten(),
                        removed: single.then_some(group[0].8).flatten(),
                    });
                }
                from = stop;
            }
            if !file.parts.is_empty() {
                files.push(file);
            }
            at = end;
        }
        Ok(files)
    }
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
