//! Messages between Actors, and the Routes that decide how a Message is delivered.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::common::Actor;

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

/// Why a Message is dropped or delivered without a new inbox entry
/// (`receiver gone`, B9; `not accepted`, B2; `removed`, a `pending` note the user took back, U3782; `merged`, a pushed digest folded into a newer one, B22).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// B5763b: delivered without another write: equal to the last inbox entry.
    #[serde(rename = "repeat of last inbox entry")]
    InboxRepeat,
    #[serde(rename = "receiver gone")]
    ReceiverGone,
    #[serde(rename = "not accepted")]
    NotAccepted,
    /// U3782: the user removed a `pending` note before it was typed.
    Removed,
    /// B22: two pushed digests folded into one Message.
    Merged,
}

/// A typed envelope between Actors. `reply_to` names the Message this answers, if any; `reason`
/// names a drop cause or explicit repeat delivery outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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
    /// U6260a: why a `pending` Message waits for its receiver's inbox; a waiting state, never a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub waiting: Option<String>,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

/// `from` is never a parameter: it is always the calling Actor.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SendParams {
    pub to: String,
    pub kind: MessageKind,
    pub body: String,
    #[serde(rename = "replyTo", default)]
    pub reply_to: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MessageId {
    pub id: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
pub struct ListParams {
    pub to: Option<String>,
    /// Every Message sent to or by this Door, in order.
    #[serde(default)]
    #[specta(optional, type = String)]
    pub id: Option<String>,
    pub status: Option<MessageStatus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Delivery {
    Auto,
    Drop,
}

/// A sender-to-receiver delivery rule. Both `from` and `to` are Actor ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Route {
    pub from: String,
    pub to: String,
    pub delivery: Delivery,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetRouteParams {
    pub from: String,
    pub to: String,
    pub delivery: Delivery,
}

/// Read the exact instruction and result history of one Agent in its original Project.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgressParams {
    pub project: String,
    pub id: String,
}

/// A caller-selected target revision. Equal names never identify replacement versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResultTarget {
    pub id: crate::Text<1024>,
    pub revision: crate::Text<1024>,
}

/// Only the declared condition is checked; no observation verifies all work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ResultCheck {
    /// Confirms the retained publication's exact bytes, never an external effect.
    Publication {
        sha256: String,
    },
    PrChecks {
        repository: String,
        number: u32,
        head: String,
    },
    Unsupported {
        source: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ResultState {
    Reported,
    /// An issued external effect has no authoritative acknowledgement. Acceptance alone cannot resolve it.
    UnknownEffect,
}

/// How far below its `check` to trust a result; `high` cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConfidenceLevel {
    Medium,
    Low,
}

/// How far to trust a result that rests on something its Agent could not check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResultConfidence {
    pub level: ConfidenceLevel,
    /// What the result rests on that the Agent could not check.
    pub reason: crate::Text<1024>,
}

/// Agent and Attempt authorship comes from the authenticated connection and retained delivery.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportParams {
    /// The Project key every other tool and link uses; the Project folder path is also accepted.
    pub project: String,
    /// The Agent whose instruction is reported: an Agent name, id or `me`, never a Message id.
    pub id: String,
    pub key: crate::Text<256>,
    /// The delivered instruction revision this report answers.
    pub delivery: String,
    pub target: ResultTarget,
    /// Leave out when the result has no published output. A Deliverable id returned by `deliverable_publish`, never a Pad name: publish the Pad's revision first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub output: Option<crate::deliverable::DeliverableId>,
    pub result: crate::Text<8192>,
    pub next: crate::Text<8192, { crate::text::BLANK }>,
    pub state: ResultState,
    pub check: ResultCheck,
    /// Leave out by default; set it only when the result rests on something you could not check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub confidence: Option<ResultConfidence>,
    /// Leave out by default; one entry per limit of the result that changes what your coordinator or the user does next.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub caveats: Vec<crate::Text<256>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResultId {
    pub project: String,
    pub id: String,
    pub report: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptResultParams {
    pub project: String,
    pub id: String,
    pub report: String,
    pub evidence: crate::Text<8192>,
}

/// Only the user can authorize reading this authoritative, read-only receipt endpoint.
/// HTTPS is required except for literal loopback HTTP sources; credentials and redirects are refused.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolveResultParams {
    pub project: String,
    pub id: String,
    pub report: String,
    pub source: crate::Text<4096, { crate::text::BLANK }>,
}

