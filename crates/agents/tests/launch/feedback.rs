use super::*;

#[test]
fn af3_the_brief_names_the_draft_tool_and_its_content() {
    let s = setup();
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&s, "7", role);
        assert!(text.contains("call `feedback_draft`"), "{role:?}");
        assert!(
            text.contains(
                "which roundup tool, hook or App action failed, its error text and what you were doing"
            ),
            "{role:?}"
        );
        assert!(text.contains("roundup tool, a roundup hook or the App fails or misbehaves"));
    }
}

#[test]
fn af3_the_brief_excludes_project_code_failures() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains(
        "A failure of your own project's code (its build, tests or commands) gets no draft"
    ));
}

#[test]
fn af4_the_brief_tells_the_agent_to_search_open_issues_first() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains(
        "search the open Issues on saadshahd/roundup with your own tools; when one matches, pass its number as `issue`"
    ));
}

#[test]
fn af7_the_brief_names_friction_and_suggestions_for_three_readers() {
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&setup(), "7", role);
        assert!(text.contains("costs you extra steps, confuses you or lacks what the task needed"));
        assert!(text.contains("what happened, what you were doing and the change you suggest"));
        for reader in ["(UX)", "(DX)", "(AX)"] {
            assert!(text.contains(reader), "{role:?} {reader}");
        }
    }
}

#[test]
fn af7_the_brief_limits_suggestions_to_friction_met() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(text.contains(
        "only from friction you met in this session's work, never a wish list or a suggestion about your own project's code"
    ));
}

#[test]
fn af7_the_brief_carries_the_earlier_draft_into_the_next_call() {
    let text = brief(&setup(), "7", Role::Agent);
    assert!(
        text.contains("carry your earlier draft text and the new item together in the next call")
    );
}
