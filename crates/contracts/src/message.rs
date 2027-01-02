use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::common::Actor;

fn note_kind() -> MessageKind {
    MessageKind::Note
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MessageKind {
    Note,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MessageStatus {
    Pending,
    Delivered,
    Dropped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "Why a Message is dropped or delivered without a new inbox entry\n(`receiver gone`, B9; `not accepted`, B2; `removed`, a `pending` note the user took back, U3782; `merged`, a pushed digest folded into a newer one, B22, or the whole text of one that a cap cut, DTC2a)."
)]
pub enum Reason {
    #[schemars(
        description = "B5763b: delivered without another write: equal to the last inbox entry."
    )]
    #[serde(rename = "repeat of last inbox entry")]
    InboxRepeat,
    #[serde(rename = "receiver gone")]
    ReceiverGone,
    #[serde(rename = "not accepted")]
    NotAccepted,
    #[schemars(
        description = "U3782: the user removed a `pending` note before it was typed; DCL1b: an Actor marked an Agent's unsent Messages done."
    )]
    Removed,
    #[schemars(
        description = "B22: two pushed digests folded into one Message; DTC2a: the whole text of a digest that a cap cut."
    )]
    Merged,
    #[schemars(
        description = "B9999: a sender's oldest `pending` Message to a Door whose inbox was full, replaced by its newer one."
    )]
    Replaced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A typed envelope between Actors. `reply_to` names the Message this answers, if any; `reason`\nnames a drop cause or explicit repeat delivery outcome."
)]
pub struct Message {
    pub id: u32,
    pub from: Actor,
    pub to: String,
    pub kind: MessageKind,
    pub body: String,
    #[serde(rename = "replyTo")]
    pub reply_to: Option<u32>,
    pub status: MessageStatus,
    pub reason: Option<Reason>,
    #[schemars(
        description = "U6260a: why a `pending` Message waits for its receiver's inbox; a waiting state, never a failure."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub waiting: Option<String>,
    #[schemars(
        description = "TG16: a `pending` Message typed once more because its first typing was never confirmed (TG10)."
    )]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub resent: bool,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`from` is never a parameter: it is always the calling Actor.")]
pub struct SendParams {
    #[schemars(description = "The Recipient's id: an Agent reference or the user.")]
    pub to: String,
    #[schemars(
        description = "B11446: `note` or `question`; without one the send is a `note`, with or without `replyTo`."
    )]
    #[serde(default = "note_kind")]
    pub kind: MessageKind,
    #[schemars(description = "The Message's words. Named `body`, not `text` or `message`.")]
    pub body: String,
    #[serde(rename = "replyTo", default)]
    pub reply_to: Option<u32>,
    #[schemars(
        description = "AX11208a: true delivers the Message in the receiver's next tool result or hook, even mid-turn. A receiver whose vendor has no such hook gets it when idle, as without `urgent`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub urgent: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "AX11208a: the text `rup urgent` adds to the Agent's context; empty when no urgent Message waits."
)]
pub struct Urgent {
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "CH2: an Engine's Stop hook payload, which `rup stop-handover` passes on for Agent `id`'s Attempt `attempt`."
)]
pub struct StopHandoverParams {
    pub id: String,
    #[specta(type = String)]
    pub attempt: crate::agent::Ordinal,
    #[specta(type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub payload: serde_json::Value,
    #[schemars(description = "When the hook ran, in ms since the epoch: it names this Stop.")]
    #[specta(type = specta_typescript::Number)]
    pub asked_at: i64,
    #[schemars(
        description = "CH8: the hook asked for Messages at this Stop and printed none, since no answer reached it. It is given none now."
    )]
    #[serde(default)]
    #[specta(optional)]
    pub gave_up: bool,
    #[schemars(
        description = "The conversation file the Stop payload names, and its size at this Stop: what comes later shows whether the Engine took the hand-over."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub transcript: Option<TranscriptEnd>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TranscriptEnd {
    pub path: String,
    #[specta(type = specta_typescript::Number)]
    pub bytes: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "CH2: what the Stop hook prints: the Engine's own answer that continues the turn with the handed Messages, or `{}` to let it stop."
)]
pub struct StopHandover {
    #[specta(type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub answer: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MessageId {
    #[serde(deserialize_with = "message_id")]
    #[schemars(schema_with = "message_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
}

