use gpu_terminal_engine::{
    EditingKey, EngineError, FontConfig, GpuTerminal, GpuTerminalSession, KeyAction, MacKeyEvent,
    Mods, MouseAction, MouseButton, Size, SurfaceRect, TerminalEngineEvent, default_theme_palette,
    keys,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const MOUSE_REPORTING: &[u8] = b"\x1b[?1003h\x1b[?1006h";

fn terminal(cols: u16, rows: u16) -> Result<GpuTerminal, EngineError> {
    let terminal = GpuTerminal::new_headless(
        Size { cols, rows },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    let mut drawing = terminal.drawing();
    let rect = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: f64::from(cols) * 12.0 + 32.0,
        height: f64::from(rows) * 24.0 + 32.0,
    };
    let _ = drawing.set_rect(rect, 2.0, true)?;
    drawing.resize(Size { cols, rows })?;
    drop(drawing);
    Ok(terminal)
}

struct Pointer<'t> {
    terminal: &'t GpuTerminal,
    mods: Mods,
    clicks: isize,
    button: MouseButton,
}

impl<'t> Pointer<'t> {
    fn new(terminal: &'t GpuTerminal) -> Self {
        Self {
            terminal,
            mods: 0,
            clicks: 1,
            button: MouseButton::Left,
        }
    }

    fn send(
        &self,
        action: MouseAction,
        (col, row): (f32, f32),
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        let mut session = self.terminal.session();
        let metrics = session.cell_metrics();
        let dpr = metrics.dpr.max(1.0);
        let x = (6.0 * dpr).round() + (col + 0.5) * metrics.cell_width_px.round().max(1.0);
        let y = (3.0 * dpr).round() + (row + 0.5) * metrics.cell_height_px.round().max(1.0);
        session.handle_mouse_event(action, Some(self.button), self.mods, x, y, self.clicks)
    }

    fn click(&self, at: (f32, f32)) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        let mut events = self.send(MouseAction::Press, at)?;
        events.extend(self.send(MouseAction::Release, at)?);
        Ok(events)
    }

    fn drag(&self, from: (f32, f32), to: (f32, f32)) -> TestResult {
        self.send(MouseAction::Press, from)?;
        self.send(MouseAction::Motion, to)?;
        self.send(MouseAction::Release, to)?;
        Ok(())
    }
}

fn highlight(terminal: &GpuTerminal) -> Result<Vec<(usize, usize, usize)>, EngineError> {
    let frame = terminal.session().frame()?;
    Ok(frame
        .rows_data
        .iter()
        .enumerate()
        .filter_map(|(row, data)| {
            let selected = |cell: &gpu_renderer::RenderCell| {
                cell.flags.contains(gpu_renderer::CellFlags::SELECTED)
            };
            let first = data.cells.iter().position(selected)?;
            let last = data.cells.iter().rposition(selected)?;
            Some((row, first, last))
        })
        .collect())
}

fn write(terminal: &GpuTerminal, bytes: &[u8]) {
    terminal.session().write(bytes);
}

fn copied(terminal: &GpuTerminal) -> String {
    terminal.session().selection()
}

const LINK_ROW: &[u8] = b"\x1b[2J\x1b[Hone\r\nsee https://example.com/a-page now\r\nthree\r\nfour";

fn reporting_with_dragged_link() -> Result<GpuTerminal, Box<dyn std::error::Error>> {
    let terminal = terminal(40, 6)?;
    write(&terminal, MOUSE_REPORTING);
    write(&terminal, LINK_ROW);
    Pointer::new(&terminal).drag((4.0, 1.0), (24.0, 1.0))?;
    assert_eq!(copied(&terminal), "https://example.com/a");
    assert_eq!(highlight(&terminal)?, vec![(1, 4, 24)]);
    Ok(terminal)
}

#[test]
fn gt45_text_erased_or_replaced_under_a_highlight_takes_it_away() -> TestResult {
    for change in [
        "\x1b[2;1H\x1b[2K",
        "\x1b[2;1Hsome other words stand on this row now",
        "\x1b[?1049h",
    ] {
        let terminal = reporting_with_dragged_link()?;
        write(&terminal, change.as_bytes());
        assert_eq!(highlight(&terminal)?, vec![], "{change:?}");
        assert_eq!(copied(&terminal), "", "{change:?}");
    }
    Ok(())
}

