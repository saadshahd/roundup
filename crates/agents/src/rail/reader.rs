//! The read-only Rail a view is built from, so that building takes no Rail lock.
use super::*;

impl Rail {
    /// A second connection to the Rail's file that only reads, so a reader needs no Rail lock.
    pub(crate) fn open_reader(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Ok(Self {
            db,
            tree_capacity: Default::default(),
            pr_needs: Default::default(),
            former_names: Default::default(),
        })
    }

    /// Takes from `writer` what a view shows that the file does not hold.
    pub(crate) fn follow(&mut self, writer: &Self) {
        self.pr_needs.clone_from(&writer.pr_needs);
    }

    /// One snapshot for every read until the returned value drops.
    pub(crate) fn begin_read(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        let read = self.db.unchecked_transaction()?;
        // The first read, not BEGIN, takes the snapshot.
        read.query_row("SELECT EXISTS(SELECT 1 FROM nodes)", [], |_| Ok(()))?;
        Ok(read)
    }
}
