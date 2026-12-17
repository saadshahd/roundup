use std::error::Error;

use ghostty_vt::{
    ProgramStatus, ProgramStatusKind, ProgramStatusState, PromptKind, SemanticPromptEvent,
    SemanticPromptKind, Terminal,
};
use gpu_terminal_engine::turns_ux::SemanticTurnTracker;
use gpu_terminal_engine::turns_ux::projection::{VisualRow, resolve_visual_viewport_top};
use gpu_terminal_engine::{
    ClipboardWriteEvent, PrintedLink, ProgramStatusEvent, ScrollRange, TerminalEngineEvent,
    TerminalEvent, ViewRows,
};

fn prompt_event(kind: SemanticPromptKind, exit_code: Option<i32>) -> SemanticPromptEvent {
    SemanticPromptEvent {
        kind,
        prompt_kind: PromptKind::Primary,
        exit_code,
        command: String::new(),
        error: String::new(),
    }
}

#[test]
fn gt5_engine_event_maps_to_host_event_and_program_status() {
    let status = ProgramStatusEvent::from(ProgramStatus {
        state: ProgramStatusState::Working,
        kind: ProgramStatusKind::Permission,
        progress: Some(50),
        id: "p1".to_owned(),
        app: "claude".to_owned(),
        title: "Need tool".to_owned(),
        message: "Approve?".to_owned(),
    });
    assert_eq!(status.state, "working");
    assert_eq!(status.kind, "permission");

    assert!(matches!(
        TerminalEngineEvent::Input {
            bytes: b"ls\n".to_vec(),
            user_input: true,
        }
        .to_host_event(),
        Some(TerminalEvent::Input {
            user_input: true,
            ..
        })
    ));
    assert!(matches!(
        TerminalEngineEvent::Link(PrintedLink::Url {
            url: "https://example.com".to_owned(),
        })
        .to_host_event(),
        Some(TerminalEvent::Link { .. })
    ));
    assert_eq!(
        TerminalEngineEvent::Frame.to_host_event(),
        Some(TerminalEvent::Frame)
    );
    assert!(matches!(
        TerminalEngineEvent::Rows(ViewRows {
            height: 20.0,
            count: 10,
            cursor: Some(2),
        })
        .to_host_event(),
        Some(TerminalEvent::Rows(_))
    ));
    assert_eq!(
        TerminalEngineEvent::Scroll(ScrollRange {
            visible_rows: 24,
            total_rows: 40,
        })
        .to_host_event(),
        Some(TerminalEvent::Scroll)
    );
    assert_eq!(
        TerminalEngineEvent::Focus(true).to_host_event(),
        Some(TerminalEvent::Focus(true))
    );
    assert_eq!(
        TerminalEngineEvent::Title("t".to_owned()).to_host_event(),
        None
    );
    assert_eq!(
        TerminalEngineEvent::Pwd("/tmp".to_owned()).to_host_event(),
        None
    );
    assert_eq!(
        TerminalEngineEvent::ProgramStatus(status).to_host_event(),
        None
    );
    assert_eq!(
        TerminalEngineEvent::ClipboardWrite(ClipboardWriteEvent {
            location: "c".to_owned(),
            mime: "text/plain".to_owned(),
            data: b"hi".to_vec(),
        })
        .to_host_event(),
        None
    );
}

#[test]
fn gt5_semantic_turns_fold_projection_copy_sticky_and_minimap() -> Result<(), Box<dyn Error>> {
    let mut term = Terminal::new(80, 6, Some(200))?;
    let mut tracker = SemanticTurnTracker::new();
    tracker.record_osc7("file://localhost/tmp/project");

    tracker.apply_semantic_prompt(&term, &prompt_event(SemanticPromptKind::PromptStart, None));
    term.vt_write(b"$ ");
    tracker.apply_semantic_prompt(&term, &prompt_event(SemanticPromptKind::InputStart, None));
    term.vt_write(b"echo hello\r\n");
    tracker.apply_semantic_prompt(&term, &prompt_event(SemanticPromptKind::OutputStart, None));
    term.vt_write(b"line 1\r\nline 2\r\nline 3\r\nline 4\r\nline 5\r\nline 6\r\n");
    let working = ProgramStatusEvent::from(ProgramStatus {
        state: ProgramStatusState::Working,
        kind: ProgramStatusKind::None,
        progress: Some(75),
        id: "t1".to_owned(),
        app: "cargo".to_owned(),
        title: "build".to_owned(),
        message: "compiling".to_owned(),
    });
    tracker.record_program_status(&working);
    tracker.apply_semantic_prompt(
        &term,
        &prompt_event(SemanticPromptKind::CommandEnd, Some(0)),
    );

    tracker.apply_semantic_prompt(&term, &prompt_event(SemanticPromptKind::PromptStart, None));
    term.vt_write(b"$ ");
    tracker.apply_semantic_prompt(&term, &prompt_event(SemanticPromptKind::InputStart, None));
    term.vt_write(b"pwd\r\n");
    tracker.apply_semantic_prompt(&term, &prompt_event(SemanticPromptKind::OutputStart, None));
    term.vt_write(b"/tmp/project\r\n");
    tracker.apply_semantic_prompt(
        &term,
        &prompt_event(SemanticPromptKind::CommandEnd, Some(0)),
    );
    tracker.prune_evicted();

    let turns = tracker.semantic_turns(&term);
    assert_eq!(turns.len(), 2);
    assert_eq!(
        turns.first().and_then(|t| t.cwd.as_deref()),
        Some("/tmp/project")
    );
    assert_eq!(turns.first().and_then(|t| t.exit_code), Some(0));
    assert_eq!(tracker.rows(&term).len(), 2);
    assert_eq!(tracker.turn_start_row(0), Some(0));

    let copied = tracker.copy_turn_output(&term, 0).unwrap_or_default();
    assert!(copied.contains("line 1"));

    let sel0 = tracker.select_turn(0, false, &term);
    let sel_ext = tracker.select_turn(1, true, &term);
    assert!(sel0.is_some());
    assert!(sel_ext.is_some_and(|r| r.last_row >= r.first_row));

    let sticky = tracker.sticky_turn_header(&term, None);
    let _ = sticky;

    assert!(!tracker.has_folded_turns());
    assert!(tracker.toggle_turn_fold(0));
    assert!(tracker.has_folded_turns());
    assert_eq!(tracker.folded_turns(), vec![0]);

    let proj = tracker.visual_projection(&term);
    assert!(proj.has_folds());
    assert!(proj.total_visual_rows() > 0);
    assert!(matches!(proj.row_at(0), Some(VisualRow::FoldedTurn { .. })));
    let vis_of_second = proj.phys_to_vis(turns.get(1).map_or(0, |t| t.start_row));
    let _ = proj.vis_to_phys(vis_of_second);
    if let Some(first_turn) = turns.first() {
        let (s, e) = proj.turn_visual_span(first_turn);
        assert!(e >= s);
    }
    let vp_top = resolve_visual_viewport_top(&proj, &term, 6, Some(0));
    assert_eq!(vp_top, 0);

    let minimap = tracker.turn_minimap(&term, Some(0));
    assert_eq!(minimap.entries.len(), 2);

    tracker.set_turn_folded(0, false);
    assert!(!tracker.has_folded_turns());
    Ok(())
}