#[test]
fn gt45_the_highlight_moves_with_its_text() -> TestResult {
    let terminal = terminal(10, 4)?;
    write(&terminal, b"abcdefghijklmno\r\nnext");
    Pointer::new(&terminal).drag((8.0, 0.0), (2.0, 1.0))?;
    terminal.drawing().resize(Size { cols: 20, rows: 4 })?;
    write(&terminal, b"\r\nr2\r\nr3\r\nr4");
    let _ = terminal.session().scroll(-1);
    assert_eq!(highlight(&terminal)?, vec![(0, 8, 12)]);
    assert_eq!(copied(&terminal), "ijklm");
    Ok(())
}

#[test]
fn gt45_a_repaint_still_open_keeps_the_highlight() -> TestResult {
    let terminal = reporting_with_dragged_link()?;
    write(&terminal, b"\x1b[?2026h\x1b[2J");
    assert_eq!(highlight(&terminal)?, vec![(1, 4, 24)]);
    assert_eq!(copied(&terminal), "https://example.com/a");
    write(&terminal, LINK_ROW);
    write(&terminal, b"\x1b[?2026l");
    assert_eq!(highlight(&terminal)?, vec![(1, 4, 24)]);
    Ok(())
}

#[test]
fn gt46_a_click_off_the_link_ends_it_under_mouse_reporting() -> TestResult {
    let terminal = reporting_with_dragged_link()?;
    Pointer::new(&terminal).click((30.0, 4.0))?;
    assert_eq!(highlight(&terminal)?, vec![]);
    Ok(())
}

#[test]
fn gt46_typing_ends_the_highlight() -> TestResult {
    type Typing = fn(&mut GpuTerminalSession) -> Result<(), EngineError>;
    let press = |action| {
        move |session: &mut GpuTerminalSession| {
            session.handle_key_event(action, keys::GHOSTTY_KEY_A, 0, Some("a"), Some(97))
        }
    };
    let typings: [(&str, Typing); 4] = [
        ("half-typed character", |session| {
            session.set_preedit("\u{b4}");
            Ok(())
        }),
        ("composed text", |session| {
            let _ = session.commit_text("\u{65e5}");
            Ok(())
        }),
        ("editing key", |session| {
            let _ = session.handle_mac_key(MacKeyEvent {
                key: EditingKey::Enter,
                ctrl: false,
                alt: false,
                shift: true,
                meta: false,
                composing: false,
            });
            Ok(())
        }),
        ("paste", |session| session.paste("text").map(drop)),
    ];
    for (name, typing) in typings {
        let terminal = reporting_with_dragged_link()?;
        typing(&mut terminal.session())?;
        assert_eq!(highlight(&terminal)?, vec![], "{name}");
    }

    let terminal = reporting_with_dragged_link()?;
    write(&terminal, b"\x1b[>3u");
    press(KeyAction::Release)(&mut terminal.session())?;
    assert_eq!(highlight(&terminal)?, vec![(1, 4, 24)]);
    press(KeyAction::Press)(&mut terminal.session())?;
    assert_eq!(highlight(&terminal)?, vec![]);
    Ok(())
}

#[test]
fn gt46_a_right_click_and_a_hover_keep_the_highlight() -> TestResult {
    let terminal = reporting_with_dragged_link()?;
    for (action, button) in [
        (MouseAction::Press, Some(MouseButton::Right)),
        (MouseAction::Release, Some(MouseButton::Right)),
        (MouseAction::Motion, None),
    ] {
        let _ = terminal
            .session()
            .handle_mouse_event(action, button, 0, 60.0, 100.0, 1)?;
    }
    assert_eq!(highlight(&terminal)?, vec![(1, 4, 24)]);
    Ok(())
}

