use agents::choose::{Prepared, PreparedItem};
use agents::history::HistorySource;
use contracts::ActorKind;
use contracts::choose::{
    Choose, ChooseParams, MAX_CHOOSE_ASK_TEXT, MAX_CHOOSE_CHOICES, MAX_CHOOSE_ITEMS,
};
use contracts::history::{HistoryMark, HistoryMarkKind};
use rpc::{RpcError, code};
use std::sync::Arc;

use crate::{Conn, Daemon};

fn refuse(cause: impl Into<String>) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, cause)
}

fn marks_text(marks: &[HistoryMark]) -> String {
    let named: Vec<String> = marks
        .iter()
        .map(|mark| {
            let kind = match mark.kind {
                HistoryMarkKind::Image => "image",
                HistoryMarkKind::Draft => "draft",
                HistoryMarkKind::Reply => "reply",
                HistoryMarkKind::Issue => "issue",
                HistoryMarkKind::Pr => "pr",
                HistoryMarkKind::Edit => "edit",
                HistoryMarkKind::Pad => "pad",
                HistoryMarkKind::Skill => "skill",
                HistoryMarkKind::Answer => "answer",
            };
            match (&mark.number, &mark.name) {
                (Some(number), _) => format!("{kind} {number}"),
                (_, Some(name)) => format!("{kind} {name}"),
                _ => kind.to_owned(),
            }
        })
        .collect();
    if named.is_empty() {
        "none".to_owned()
    } else {
        named.join(", ")
    }
}

pub(crate) fn wants_history(p: &serde_json::Value) -> bool {
    p.get("items")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.get("ask").is_some()))
}

impl Daemon {
    pub(crate) async fn models_choose(
        &self,
        conn: &mut Conn,
        p: ChooseParams,
    ) -> Result<Choose, RpcError> {
        if conn.actor.kind != ActorKind::Ext {
            return Err(RpcError::forbidden("models.choose is an Extension's call"));
        }
        if p.items.is_empty() || p.items.len() > MAX_CHOOSE_ITEMS {
            return Err(refuse(format!(
                "items are 1 to {MAX_CHOOSE_ITEMS}, not {}",
                p.items.len()
            )));
        }
        if p.choices.is_empty() || p.choices.len() > MAX_CHOOSE_CHOICES {
            return Err(refuse(format!(
                "choices are 1 to {MAX_CHOOSE_CHOICES}, not {}",
                p.choices.len()
            )));
        }
        let mut items = Vec::with_capacity(p.items.len());
        let mut records = None;
        for item in &p.items {
            match (&item.text, &item.ask) {
                (Some(text), None) if !text.trim().is_empty() => items.push(PreparedItem {
                    text: text.clone(),
                    ask: false,
                }),
                (None, Some(id)) => {
                    let shared = match &records {
                        Some(shared) => Arc::clone(shared),
                        None => {
                            let read = Arc::new(self.history_records().await?);
                            records = Some(Arc::clone(&read));
                            read
                        }
                    };
                    let (claude, agy, wanted) = (
                        self.agents.history_claude(),
                        self.agents.history_agy(),
                        id.clone(),
                    );
                    let found = agents::lane::unlaned()
                        .joined(move || {
                            let mut sources: Vec<&dyn HistorySource> = vec![&claude];
                            sources.extend(agy.as_ref().map(|agy| agy as &dyn HistorySource));
                            sources
                                .iter()
                                .find_map(|source| source.first_message(&shared, &wanted))
                        })
                        .await
                        .map_err(RpcError::internal)?;
                    let message = found.ok_or_else(|| refuse(format!("no ask {id}")))?;
                    let head: String = message.text.chars().take(MAX_CHOOSE_ASK_TEXT).collect();
                    items.push(PreparedItem {
                        text: format!("{head}\nmarks: {}", marks_text(&message.marks)),
                        ask: true,
                    });
                }
                _ => {
                    return Err(refuse(
                        "an item is a non-empty `text` or an `ask`, not both",
                    ));
                }
            }
        }
        Ok(self
            .agents
            .choose_items(Prepared {
                question: p.question,
                choices: p.choices,
                items,
            })
            .await)
    }
}
