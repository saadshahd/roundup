use std::collections::BTreeMap;
use std::error::Error;

use gpu_terminal_engine::{
    CellMetrics, EditingKey, FrameBridge, GhosttyBackend, KeyAction, MacKeyEvent, MouseAction,
    MouseButton, NoSuffixes, Screen, TerminalEngineEvent, default_theme_palette, keys,
};

fn test_metrics() -> CellMetrics {
    CellMetrics {
        cell_width_px: 10.0,
        cell_height_px: 20.0,
        baseline_px: 15.0,
        underline_offset_px: 17.0,
        underline_thickness_px: 1.0,
        strikethrough_offset_px: 10.0,
        dpr: 1.0,
    }
}

#[test]
fn gt1_gt4_gt6_backend_lifecycle_input_selection_scroll_and_turns() -> Result<(), Box<dyn Error>> {
    let mut b = GhosttyBackend::new(80, 6)?;
    let _ = b.terminal();
    let _ = b.terminal_mut();
    b.set_clipboard_read_provider(None);
    b.set_suffix_source(Box::new(NoSuffixes));
    b.set_object_links(true);
    b.set_pixel_geometry(800, 120, 10, 20);
    b.set_padding_px(4, 4, 4, 4);
    assert_eq!(b.theme(), &default_theme_palette());
    assert!(b.font().size_pt > 0.0);
    assert!(b.is_focused());
    assert!(b.is_at_bottom());
    assert!(!b.is_mouse_tracking());

    let mut pics = BTreeMap::new();
    pics.insert("p1".to_owned(), "/tmp/pic.png".to_owned());
    b.set_pictures(Some(&pics));
    let _ = b.pictures();
    assert_eq!(b.resolve_picture_path("p1"), Some("/tmp/pic.png"));

    let write_events = b.write_and_collect(
        b"\x1b]0;my-title\x07\x1b]7;file://localhost/tmp/work\x07\x1b]133;A\x07$ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07line1\r\nline2\r\nline3\r\nline4\r\nline5\r\nline6\r\nhttps://example.com\r\n\x1b]133;D;0\x07",
    );
    assert!(!write_events.is_empty());
    assert_eq!(b.title(), "my-title");
    assert_eq!(b.pwd(), "/tmp/work");
    assert!(b.program_status().is_none());
    assert!(b.last_clipboard_write().is_none());
    assert!(b.drain_events().is_empty());

    let range = b.scroll_range();
    assert!(range.total_rows >= range.visible_rows);
    let place = b.scroll_place();
    if let Some(p) = place {
        let _ = b.restore_scroll(&p);
    }

    let _ = b.link_at(0, 0);
    let _ = b.play_lines(&["echo hi".to_owned()]);
    assert!(!b.turns().is_empty());
    assert!(!b.semantic_turns().is_empty());
    let _ = b.copy_turn_output(0);
    let _ = b.sticky_turn_header();
    assert!(!b.turn_minimap().entries.is_empty());
    let _ = b.select_turn(0, false);
    assert!(b.selected_turn_range().is_some());
    assert!(b.jump_to_turn(0));
    assert!(b.toggle_turn_fold(0));
    assert_eq!(b.folded_turns(), vec![0]);
    b.set_turn_folded(0, false);
    assert!(b.folded_turns().is_empty());

    let key_ev = b.handle_key_event(KeyAction::Press, keys::GHOSTTY_KEY_ENTER, 0, None, None)?;
    assert!(
        key_ev
            .iter()
            .any(|e| matches!(e, TerminalEngineEvent::Input { .. }))
    );
    let user_ev = b.send_user_input(b"abc".to_vec());
    assert_eq!(user_ev.len(), 1);
    let mac_ev = b.handle_mac_key(MacKeyEvent {
        key: EditingKey::Backspace,
        alt: true,
        meta: false,
        ctrl: false,
        shift: false,
        composing: false,
    });
    assert_eq!(mac_ev.len(), 1);
    let _ = b.handle_mouse_event(MouseAction::Press, Some(MouseButton::Left), 0, 10.0, 10.0)?;
    let _ = b.paste("hello")?;

    let _ = b.begin_selection(10.0, 10.0, 1);
    let _ = b.extend_selection(40.0, 10.0);
    let _ = b.end_selection();

    b.resize_grid(90, 8)?;
    assert_eq!(b.cols(), 90);
    assert_eq!(b.rows(), 8);

    b.reset();
    assert!(b.turns().is_empty());

    let custom = GhosttyBackend::with_scrollback(40, 4, Some(100))?;
    assert_eq!(custom.cols(), 40);
    Ok(())
}

#[test]
fn gt1_gt6_frame_bridge_syncs_normal_and_folded_snapshots() -> Result<(), Box<dyn Error>> {
    let mut b = GhosttyBackend::new(40, 6)?;
    b.write_and_collect(
        b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07a\r\nb\r\nc\r\n\x1b]133;D;0\x07",
    );
    let mut bridge = FrameBridge::new()?;
    let metrics = test_metrics();
    let snap = bridge.sync(&mut b, metrics)?;
    assert_eq!(snap.cols, 40);
    assert_eq!(snap.rows, 6);
    assert_eq!(bridge.snapshot().cols, 40);

    bridge.invalidate();
    let _ = bridge.sync(&mut b, metrics)?;

    assert!(b.toggle_turn_fold(0));
    let folded_snap = bridge.sync(&mut b, metrics)?;
    assert_eq!(folded_snap.rows, 6);
    Ok(())
}
