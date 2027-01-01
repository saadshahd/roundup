use super::*;

pub(crate) struct Keeper {
    pub(crate) workstream: String,
    pub(crate) agent: String,
    pub(crate) name: String,
}

pub(crate) struct Written<'a> {
    pub(crate) repo: &'a str,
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
                (workstream_id,agent_id,agent_name,repo,path,before_blob,pending_blob,pending,too_large)
             VALUES (?1,?2,?3,?4,?5,?6,?7,1,?8)
             ON CONFLICT(workstream_id,agent_id,repo,path) DO UPDATE SET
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
            ],
        )?;
        Ok(())
    }
}
