use std::path::Path;

use contracts::agent::Ordinal;
use rpc::RpcError;

use crate::Agents;
use crate::Launcher;
use crate::spawn::SpawnRequest;

impl Agents {
    pub(super) fn save_files(dir: &Path, id: &str, request: &SpawnRequest) -> Result<(), RpcError> {
        if let Some(lean) = &request.lean {
            Launcher::save_lean(dir, id, lean)?;
        }
        if let Some(settings) = &request.start_settings {
            Launcher::save_start_settings(dir, id, settings)?;
        }
        if !request.extra_dirs.is_empty() {
            Launcher::save_extra_dirs(dir, id, &request.extra_dirs)?;
        }
        Ok(())
    }

    pub(crate) async fn write_files(
        &self,
        id: &str,
        attempt: &Ordinal,
        request: SpawnRequest,
    ) -> Result<SpawnRequest, RpcError> {
        if request.lean.is_none()
            && request.start_settings.is_none()
            && request.extra_dirs.is_empty()
        {
            return Ok(request);
        }
        let (dir, target) = (self.dir.clone(), id.to_owned());
        let (request, written) = crate::lane::unlaned()
            .joined(move || {
                let written = Self::save_files(&dir, &target, &request);
                (request, written)
            })
            .await
            .map_err(RpcError::internal)?;
        if let Err(err) = written {
            self.forget_start(id, attempt).await?;
            return Err(err);
        }
        Ok(request)
    }
}