/// Response of a user-selected authoritative receipt endpoint. The Daemon reads these bytes;
/// an Agent's report, publication or supplied RPC verdict cannot stand in for them.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResultResolution {
    pub target: ResultTarget,
    pub revision: crate::Text<1024>,
    /// Source observation time, Unix seconds; accepted only within the preceding 60 seconds.
    #[specta(type = specta_typescript::Number)]
    pub observed_at: i64,
    pub outcome: ResultOutcome,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ResultOutcome {
    Completed,
    NotPerformed,
    Inconclusive { cause: String },
}

/// Immutable claim, retaining attribution and exact instruction/output identity.
/// order_revision precedes this exact instruction; it is never the Order at report time.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResultReport {
    pub order_revision: Option<String>,
    pub report: String,
    pub author: Actor,
    pub attempt: String,
    pub home: Option<String>,
    pub request: ReportParams,
    pub instruction: crate::agent::InstructionRevision,
    pub publication: Option<crate::deliverable::Deliverable>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResultAcceptance {
    pub actor: Actor,
    pub evidence: String,
}

/// A Daemon observation of the report's declared source, never caller-supplied authority.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "verdict", rename_all = "kebab-case")]
pub enum ResultObservation {
    Passed {
        revision: String,
    },
    Unknown {
        cause: String,
        action: String,
    },
    /// Fresh exact-version external evidence from a source explicitly authorized by the user.
    Resolved {
        source: String,
        authorizer: Actor,
        evidence: ResultResolution,
    },
}

/// Unresolved external effects remain current despite later claims or changed instructions.
/// Other current results require the same instruction and latest reported target version.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResultProgress {
    pub report: ResultReport,
    pub current: bool,
    pub acceptances: Vec<ResultAcceptance>,
    pub observations: Vec<ResultObservation>,
    pub availability: crate::deliverable::Resolution,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Progress {
    pub instructions: crate::agent::Instructions,
    pub results: Vec<ResultProgress>,
}

/// U3078d: the user's explicit choice to resume one Agent's unfinished work. `request` is the
/// client's retry key; the same key with other bytes is refused, and a fresh key never accepts an
/// action a decision already holds. `action` limits the resume to one reconciled action.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResumeWorkParams {
    pub project: String,
    pub id: String,
    pub request: crate::Text<256>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub action: Option<String>,
}

/// One unfinished action for exact instruction/target/output versions. `id` hashes those
/// versions and the pending next step, never a report key, so it is stable across retries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContinuationAction {
    pub id: String,
    pub report: String,
    pub target: ResultTarget,
    pub output: String,
    pub instruction: String,
    pub next: String,
    /// The accepted decision that already holds this action.
    pub decision: Option<String>,
}

/// Work that cannot be continued now: an unknown or unavailable fact, with its cause and the
/// action that checks it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContinuationBlock {
    pub report: String,
    pub target: ResultTarget,
    pub cause: String,
    pub action: String,
}

/// Retained evidence that was confirmed for its exact version. `current` is false for an older
/// version, which verifies nothing about the version that replaced it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContinuationContext {
    pub report: String,
    pub target: ResultTarget,
    pub current: bool,
    pub confirmed: String,
}

/// The Daemon's read of one Agent's retained evidence, changing nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Reconciliation {
    pub agent: String,
    pub actions: Vec<ContinuationAction>,
    pub blocked: Vec<ContinuationBlock>,
    pub context: Vec<ContinuationContext>,
    pub pending_checks: Vec<ResultTarget>,
}

/// An accepted decision and the one successor Message it made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContinuationChoice {
    pub id: String,
    pub request: String,
    pub actions: Vec<String>,
    pub message: u32,
}

/// `decision` is absent when no unfinished work was eligible, and then no Message was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResumeWork {
    pub decision: Option<ContinuationChoice>,
    pub reconciliation: Reconciliation,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// A report as stored before U7287, with `extra` fields set on it.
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

    /// U7287a: one confidence, medium or low, and only with a non-blank reason.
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

    /// U7287b: a report without a limit carries no caveats, never an empty list.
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

    /// U9569a: the schema says what each field of a report takes.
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
        says("project", &["Project key", "folder path"]);
        says("delivery", &["delivered instruction revision"]);
        says("output", &["deliverable_publish", "never a Pad name"]);
    }

    /// U7287c: a report stored before U7287 reads and writes back its own bytes, so an equal
    /// retry under its key still reconciles.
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
