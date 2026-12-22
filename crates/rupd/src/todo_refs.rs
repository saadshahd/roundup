use contracts::todo::{Ref, RefParams, RefState, TodoId};
use rpc::{RpcError, code, params};
use serde_json::Value;

use crate::{Conn, Daemon};

impl Daemon {
    pub(crate) fn require_ref_target(&self, args: &Value) -> Result<(), RpcError> {
        let RefParams { url, .. } = params(args.clone())?;
        let link = pads::reference::parse(&url)
            .map_err(|why| RpcError::new(code::INVALID_PARAMS, format!("not a Pad link: {why}")))?;
        if link.project != self.project_key {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("not a Pad link of this Project: `{}`", link.project),
            ));
        }
        if !self.pads.holds(&link)? {
            let what = link.heading.as_deref().map_or_else(
                || format!("pad {}", link.name),
                |heading| format!("pad {} with a heading \"{heading}\"", link.name),
            );
            return Err(RpcError::not_found(what));
        }
        Ok(())
    }

    pub(crate) async fn todo_refs(
        &self,
        _conn: &mut Conn,
        TodoId { id }: TodoId,
    ) -> Result<Vec<Ref>, RpcError> {
        let refs = self
            .todos
            .refs(id)?
            .into_iter()
            .map(|url| {
                let exists = match pads::reference::parse(&url) {
                    Ok(link) => link.project == self.project_key && self.pads.holds(&link)?,
                    Err(_) => false,
                };
                Ok(Ref {
                    url,
                    state: if exists {
                        RefState::Ok
                    } else {
                        RefState::Missing
                    },
                })
            })
            .collect::<Result<Vec<_>, RpcError>>()?;
        Ok(refs)
    }
}