fn message_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    crate::todo::digits_id(deserializer, 4466)
}

fn message_id_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "description": "The Message's id: an integer, or a string of digits.",
        "anyOf": [
            {"type": "integer", "minimum": 0, "maximum": u32::MAX},
            {"type": "string", "pattern": "^[0-9]+$"}
        ]
    })
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
pub struct ListParams {
    pub to: Option<String>,
    #[schemars(description = "Every Message sent to or by this Door, in order.")]
    #[serde(default)]
    #[specta(optional, type = String)]
    pub id: Option<String>,
    pub status: Option<MessageStatus>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Read the exact instruction and result history of one Agent in its original Project."
)]
pub struct ProgressParams {
    #[serde(default)]
    pub project: String,
    pub id: String,
    #[schemars(
        description = "Leave out by default: the result then holds each report without the order the Agent was sent. Set true to also read every instruction revision (the order) and each delivery's id, revision, attempt and state."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub order: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "A caller-selected target revision. Equal names never identify replacement versions."
)]
pub struct ResultTarget {
    pub id: crate::Text<1024>,
    #[schemars(schema_with = "revision_schema")]
    #[serde(deserialize_with = "revision_text")]
    #[specta(type = String)]
    pub revision: crate::Text<1024>,
}

fn revision_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Id(String),
        Revision { revision: String },
    }
    Ok(match Stored::deserialize(d)? {
        Stored::Id(id) | Stored::Revision { revision: id } => id,
    })
}

fn revision_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "oneOf": [{"type": "string", "maxLength": 1024}, {"type": "integer", "minimum": 0}]
    })
}

fn revision_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<crate::Text<1024>, D::Error> {
    struct Revision;
    impl serde::de::Visitor<'_> for Revision {
        type Value = crate::Text<1024>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("target.revision must be a revision: a non-negative integer or a string")
        }

        fn visit_u64<E: serde::de::Error>(self, id: u64) -> Result<Self::Value, E> {
            self.visit_string(id.to_string())
        }

        fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Self::Value, E> {
            self.visit_string(text.to_owned())
        }

        fn visit_string<E: serde::de::Error>(self, text: String) -> Result<Self::Value, E> {
            crate::Text::try_from(text).map_err(E::custom)
        }
    }
    deserializer.deserialize_any(Revision)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(
    description = "Only the declared condition is checked; no observation verifies all work. `kind` is `publication`, `pr-checks`, `pad-pick` or `unsupported`."
)]
pub enum ResultCheck {
    #[schemars(
        description = "Confirms the retained publication's exact bytes, never an external effect."
    )]
    Publication {
        sha256: String,
    },
    PrChecks {
        #[serde(alias = "repo")]
        repository: String,
        number: u32,
        head: String,
    },
    #[schemars(
        description = "Passes when the user picked in `block` of the Pad named `pad`; a pick by an Agent or a relayed choice never does."
    )]
    PadPick {
        pad: String,
        block: String,
    },
    Unsupported {
        source: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ResultState {
    Reported,
    #[schemars(
        description = "An issued external effect has no authoritative acknowledgement. Acceptance alone cannot resolve it."
    )]
    UnknownEffect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "How far below its `check` to trust a result; `high` cannot be written.")]
pub enum ConfidenceLevel {
    Medium,
    Low,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, JsonSchema)]
#[schemars(
    deny_unknown_fields,
    description = "How far to trust a result that rests on something its Agent could not check."
)]
pub struct ResultConfidence {
    pub level: ConfidenceLevel,
    #[schemars(description = "What the result rests on that the Agent could not check.")]
    pub reason: crate::Text<1024>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename = "ResultConfidence")]
