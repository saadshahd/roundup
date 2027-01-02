#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use contracts::agent::*;
use schemars::JsonSchema;

fn takes_integer<T: JsonSchema>(field: &str) {
    let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap();
    let forms = schema["properties"][field]["anyOf"].as_array().unwrap();
    assert!(
        forms.iter().any(|f| f["type"] == "integer"),
        "{}: {schema}",
        T::schema_name()
    );
}

#[test]
fn ai13571_no_agent_param_takes_only_a_string_id() {
    takes_integer::<NodeId>("id");
    takes_integer::<RemoveParams>("id");
    takes_integer::<RunParams>("id");
    takes_integer::<RunPrintedParams>("id");
    takes_integer::<WorktreeStateParams>("id");
    takes_integer::<ResumeParams>("id");
    takes_integer::<PromptParams>("id");
    takes_integer::<SignalParams>("id");
    takes_integer::<SetOrderParams>("id");
    takes_integer::<MoveParams>("id");
    takes_integer::<ModePromptParams>("id");
    takes_integer::<SaveAsModeParams>("id");
    takes_integer::<RenameParams>("id");
    takes_integer::<RegenerateNameParams>("id");
    takes_integer::<SetVisibilityParams>("id");
    takes_integer::<PostSpotsParams>("id");
    takes_integer::<SpotsParams>("id");
    takes_integer::<PermissionParams>("id");
    takes_integer::<MoveToProjectParams>("id");
    takes_integer::<MoveToMachineParams>("id");
    takes_integer::<CallPathsParams>("id");
    takes_integer::<WaitEndParams>("id");
    takes_integer::<ExtrasAddParams>("id");
    takes_integer::<StartDoorParams>("id");
    takes_integer::<ModeRestartParams>("id");
    takes_integer::<ChangedFilesParams>("id");
    takes_integer::<CompareFileParams>("id");
    takes_integer::<SetAlertLevelParams>("id");
    takes_integer::<CheckReportParams>("agent");
}
