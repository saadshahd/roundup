use super::*;

const OUTPUT_TAIL_BYTES: usize = 500;

pub(super) const TIMEOUT_EVIDENCE: &str = "the new run sent no start signal: ";

impl Agents {
    pub(super) async fn outside_holders(&self, id: &str) -> Result<Vec<Holder>, RpcError> {
        let Some(marker) = claude_code::settings_marker(&self.dir, id) else {
            return Ok(Vec::new());
        };
        let own: Vec<u32> = self
            .shared
            .terminals
            .list()
            .await
            .iter()
            .filter_map(|info| self.shared.terminals.program_pid(&info.id))
            .collect();
        let table = self
            .shared
            .ps_rows(crate::ps_table::MAX_AGE)
            .await
            .map_err(|err| RpcError::conflict(format!("cannot read the process table: {err}")))?
            .with_comm();
        Ok(self.launcher.outside_holders(&marker, &table, &own))
    }

    pub(super) async fn ack_bound_ended(
        &self,
        id: &str,
        reserved: &mut Reserved,
        terminal_id: &str,
        ack_bound: Duration,
    ) -> Ended {
        self.shared.promote_parked_resume_ack_on_core(id).await;
        self.apply_spooled_start(id, &reserved.attempt).await;
        if let Some(ack) = reserved.done_rx.borrow().clone() {
            return Ended::Acked(ack);
        }
        let holders = self.outside_holders(id).await.map(|found| {
            found
                .iter()
                .map(|Holder { pid, name }| format!("{name} (pid {pid})"))
                .collect::<Vec<_>>()
        });
        let holder = match holders.as_deref() {
            Ok([]) => "no outside holder of the conversation was found".to_owned(),
            Ok(found) => format!(
                "another live copy of the conversation may hold it: {}",
                found.join(", ")
            ),
            Err(err) => format!("outside holders were not looked for: {}", err.message),
        };
        Ended::Failed(RpcError::conflict(format!(
            "{id}: acknowledge failed: no acknowledgement within {}s; the new run sent no start \
             signal: {}; {}; {holder}",
            ack_bound.as_secs(),
            self.shared.ack_timeout_cause(id),
            self.shared.run_evidence(terminal_id).await,
        )))
    }

    pub(super) async fn apply_spooled_start(&self, id: &str, attempt: &Ordinal) {
        let agent = id.to_owned();
        let found = crate::lane::unlaned()
            .joined(move || {
                let queue = rpc::spool::queue(&rpc::spool::root()?, &rpc::socket_path()?);
                let items = rpc::spool::pending(&queue)?;
                Ok::<_, std::io::Error>(
                    items
                        .into_iter()
                        .filter(|entry| entry.agent() == agent)
                        .filter_map(|entry| serde_json::from_str::<Value>(&entry.line().ok()?).ok())
                        .filter(|line| line.get("method").is_some_and(|m| m == "agent.signal"))
                        .filter_map(|line| line.get("params").cloned())
                        .collect::<Vec<_>>(),
                )
            })
            .await;
        let Ok(Ok(params)) = found else {
            return;
        };
        for params in params {
            let field = |name: &str| params.get(name);
            let Some(payload) = field("payload").cloned() else {
                continue;
            };
            let starts = payload
                .get("hook_event_name")
                .is_some_and(|event| event == "SessionStart");
            if field("id").is_some_and(|spooled| spooled == id)
                && field("attempt").is_some_and(|spooled| spooled == attempt.as_str())
                && starts
                && let Err(err) = self
                    .shared
                    .observe_on_core(
                        Actor::daemon(),
                        id,
                        attempt.as_str(),
                        Observation::Signal(payload),
                    )
                    .await
            {
                log::warn!("agents: could not apply {id}'s spooled start signal: {err}");
            }
        }
    }
}

impl Shared {
    pub(super) async fn run_evidence(&self, terminal_id: &str) -> String {
        let liveness = match self
            .terminals
            .list()
            .await
            .into_iter()
            .find(|info| info.id == terminal_id)
        {
            Some(info) if info.running => "the new run was still alive".to_owned(),
            Some(info) => match info.exit_code {
                Some(code) => format!("the new run had exited with code {code}"),
                None => "the new run had exited, killed by a signal".to_owned(),
            },
            None => "the new run's Terminal was gone".to_owned(),
        };
        let lines = self
            .terminals
            .read_screen(terminal_id, None)
            .map(|screen| screen.lines)
            .unwrap_or_default();
        let mut tail = lines
            .iter()
            .rev()
            .take(5)
            .rev()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" | ");
        let mut cut = tail.len().saturating_sub(OUTPUT_TAIL_BYTES);
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
        format!("{liveness}; its last output: {tail:?}")
    }
}