struct ResultConfidenceShape {
    level: ConfidenceLevel,
    reason: crate::Text<1024>,
}

const CONFIDENCE_SHAPE: &str =
    "confidence must be an object {\"level\": \"medium\" or \"low\", \"reason\": text}";

impl<'de> Deserialize<'de> for ResultConfidence {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Shape;
        impl<'de> serde::de::Visitor<'de> for Shape {
            type Value = ResultConfidence;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(CONFIDENCE_SHAPE)
            }

            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Err(E::custom(CONFIDENCE_SHAPE))
            }

            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Err(E::custom(CONFIDENCE_SHAPE))
            }

            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Err(E::custom(CONFIDENCE_SHAPE))
            }

            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Err(E::custom(CONFIDENCE_SHAPE))
            }

            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Err(E::custom(CONFIDENCE_SHAPE))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                _: A,
            ) -> Result<Self::Value, A::Error> {
                Err(serde::de::Error::custom(CONFIDENCE_SHAPE))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> Result<Self::Value, A::Error> {
                let shape = ResultConfidenceShape::deserialize(
                    serde::de::value::MapAccessDeserializer::new(map),
                )?;
                Ok(ResultConfidence {
                    level: shape.level,
                    reason: shape.reason,
                })
            }
        }
        deserializer.deserialize_any(Shape)
    }
}

fn delivery_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "description": "The delivered instruction revision this report answers.",
        "oneOf": [{"type": "string"}, {"type": "integer", "minimum": 0}]
    })
}

fn delivery_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    struct Id;
    impl serde::de::Visitor<'_> for Id {
        type Value = String;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("delivery must be a delivery id: a non-negative integer or a string")
        }

        fn visit_u64<E: serde::de::Error>(self, id: u64) -> Result<String, E> {
            Ok(id.to_string())
        }

        fn visit_str<E: serde::de::Error>(self, id: &str) -> Result<String, E> {
            Ok(id.to_owned())
        }
    }
    deserializer.deserialize_any(Id)
}

fn own_agent() -> String {
    "me".into()
}

pub const REPORT_RESULT_MAX: usize = 8192;
pub const REPORT_CAVEAT_MAX: usize = 1024;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Agent and Attempt authorship comes from the authenticated connection and retained delivery."
)]
pub struct ReportParams {
    #[schemars(
        description = "Leave out: the connection names your Project. When given, the Project key or the folder of one of its Worktrees."
    )]
    #[serde(default)]
    pub project: String,
    #[schemars(
        description = "The Agent whose instruction is reported: an Agent name, id or `me`, never a Message id."
    )]
    #[serde(default = "own_agent")]
    pub id: String,
    pub key: crate::Text<256>,
    #[schemars(
        description = "The delivered instruction revision this report answers.",
        schema_with = "delivery_schema"
    )]
    #[serde(deserialize_with = "delivery_id")]
    #[specta(type = String)]
    pub delivery: String,
    pub target: ResultTarget,
    #[schemars(
        description = "Leave out when the result has no published output. A Deliverable id returned by `deliverable_publish`, never a Pad name: publish the Pad's revision first. `output.project` left out or empty means this Project."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub output: Option<crate::deliverable::DeliverableId>,
    pub result: crate::Text<REPORT_RESULT_MAX>,
    pub next: crate::Text<REPORT_RESULT_MAX, { crate::text::BLANK }>,
    pub state: ResultState,
    pub check: ResultCheck,
    #[schemars(
        description = "Leave out by default; set it only when the result rests on something you could not check."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub confidence: Option<ResultConfidence>,
    #[schemars(
        description = "Leave out by default; one entry per limit of the result that changes what your coordinator or the user does next."
    )]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub caveats: Vec<crate::Text<REPORT_CAVEAT_MAX>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Immutable claim, retaining attribution and exact instruction/output identity.\norder_revision precedes this exact instruction; it is never the Order at report time."
)]
pub struct ResultReport {
    pub order_revision: Option<String>,
    pub report: String,
    pub author: Actor,
    pub attempt: String,
    pub home: Option<String>,
    pub request: ReportParams,
    #[serde(alias = "instruction", deserialize_with = "revision_id")]
    #[specta(type = String)]
    pub instruction_revision: String,
    pub publication: Option<crate::deliverable::Deliverable>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "verdict", rename_all = "kebab-case")]
