use super::*;

impl Rail {
    pub(crate) fn write_ahead_log(&self) -> Option<std::path::PathBuf> {
        let path = self.db.path().filter(|path| !path.is_empty())?;
        Some(format!("{path}-wal").into())
    }

    pub(crate) fn open_reader(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        #[cfg(feature = "test-support")]
        storage::observe(&db);
        Ok(Self {
            db,
            tree_capacity: Default::default(),
            pr_needs: Default::default(),
            former_names: Default::default(),
        })
    }

    pub(crate) fn follow(&mut self, writer: &Self) {
        self.pr_needs.clone_from(&writer.pr_needs);
    }

    pub(crate) fn begin_read(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        let read = self.db.unchecked_transaction()?;
        read.query_row("SELECT EXISTS(SELECT 1 FROM nodes)", [], |_| Ok(()))?;
        Ok(read)
    }
}
