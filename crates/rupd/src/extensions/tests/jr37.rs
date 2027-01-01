use contracts::extension::Panel;

use super::super::panels::invalid;

const KEPT: &str = include_str!("../../../../../extensions/jira/test/panels.json");

#[test]
fn jr37_the_daemon_accepts_every_panel_jira_draws() {
    let panels: Vec<Panel> = serde_json::from_str(KEPT).unwrap();
    assert!(panels.len() >= 4, "the kept panels hold every shape");
    for panel in &panels {
        assert_eq!(invalid(panel, &[]), None);
    }
}
