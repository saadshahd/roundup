use super::*;

impl Terminals {
    pub fn snapshot(&self, id: &str) -> Result<Snapshot, RpcError> {
        Ok(self.snapshot_in(id)?)
    }

    fn snapshot_in(&self, id: &str) -> Result<Snapshot, Error> {
        let screen = self.screen(id)?;
        let mut state = screen.locked("terminal screen lock")?;
        if !state.snapshot_available {
            return Err(Error::conflict(format!(
                "terminal {id} screen is too large to snapshot"
            )));
        }
        let after = Self::settled_after(&state)?;
        let parser = state
            .ensure_parser()
            .ok_or_else(|| Error::internal("terminal screen parser stopped"))?;
        let (rows, cols) = parser.size();
        let data = parser.formatted_snapshot()?;
        let pictures = self.pictures_in(id, &state)?;
        Ok(Snapshot {
            cols,
            rows,
            after,
            data: STANDARD.encode(data),
            pictures,
        })
    }

    fn pictures_in(
        &self,
        id: &str,
        state: &ScreenState,
    ) -> Result<Option<BTreeMap<String, String>>, Error> {
        let unpublished = state.unpublished.locked("terminal picture lock")?;
        let log = state.log.locked("terminal log lock")?;
        let live = pictures::referenced(&log.raw(log.start())?);
        let number = parse_terminal_number(id)?;
        let mut keep: Vec<_> = live.values().cloned().collect();
        keep.extend(unpublished.iter().cloned());
        keep.extend(state.picture_files());
        pictures::sweep(&self.shared.pictures.join(number.to_string()), &keep);
        drop(unpublished);
        Ok((!live.is_empty()).then(|| {
            live.into_iter()
                .map(|(id, path)| (id, path.to_string_lossy().into_owned()))
                .collect()
        }))
    }

    pub(super) fn remove_pictures(&self, number: u64) {
        let _ = std::fs::remove_dir_all(self.shared.pictures.join(number.to_string()));
    }
}