#[schemars(
    description = "A Daemon observation of the report's declared source, never caller-supplied authority."
)]
pub enum ResultObservation {
    Passed { revision: String },
    Unknown { cause: String, action: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Unresolved external effects remain current despite later claims or changed instructions.\nOther current results require the same instruction and latest reported target version."
)]
pub struct ResultProgress {
    pub report: ResultReport,
    pub current: bool,
    pub observations: Vec<ResultObservation>,
    pub availability: crate::deliverable::Resolution,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Progress {
    pub instructions: crate::agent::Instructions,
    pub results: Vec<ResultProgress>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "U3078d: the user's explicit choice to resume one Agent's unfinished work. `request` is the\nclient's retry key; the same key with other bytes is refused, and a fresh key never accepts an\naction a decision already holds. `action` limits the resume to one reconciled action."
)]
pub struct ResumeWorkParams {
    #[serde(default)]
    pub project: String,
    pub id: String,
    pub request: crate::Text<256>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One unfinished action for exact instruction/target/output versions. `id` hashes those\nversions and the pending next step, never a report key, so it is stable across retries."
)]
pub struct ContinuationAction {
    pub id: String,
    pub report: String,
    pub target: ResultTarget,
    pub output: String,
    pub instruction: String,
    pub next: String,
    #[schemars(description = "The accepted decision that already holds this action.")]
    pub decision: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Work that cannot be continued now: an unknown or unavailable fact, with its cause and the\naction that checks it."
)]
pub struct ContinuationBlock {
    pub report: String,
    pub target: ResultTarget,
    pub cause: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Retained evidence that was confirmed for its exact version. `current` is false for an older\nversion, which verifies nothing about the version that replaced it."
)]
pub struct ContinuationContext {
    pub report: String,
    pub target: ResultTarget,
    pub current: bool,
    pub confirmed: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The Daemon's read of one Agent's retained evidence, changing nothing.")]
pub struct Reconciliation {
    pub agent: String,
    pub actions: Vec<ContinuationAction>,
    pub blocked: Vec<ContinuationBlock>,
    pub context: Vec<ContinuationContext>,
    pub pending_checks: Vec<ResultTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "An accepted decision and the one successor Message it made.")]
pub struct ContinuationChoice {
    pub id: String,
    pub request: String,
    pub actions: Vec<String>,
    pub message: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`decision` is absent when no unfinished work was eligible, and then no Message was made."
)]
pub struct ResumeWork {
    pub decision: Option<ContinuationChoice>,
    pub reconciliation: Reconciliation,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn stored(extra: Value) -> Value {
        let mut report = json!({
            "project": "p",
            "id": "7",
            "key": "out",
            "delivery": "d1",
            "target": {"id": "out", "revision": "v1"},
            "output": {"project": "p", "id": "o1"},
            "result": "Done.",
            "next": "",
            "state": "reported",
            "check": {"kind": "unsupported", "source": "manual"},
        });
        if let (Some(report), Some(extra)) = (report.as_object_mut(), extra.as_object()) {
            report.extend(extra.clone());
        }
        report
    }

    fn parse(extra: Value) -> Result<ReportParams, serde_json::Error> {
        serde_json::from_value(stored(extra))
    }

    #[test]
    fn rp7_a_pr_checks_check_naming_repo_parses_as_repository() {
        let named = |key: &str| {
            parse(
                json!({"check": {"kind": "pr-checks", key: "saadshahd/roundup", "number": 12893, "head": "26ea6b7"}}),
            )
        };
        let repo = named("repo").expect("repo is accepted");
        assert_eq!(repo.check, named("repository").expect("repository").check);
        let wire = serde_json::to_value(&repo).expect("serializes");
        assert_eq!(wire["check"]["repository"], "saadshahd/roundup");
        assert!(wire["check"].get("repo").is_none());
    }

