use contracts::extension::Capability;
use serde_json::Value;

use super::{Host, manifest};

impl Host {
    pub(crate) fn grant_for_ci(
        &self,
        dir: &std::path::Path,
        grants: &[Capability],
    ) -> Result<(), String> {
        let (_, manifest) = manifest::read(dir)?;
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        if manifest.uses.iter().all(|asked| grants.contains(asked)) {
            self.approvals
                .record(&name, &manifest.name, &manifest.uses)
                .map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    pub(crate) async fn run_for_ci(
        &self,
        dir: &str,
        name: &str,
        args: Value,
    ) -> Option<Result<(), String>> {
        let child = self.state.lock().loaded.get(dir)?.live.clone()?;
        Some(match child.run(name, args, self.timeout).await {
            Some(Ok(ran)) => ran.failure.map_or(Ok(()), Err),
            Some(Err(())) => Err("no answer in time".into()),
            None => Err(format!("its process {}", child.exit().await)),
        })
    }
}