#[test]
fn gt46_a_click_in_the_padding_ends_the_highlight() -> TestResult {
    let terminal = terminal(20, 4)?;
    write(&terminal, b"alpha beta");
    let pointer = Pointer::new(&terminal);
    pointer.drag((0.0, 0.0), (4.0, 0.0))?;
    assert_eq!(copied(&terminal), "alpha");
    pointer.click((-1.0, 1.0))?;
    assert_eq!(highlight(&terminal)?, vec![]);
    Ok(())
}

#[test]
fn gt47_a_drag_over_blank_rows_leaves_nothing() -> TestResult {
    let terminal = terminal(20, 4)?;
    write(&terminal, b"alpha beta");
    for last_row in [2.0, 3.0] {
        Pointer::new(&terminal).drag((2.0, 2.0), (12.0, last_row))?;
        assert_eq!(copied(&terminal), "", "{last_row}");
        assert_eq!(highlight(&terminal)?, vec![], "{last_row}");
    }
    Ok(())
}

#[test]
fn gt47_a_wrapped_line_copies_as_one_line() -> TestResult {
    let terminal = terminal(10, 4)?;
    write(&terminal, b"abcdefghijklmno");
    Pointer::new(&terminal).drag((0.0, 0.0), (4.0, 1.0))?;
    assert_eq!(copied(&terminal), "abcdefghijklmno");
    Ok(())
}

#[test]
fn gt47_a_wide_character_is_marked_and_copied_whole() -> TestResult {
    let terminal = terminal(20, 4)?;
    write(&terminal, "ab\u{65e5}\u{672c}cd".as_bytes());
    Pointer::new(&terminal).drag((3.0, 0.0), (4.0, 0.0))?;
    assert_eq!(copied(&terminal), "\u{65e5}\u{672c}");
    assert_eq!(highlight(&terminal)?, vec![(0, 2, 5)]);
    Ok(())
}

#[test]
fn gt48_a_drag_keeps_its_start_when_history_is_cleared() -> TestResult {
    let terminal = terminal(8, 4)?;
    write(&terminal, b"r0\r\nr1\r\nr2\r\nr3\r\nstart\r\nafter");
    let pointer = Pointer::new(&terminal);
    pointer.send(MouseAction::Press, (0.0, 2.0))?;
    write(&terminal, b"\x1b[3J");
    pointer.send(MouseAction::Motion, (4.0, 2.0))?;
    assert_eq!(copied(&terminal), "start");
    Ok(())
}

#[test]
fn gt48_a_drag_held_past_the_edge_scrolls_a_row_at_a_time() -> TestResult {
    let terminal = terminal(8, 4)?;
    write(&terminal, b"r0\r\nr1\r\nr2\r\nr3\r\nr4\r\nr5");
    let pointer = Pointer::new(&terminal);
    pointer.send(MouseAction::Press, (1.0, 3.0))?;
    pointer.send(MouseAction::Motion, (0.0, -2.0))?;
    assert_eq!(copied(&terminal), "r2\nr3\nr4\nr5");
    assert!(terminal.session().drags_past_edge());
    assert!(terminal.session().scroll_past_edge().is_some());
    assert_eq!(copied(&terminal), "r1\nr2\nr3\nr4\nr5");
    assert!(terminal.session().scroll_past_edge().is_some());
    assert!(terminal.session().scroll_past_edge().is_none());
    pointer.send(MouseAction::Release, (0.0, -2.0))?;
    assert!(!terminal.session().drags_past_edge());
    Ok(())
}

#[test]
fn gt48_a_lost_release_does_not_leave_the_drag_going() -> TestResult {
    let terminal = terminal(20, 4)?;
    write(&terminal, b"alpha beta");
    let pointer = Pointer::new(&terminal);
    pointer.send(MouseAction::Press, (0.0, 0.0))?;
    pointer.send(MouseAction::Motion, (4.0, 0.0))?;
    let _ = terminal
        .session()
        .handle_mouse_event(MouseAction::Motion, None, 0, 60.0, 10.0, 1)?;
    pointer.send(MouseAction::Motion, (9.0, 0.0))?;
    assert_eq!(copied(&terminal), "alpha");
    Ok(())
}