    #[test]
    fn rp7_a_pr_checks_check_with_both_names_or_an_unknown_field_is_refused() {
        let both = parse(json!({"check": {"kind": "pr-checks", "repo": "a/b", "repository": "a/b", "number": 1, "head": "h"}}))
            .expect_err("both names");
        assert!(both.to_string().contains("duplicate field"), "{both}");
        let unknown = parse(json!({"check": {"kind": "pr-checks", "repository": "a/b", "number": 1, "head": "h", "extra": 1}}))
            .expect_err("unknown field");
        assert!(
            unknown.to_string().contains("unknown field `extra`"),
            "{unknown}"
        );
    }

    #[test]
    fn u7287a_confidence_is_medium_or_low_with_a_reason() {
        for level in ["medium", "low"] {
            let report =
                parse(json!({"confidence": {"level": level, "reason": "no staging access"}}));
            let wire = serde_json::to_value(report.expect(level)).expect("serializes");
            assert_eq!(wire["confidence"]["level"], level);
        }
        for (confidence, why) in [
            (
                json!({"level": "high", "reason": "ran the tests"}),
                "high cannot be written",
            ),
            (
                json!({"level": "low", "reason": "  "}),
                "a blank reason is refused",
            ),
            (json!({"level": "low"}), "a level needs its reason"),
        ] {
            assert!(parse(json!({"confidence": confidence})).is_err(), "{why}");
        }
    }

    #[test]
    fn rcl1_the_report_schema_states_the_caveat_and_key_bounds() {
        let schema = schemars::schema_for!(ReportParams);
        let properties = &schema.as_value()["properties"];
        assert_eq!(properties["caveats"]["items"]["maxLength"], 1024);
        assert_eq!(properties["key"]["maxLength"], 256);
    }

    #[test]
    fn u11822a_a_bare_string_confidence_is_refused_naming_level_and_reason() {
        let error = parse(json!({"confidence": "medium"}))
            .expect_err("a bare string is refused")
            .to_string();
        assert!(
            error.contains("level") && error.contains("reason"),
            "{error}"
        );
    }

    #[test]
    fn u7287b_a_report_without_a_limit_carries_no_caveats() {
        for extra in [json!({}), json!({"caveats": []})] {
            let wire = serde_json::to_value(parse(extra).expect("parses")).expect("serializes");
            assert_eq!(wire.get("caveats"), None);
        }
        let wire =
            serde_json::to_value(parse(json!({"caveats": ["Untested on Linux"]})).expect("parses"))
                .expect("serializes");
        assert_eq!(wire["caveats"], json!(["Untested on Linux"]));
        assert!(
            parse(json!({"caveats": [" "]})).is_err(),
            "a blank caveat is refused"
        );
    }

    #[test]
    fn u9569a_the_report_schema_names_each_field() {
        let schema = schemars::schema_for!(ReportParams).to_value();
        let says = |field: &str, words: &[&str]| {
            let text = schema["properties"][field]["description"]
                .as_str()
                .unwrap_or_else(|| panic!("{field} has a description"));
            for word in words {
                assert!(text.contains(word), "{field}: {text}");
            }
        };
        says("id", &["Agent", "never a Message id"]);
        says("project", &["Project key", "Worktrees"]);
        says("delivery", &["delivered instruction revision"]);
        let kinds = schema["properties"]["delivery"]["oneOf"].to_string();
        assert!(
            kinds.contains("integer") && kinds.contains("string"),
            "{kinds}"
        );
        says("output", &["deliverable_publish", "never a Pad name"]);
    }

    #[test]
    fn u7287c_a_report_stored_before_still_reads() {
        let report = parse(json!({})).expect("an old report reads");
        assert!(report.confidence.is_none() && report.caveats.is_empty());
        assert_eq!(
            serde_json::to_value(report).expect("serializes"),
            stored(json!({}))
        );
    }
}
