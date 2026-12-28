use contracts::extension::Panel;

use super::super::panels::invalid;

const KEPT: &str = include_str!("../../../../../extensions/hum/test/panels.json");

#[test]
fn hu93_the_daemon_accepts_every_panel_hum_builds() {
    let panels: Vec<Panel> = serde_json::from_str(KEPT).unwrap();
    assert!(panels.len() >= 4, "the kept panels hold every shape");
    for panel in &panels {
        assert_eq!(invalid(panel, &[]), None, "{panel:?}");
    }
}

#[test]
fn hu93_the_manifest_grants_asks_for_the_note_button() {
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../extensions/hum/rup-extension.json"
    ))
    .unwrap();
    assert!(
        manifest["uses"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("asks"))
    );
}