#[test]
fn gt49_the_program_hears_no_release_of_a_drag_it_never_saw_start() -> TestResult {
    let terminal = terminal(40, 4)?;
    write(&terminal, MOUSE_REPORTING);
    write(&terminal, b"https://example.com/page");
    let pointer = Pointer::new(&terminal);
    pointer.send(MouseAction::Press, (0.0, 0.0))?;
    pointer.send(MouseAction::Motion, (9.0, 0.0))?;
    let _ = terminal
        .session()
        .handle_mouse_event(MouseAction::Motion, None, 0, 60.0, 10.0, 1)?;
    let events = pointer.send(MouseAction::Release, (9.0, 0.0))?;
    let reported = |event: &TerminalEngineEvent| matches!(event, TerminalEngineEvent::Input { .. });
    assert!(!events.iter().any(reported));
    Ok(())
}

#[test]
fn gt48_a_drag_above_the_top_still_selects() -> TestResult {
    let terminal = terminal(8, 4)?;
    write(&terminal, b"r0\r\nr1\r\nr2");
    let pointer = Pointer::new(&terminal);
    pointer.send(MouseAction::Press, (1.0, 2.0))?;
    pointer.send(MouseAction::Motion, (-3.0, -3.0))?;
    assert_eq!(copied(&terminal), "r0\nr1\nr2");
    Ok(())
}

#[test]
fn gt49_shift_drag_selects_under_mouse_reporting() -> TestResult {
    let terminal = terminal(20, 4)?;
    write(&terminal, MOUSE_REPORTING);
    write(&terminal, b"alpha beta");
    let mut pointer = Pointer::new(&terminal);
    pointer.mods = keys::GHOSTTY_MODS_SHIFT;
    let _ = terminal.session().drain_events();
    let mut events = pointer.send(MouseAction::Press, (0.0, 0.0))?;
    events.extend(pointer.send(MouseAction::Motion, (4.0, 0.0))?);
    events.extend(pointer.send(MouseAction::Release, (4.0, 0.0))?);
    let reported = |event: &TerminalEngineEvent| matches!(event, TerminalEngineEvent::Input { .. });
    assert!(!events.iter().any(reported));
    assert_eq!(copied(&terminal), "alpha");
    Ok(())
}

#[test]
fn gt55_option_drag_starts_a_selection_under_mouse_reporting() -> TestResult {
    let terminal = terminal(20, 4)?;
    write(&terminal, MOUSE_REPORTING);
    write(&terminal, b"alpha beta");
    let mut pointer = Pointer::new(&terminal);
    pointer.mods = keys::GHOSTTY_MODS_ALT;
    let _ = terminal.session().drain_events();
    let mut events = Vec::new();
    for (from, to) in [(0.0, 4.0), (6.0, 9.0)] {
        events.extend(pointer.send(MouseAction::Press, (from, 0.0))?);
        events.extend(pointer.send(MouseAction::Motion, (to, 0.0))?);
        events.extend(pointer.send(MouseAction::Release, (to, 0.0))?);
    }
    let reported = |event: &TerminalEngineEvent| matches!(event, TerminalEngineEvent::Input { .. });
    assert!(!events.iter().any(reported));
    assert_eq!(copied(&terminal), "beta");
    Ok(())
}

#[test]
fn gt56_a_right_click_on_the_highlight_stays_with_the_menu() -> TestResult {
    let terminal = reporting_with_dragged_link()?;
    let _ = terminal.session().drain_events();
    let mut pointer = Pointer::new(&terminal);
    pointer.button = MouseButton::Right;
    let reported = |col: f32| -> Result<bool, EngineError> {
        Ok(pointer
            .click((col, 1.0))?
            .iter()
            .any(|event| matches!(event, TerminalEngineEvent::Input { .. })))
    };
    assert!(!reported(4.0)?);
    assert!(!reported(24.0)?);
    assert!(reported(3.0)?);
    assert!(reported(25.0)?);
    assert_eq!(copied(&terminal), "https://example.com/a");
    Ok(())
}
