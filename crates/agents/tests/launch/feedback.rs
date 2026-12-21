use super::*;

#[test]
fn af3_the_brief_names_the_draft_tool_and_its_content() {
    let s = setup();
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&s, "7", role);
        assert!(text.contains("call `feedback_draft`"), "{role:?}");
        assert!(
            text.contains("with what happened, its error text and what you were doing"),
            "{role:?}"
        );
        assert!(text.contains("When a roundup tool, hook or App action fails, misbehaves"));
    }
}

#[test]
fn af3_the_brief_excludes_project_code_failures() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains(
        "a failure of your own project's code, a wish list or a suggestion about it gets none"
    ));
}

#[test]
fn af4_the_brief_tells_the_agent_to_search_open_issues_first() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains(
        "Search the open Issues on saadshahd/roundup with your own tools first and pass a match's number as `issue`"
    ));
}

#[test]
fn af7_the_brief_names_friction_and_suggestions_for_three_readers() {
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&setup(), "7", role);
        assert!(text.contains("costs you extra steps, confuses you or lacks what the task needed"));
        assert!(
            text.contains(
                "For friction or a chance, add the change you suggest and whom it serves"
            )
        );
        for reader in ["(UX)", "(DX)", "(AX)"] {
            assert!(text.contains(reader), "{role:?} {reader}");
        }
    }
}

#[test]
fn af7_the_brief_limits_suggestions_to_friction_met() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains("Draft only what you met in this session's work"));
}

#[test]
fn af7_the_brief_carries_the_earlier_draft_into_the_next_call() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains("carry your earlier text into the next one"));
}

#[test]
fn af8_the_brief_asks_for_chances_met_in_this_session() {
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&setup(), "7", role);
        assert!(
            text.contains("or you see how one could serve better (a missing tool, steps that could be one call, a misleading label), call `feedback_draft`"),
            "{role:?}"
        );
        assert!(text.contains("one item per paragraph"), "{role:?}");
    }
}

#[test]
fn af22_a_launch_with_no_choice_made_has_no_reporting_clause() {
    let s = setup();
    for role in [Role::Agent, Role::Door, Role::Scout] {
        s.launcher()
            .prepare(folders(&s.dir), "7", "1", &s.cwd, None, role)
            .unwrap();
        let text = std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap();
        assert!(!text.contains("feedback_draft"), "{role:?}");
        assert!(!text.contains("## Reporting to roundup"), "{role:?}");
    }
}

#[test]
fn af22_a_launch_with_reports_on_keeps_the_reporting_clause() {
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&setup(), "7", role);
        assert!(text.contains("## Reporting to roundup"), "{role:?}");
        assert!(text.contains("call `feedback_draft`"), "{role:?}");
    }
}
