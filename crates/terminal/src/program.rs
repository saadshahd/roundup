use super::*;

const KILL_WAIT: Duration = Duration::from_secs(10);

impl Terminals {
    pub fn program_pids(&self) -> Vec<u32> {
        self.shared
            .table()
            .map(|table| table.values().filter_map(|entry| entry.pid).collect())
            .unwrap_or_default()
    }

    pub async fn wait_program_ended(&self, id: &str) {
        let ended = parse_terminal_number(id).ok().and_then(|number| {
            let table = self.shared.table().ok()?;
            table.get(&number)?;
            self.shared
                .program_ends
                .locked("terminal program ends lock")
                .ok()?
                .get(number as usize)?
                .clone()
        });
        let Some(mut ended) = ended else {
            return;
        };
        let _ = ended.wait_for(|ended| *ended).await;
    }

    pub async fn kill(&self, id: &str) -> Result<(), RpcError> {
        Ok(self.kill_in(id).await?)
    }

    #[async_recursion::async_recursion]
    pub(super) async fn kill_in(&self, id: &str) -> Result<(), Error> {
        self.kill_within(id, KILL_WAIT).await
    }

    async fn kill_within(&self, id: &str, wait: Duration) -> Result<(), Error> {
        let handle = self.running(id)?;
        if *handle.ended.borrow() {
            return Err(Error::not_found(format!("running terminal {id}")));
        }
        let number = parse_terminal_number(id)?;
        let slot = self
            .shared
            .table()?
            .slot(number)
            .ok_or_else(|| Error::not_found(format!("running terminal {id}")))?;
        self.shared.mark_stopping(slot, true);
        match handle
            .conn()?
            .call(
                "terminal.kill",
                serde_json::json!({"terminal": handle.core_id}),
            )
            .await
        {
            Ok(_) => {}
            Err(herdr::Error::Rpc(err)) if err.kind == "not_found" => {
                return Err(Error::not_found("running terminal"));
            }
            Err(err) => {
                self.shared.mark_stopping(slot, false);
                return Err(Error::core(&err));
            }
        }
        let mut ended = handle.ended.clone();
        match tokio::time::timeout(wait, ended.wait_for(|ended| *ended)).await {
            Ok(result) => {
                result.map_err(Error::internal)?;
                Ok(())
            }
            Err(_) => {
                self.shared.mark_stopping(slot, false);
                Err(Error::internal("the program did not stop"))
            }
        }
    }

    #[cfg(feature = "test-support")]
    pub async fn kill_within_for_test(&self, id: &str, wait: Duration) -> Result<(), RpcError> {
        Ok(self.kill_within(id, wait).await?)
    }

    #[cfg(feature = "test-support")]
    pub fn is_stopping_for_test(&self, id: &str) -> bool {
        parse_terminal_number(id).is_ok_and(|number| {
            let slot = self
                .shared
                .table()
                .ok()
                .and_then(|table| table.slot(number));
            slot.is_some_and(|slot| self.shared.is_stopping(slot))
        })
    }

    pub async fn program_ended(&self, id: &str) -> bool {
        match self.running(id) {
            Ok(handle) => *handle.ended.borrow(),
            Err(_) => true,
        }
    }
}
