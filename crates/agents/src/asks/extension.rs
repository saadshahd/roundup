use super::*;

tokio::task_local! {
    static ATTESTED: bool;
}

pub async fn with_attestation<F: std::future::Future>(attested: bool, call: F) -> F::Output {
    ATTESTED.scope(attested, call).await
}

#[async_trait]
pub trait ExtensionModes: Send + Sync {
    fn modes(&self) -> Vec<(String, String)>;
    async fn deliver(&self, mode: &str, text: &str, item: Option<&str>) -> Result<(), String>;
    async fn answer_open(&self, _mode: &str, _todo: &str, _text: &str) -> Result<bool, String> {
        Ok(false)
    }
}

#[derive(Clone, Default)]
pub struct ExtensionSlot(pub(super) Arc<std::sync::OnceLock<Arc<dyn ExtensionModes>>>);

impl ExtensionSlot {
    pub fn bind(&self, modes: Arc<dyn ExtensionModes>) {
        let _ = self.0.set(modes);
    }
}

impl Intake {
    pub(super) fn note_attestation(&self, id: &str) -> Result<(), RpcError> {
        if ATTESTED.try_with(|attested| *attested).unwrap_or(false) {
            lock(&self.attested, "attested Asks")?.insert(id.to_owned());
        }
        Ok(())
    }

    pub(super) async fn ask_to_extension(
        &self,
        ask: &Ask,
        rail: &[RailNode],
        scope: Option<&tokens::Scope>,
        attested: bool,
    ) -> Result<Option<Part>, RpcError> {
        let Some(host) = self.extensions.0.get() else {
            return Ok(None);
        };
        let Some(mode) = tokens::read_mode(&ask.text, rail, scope, &host.modes()) else {
            return Ok(None);
        };
        Ok(Some(self.send_to_mode(host.as_ref(), mode, attested).await))
    }

    pub(super) async fn deliver_placed(
        &self,
        part: Part,
        modes: &[(String, String)],
        attested: bool,
    ) -> Part {
        let (Place::Extension { extension, .. }, Some(host)) =
            (&part.placement, self.extensions.0.get())
        else {
            return part;
        };
        let own: Vec<_> = modes
            .iter()
            .filter(|(id, _)| id == extension)
            .cloned()
            .collect();
        let mode = tokens::read_mode(&part.text, &[], None, &own).unwrap_or(tokens::ModeAsk {
            mode: extension.clone(),
            text: part.text.clone(),
            item: None,
        });
        self.send_to_mode(host.as_ref(), mode, attested).await
    }

    async fn send_to_mode(
        &self,
        host: &dyn ExtensionModes,
        mode: tokens::ModeAsk,
        attested: bool,
    ) -> Part {
        let sent = if attested {
            let answered = match mode.item.as_deref() {
                Some(item) => host.answer_open(&mode.mode, item, &mode.text).await,
                None => Ok(false),
            };
            match answered {
                Ok(true) => Ok(()),
                Ok(false) => {
                    host.deliver(&mode.mode, &mode.text, mode.item.as_deref())
                        .await
                }
                Err(cause) => Err(cause),
            }
        } else {
            Err(
                "not attested: only the App's own connection may send an Ask to an Extension"
                    .into(),
            )
        };
        let (state, reason) = match sent {
            Ok(()) => (State::Typed, None),
            Err(cause) => (State::Failed, Some(cause)),
        };
        Part {
            text: mode.text,
            placement: Place::Extension {
                extension: mode.mode,
                item: mode.item,
            },
            state,
            reason,
        }
    }
}
