use crate::handoff::*;
use contracts::agent::Order;

fn order() -> Order {
    Order::Work {
        title: Some("Migrate".into()),
        ask: "migrate the data".into(),
        done: Some("it is migrated".into()),
        limits: vec!["no deploy".into()],
    }
}

#[test]
fn pu11_the_brief_sections_come_in_order() {
    let order = order();
    let text = brief_text(&Brief {
        order: Some(&order),
        todos: &[(3, "run migration 7".into())],
        pads: &[("plan".into(), "in the Project".into())],
        changed: Some(" a.rs | 2 +-\n"),
        unread: &[(9, "- Agent x (Note): hi".into())],
    });
    let at = |head: &str| text.find(&format!("## {head}")).unwrap();
    assert!(
        at("Work order") < at("Todos")
            && at("Todos") < at("Pads")
            && at("Pads") < at("Changed files")
            && at("Changed files") < at("Unread Messages")
    );
    assert!(text.contains("Limit: no deploy") && !text.contains("cut here"));
}

#[test]
fn pu11_the_cut_never_splits_a_character() {
    let order = order();
    let todos: Vec<(u32, String)> = (1..=5000).map(|id| (id, "é".repeat(20))).collect();
    let text = brief_text(&Brief {
        order: Some(&order),
        todos: &todos,
        pads: &[("plan".into(), "in the Project".into())],
        changed: None,
        unread: &[(70000, "- Agent x (Note): hi".into())],
    });
    assert!(text.len() <= NOTE_MAX, "{}", text.len());
    assert!(text.contains("cut here") && text.contains("#70000") && text.contains("more"));
    assert!(text.contains("pad_list"));
    let long = Order::Work {
        title: None,
        ask: "é".repeat(NOTE_MAX),
        done: None,
        limits: Vec::new(),
    };
    let clipped = brief_text(&Brief {
        order: Some(&long),
        todos: &[],
        pads: &[],
        changed: None,
        unread: &[],
    });
    assert!(clipped.len() <= NOTE_MAX && clipped.contains("cut here"));
}

#[test]
fn pu13_the_switch_prompt_is_at_most_32_kb_for_a_note_and_for_a_brief() {
    let big = "é".repeat(60_000);
    let note = switch_prompt("note-w", "w", &big);
    let brief = switch_prompt("note-w", "w", &format!("{BRIEF_HEAD}{big}"));

    assert!(note.len() <= NOTE_MAX, "{}", note.len());
    assert!(brief.len() <= NOTE_MAX, "{}", brief.len());
    assert!(note.contains("cut here") && brief.contains("cut here"));
    assert!(brief.contains("It left no note"));
    assert!(!note.contains("It left no note"));
}
