//! Unit tests. Run with:
//!
//! ```sh
//! GHOSTTY_VT_LIB_DIR=…/zig-out/lib cargo test -p ghostty-vt
//! ```

use std::cell::RefCell;
use std::rc::Rc;

use ghostty_vt::{
    ClipboardLocation, ClipboardWriteResult, ColorScheme, Dirty, EXTRAS_NONE, Effects, Format,
    Formatter, GHOSTTY_KEY_A, GHOSTTY_KEY_C, GHOSTTY_MODS_CTRL, KeyEncoder, KeyEvent, MouseEncoder,
    MouseFormat, Paste, ProgramStatusState, RenderState, Search, SemanticPromptKind, Terminator,
    TrackingMode, UnknownKind, Wide, paste_encode, paste_is_safe,
};
use ghostty_vt::{Mode, MouseAction, MouseButton, PointTag, Rgb, Terminal};

#[allow(clippy::unwrap_used)]
fn terminal() -> Terminal {
    Terminal::new(20, 6, None).unwrap()
}

type SemanticEvents = std::rc::Rc<std::cell::RefCell<Vec<(SemanticPromptKind, Option<i32>)>>>;

fn write(t: &mut Terminal, s: &str) {
    t.vt_write(s.as_bytes());
}

// --- VT write + RenderState ----------------------------------------------

#[test]
fn t_render_ascii_and_rgb_sgr() {
    let mut t = terminal();
    write(&mut t, "Hello, \x1b[31mred\x1b[0m");
    write(&mut t, "\r\n\x1b[38;2;10;20;30mtruecolor");

    let mut state = RenderState::new().unwrap();
    state.update(&t).unwrap();
    assert_eq!(state.dirty(), Dirty::Full);

    let rows = state.rows().unwrap();
    let colors = state.colors().unwrap();
    let cells = &rows[0].cells;
    let text: String = cells.iter().map(|c| c.text.as_str()).collect::<String>();
    assert_eq!(text, "Hello, red");
    // Default cells carry no foreground of their own.
    assert_eq!(cells[0].fg, None);
    // SGR 31 resolves through the active palette.
    assert_eq!(cells[7].fg, Some(colors.palette[1]));

    // Direct RGB is passed through unchanged.
    let cells2 = &rows[1].cells;
    assert_eq!(cells2[0].fg, Some(Rgb::new(10, 20, 30)));
}

#[test]
fn t_render_wide_cjk_and_zwj_graphemes() {
    let mut t = terminal();
    // Enable grapheme clustering explicitly so cluster layout is defined.
    t.set_mode(Mode::GraphemeCluster, true).unwrap();
    // 漢字 = two wide chars; 👨‍👩‍👧 = ZWJ family emoji (4 codepoints).
    write(&mut t, "漢字\r\n👨‍👩‍👧");

    let mut state = RenderState::new().unwrap();
    state.update(&t).unwrap();
    let rows = state.rows().unwrap();

    let row0: String = rows[0].cells.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(row0, "漢字");
    assert_eq!(rows[0].cells[0].wide, Wide::Wide);
    assert_eq!(rows[0].cells[1].wide, Wide::SpacerTail);
    assert_eq!(rows[0].cells[2].wide, Wide::Wide);
    assert_eq!(rows[0].cells[3].wide, Wide::SpacerTail);

    // The ZWJ sequence renders as one grapheme cluster of 5 codepoints
    // (man, ZWJ, woman, ZWJ, girl).
    let family = rows[1]
        .cells
        .iter()
        .find(|c| c.graphemes > 1)
        .expect("ZWJ cluster cell");
    assert_eq!(family.graphemes, 5);
    assert!(family.text.contains('\u{200D}'));
}

#[test]
fn t_render_cursor_after_write() {
    let mut t = terminal();
    write(&mut t, "abc");
    let cursor = t.cursor().unwrap();
    assert_eq!(cursor.x, 3);
    assert_eq!(cursor.y, 0);
    assert!(cursor.visible);

    write(&mut t, "\r\nline");
    let cursor = t.cursor().unwrap();
    assert_eq!(cursor.x, 4);
    assert_eq!(cursor.y, 1);
}

#[test]
fn t_render_dirty_and_row_flags() {
    let mut t = terminal();
    let mut state = RenderState::new().unwrap();
    state.update(&t).unwrap();
    assert_eq!(state.dirty(), Dirty::Full);
    let ids: Vec<_> = state.rows().unwrap().iter().map(|r| r.id).collect();

    write(&mut t, "x");
    state.update(&t).unwrap();
    // Any terminal change is a full rebuild: every row is flagged.
    assert_eq!(state.dirty(), Dirty::Full);
    let rows = state.rows().unwrap();
    assert!(rows.iter().all(|r| r.dirty));
    assert_eq!(rows[0].viewport_y, 0);
    // Row identity survives an update.
    assert_eq!(rows[1].id, ids[1]);
    assert_eq!(rows[5].id, ids[5]);

    // clean() consumes the flags: rendering can be skipped.
    state.clean().unwrap();
    assert_eq!(state.dirty(), Dirty::False);
    assert!(state.rows().unwrap().iter().all(|r| !r.dirty));
}

// --- Effects -------------------------------------------------------------

#[test]
fn t_effects_write_pty_captures_da1_reply() {
    let captured: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = captured.clone();
    let mut t = terminal();
    t.set_effects(
        Effects {
            write_pty: Some(Box::new(move |data| {
                sink.borrow_mut().extend_from_slice(data);
            })),
            ..Effects::default()
        },
        0,
    )
    .unwrap();

    // DA1 query: the library answers with its default attributes.
    write(&mut t, "\x1b[c");
    assert_eq!(String::from_utf8_lossy(&captured.borrow()), "\x1b[?62;22c");
}

#[test]
fn t_effects_osc_0_title_osc_7_pwd() {
    let titles: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let pwds: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let (t1, p1) = (titles.clone(), pwds.clone());
    let mut t = terminal();
    t.set_effects(
        Effects {
            title_changed: Some(Box::new(move |title| {
                t1.borrow_mut().push(title.to_owned())
            })),
            pwd_changed: Some(Box::new(move |pwd| p1.borrow_mut().push(pwd.to_owned()))),
            ..Effects::default()
        },
        0,
    )
    .unwrap();

    write(&mut t, "\x1b]0;my title\x07");
    write(&mut t, "\x1b]7;file:///tmp/work\x07");
    assert_eq!(titles.borrow().last().map(String::as_str), Some("my title"));
    assert_eq!(
        pwds.borrow().last().map(String::as_str),
        Some("file:///tmp/work")
    );
    assert_eq!(t.title().unwrap(), "my title");
    assert_eq!(t.pwd().unwrap(), "file:///tmp/work");
}

#[test]
fn t_effects_osc_133_semantic_prompt() {
    let events: SemanticEvents = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let mut t = terminal();
    t.set_effects(
        Effects {
            semantic_prompt: Some(Box::new(move |ev| {
                sink.borrow_mut().push((ev.kind, ev.exit_code));
            })),
            ..Effects::default()
        },
        0,
    )
    .unwrap();

    write(&mut t, "\x1b]133;A\x07"); // prompt start
    write(&mut t, "\x1b]133;B\x07"); // input start
    write(&mut t, "\x1b]133;C\x07"); // output start
    write(&mut t, "\x1b]133;D;3\x07"); // command end, exit code 3

    assert_eq!(
        *events.borrow(),
        vec![
            (SemanticPromptKind::PromptStart, None),
            (SemanticPromptKind::InputStart, None),
            (SemanticPromptKind::OutputStart, None),
            (SemanticPromptKind::CommandEnd, Some(3)),
        ]
    );
}

#[test]
fn t_effects_osc_7501_program_status() {
    let reports: Rc<RefCell<Vec<ghostty_vt::ProgramStatus>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = reports.clone();
    let mut t = terminal();
    t.set_effects(
        Effects {
            program_status: Some(Box::new(move |r| sink.borrow_mut().push(r))),
            ..Effects::default()
        },
        0,
    )
    .unwrap();

    // QXBwbHk/ is "Apply?" base64.
    write(
        &mut t,
        "\x1b]7501;state=blocked:kind=permission:app=terraform:progress=50:msg=QXBwbHk/\x07",
    );
    let r = reports.borrow();
    assert_eq!(r.len(), 1);
    let r = &r[0];
    assert_eq!(r.state, ProgramStatusState::Blocked);
    assert_eq!(r.kind, ghostty_vt::ProgramStatusKind::Permission);
    assert_eq!(r.progress, Some(50));
    assert_eq!(r.app, "terraform");
    assert_eq!(r.message, "Apply?");
}

#[test]
fn t_effects_unknown_osc_7503() {
    let seqs: Rc<RefCell<Vec<ghostty_vt::UnknownSequence>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = seqs.clone();
    let mut t = terminal();
    t.set_effects(
        Effects {
            unknown_sequence: Some(Box::new(move |s| sink.borrow_mut().push(s))),
            ..Effects::default()
        },
        1024,
    )
    .unwrap();

    write(&mut t, "\x1b]7503;hello world\x1b\\");
    let s = seqs.borrow();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].kind, UnknownKind::Osc);
    assert_eq!(s[0].content, b"7503;hello world");
    assert_eq!(s[0].terminator, Terminator::St);
    assert!(!s[0].truncated);
}

#[test]
fn t_effects_clipboard_write_and_read() {
    let writes: Rc<RefCell<Vec<Vec<u8>>>> = Rc::new(RefCell::new(Vec::new()));
    let reads: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
    let (w1, r1) = (writes.clone(), reads.clone());
    let mut t = terminal();
    t.set_effects(
        Effects {
            clipboard_write: Some(Box::new(move |req| {
                assert_eq!(req.location(), ClipboardLocation::Standard);
                w1.borrow_mut().push(
                    req.contents()
                        .into_iter()
                        .next()
                        .map(|(_, d)| d)
                        .unwrap_or_default(),
                );
                (ClipboardWriteResult::Success, false)
            })),
            clipboard_read: Some(Box::new(move |req| {
                r1.borrow_mut().push(req.mimes());
                Some(vec![("text/plain".to_owned(), b"secret".to_vec())])
            })),
            ..Effects::default()
        },
        0,
    )
    .unwrap();

    // OSC 52 write of "copied".
    write(&mut t, "\x1b]52;c;Y29waWVk\x07");
    assert_eq!(*writes.borrow(), vec![b"copied".to_vec()]);

    // OSC 52 read query "?" (base64 empty).
    write(&mut t, "\x1b]52;c;?\x07");
    assert_eq!(*reads.borrow(), vec![vec!["text/plain".to_owned()]]);
}

#[test]
fn t_effects_color_scheme_query() {
    let asked: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
    let replies: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let (asked_hook, reply_sink) = (asked.clone(), replies.clone());
    let mut t = terminal();
    t.set_effects(
        Effects {
            // The query reply goes through the write_pty path; capture it.
            write_pty: Some(Box::new(move |data| {
                reply_sink.borrow_mut().extend_from_slice(data)
            })),
            color_scheme: Some(Box::new(move || {
                *asked_hook.borrow_mut() += 1;
                Some(ColorScheme::Dark)
            })),
            ..Effects::default()
        },
        0,
    )
    .unwrap();

    write(&mut t, "\x1b[?996n");
    assert_eq!(*asked.borrow(), 1);
    // A dark scheme report is ESC [ ? 997 ; 1 n (light is 997;2).
    assert!(
        String::from_utf8_lossy(&replies.borrow()).contains("997;1"),
        "dark scheme report, got {:?}",
        String::from_utf8_lossy(&replies.borrow())
    );
}

// --- TrackedGridRef ------------------------------------------------------

#[test]
fn t_tracked_grid_ref_follows_scrollback() {
    let mut t = Terminal::new(10, 4, None).unwrap();
    // Four lines fill the screen; the last \r\n scrolls "alpha" into
    // history, so active (0,0) holds "beta".
    write(&mut t, "alpha\r\nbeta\r\ngamma\r\ndelta\r\n");
    assert_eq!(t.scrollback_rows().unwrap(), 1);

    let tracked = t
        .tracked_grid_ref(PointTag::Active, ghostty_vt::PointCoord { x: 0, y: 0 })
        .unwrap();
    assert!(tracked.has_value());
    assert_eq!(char::from_u32(tracked.cell().unwrap().codepoint), Some('b'));

    // More output scrolls "beta" into history; the ref follows the cell:
    // same content, no longer in the active area, screen row unchanged.
    write(&mut t, "more\r\nlines\r\npushed\r\nup\r\n");
    assert_eq!(char::from_u32(tracked.cell().unwrap().codepoint), Some('b'));
    assert!(tracked.point(PointTag::Active).is_none());
    assert_eq!(
        tracked.point(PointTag::Screen).unwrap(),
        ghostty_vt::PointCoord { x: 0, y: 1 }
    );
    assert_eq!(
        tracked.point(PointTag::History).unwrap(),
        ghostty_vt::PointCoord { x: 0, y: 1 }
    );
}

// --- Search & Selection --------------------------------------------------

#[test]
fn t_search_finds_matches_and_selects() {
    let mut t = terminal();
    write(&mut t, "foo bar foo\r\nbaz bar");

    let mut search = Search::new(&mut t).unwrap();
    search.set_needle(Some(b"BAR")).unwrap();
    search.run().unwrap();
    assert_eq!(search.status().unwrap(), ghostty_vt::Status::Complete);
    assert_eq!(search.total_matches().unwrap(), 2);

    let sel = search.select_next().unwrap().expect("match selected");
    assert_eq!(search.selected_index().unwrap(), Some(0));
    assert!(!sel.rectangle());
    drop(search);
    // The selected match covers columns 4..=6 of row 1.
    let coord = t
        .cell_at(PointTag::Active, ghostty_vt::PointCoord { x: 4, y: 1 })
        .unwrap();
    assert_eq!(char::from_u32(coord.codepoint), Some('b'));
}

#[test]
fn t_selection_word_and_row_range() {
    let mut t = terminal();
    write(&mut t, "foo bar foo");

    let sel = t
        .select_word(ghostty_vt::PointCoord { x: 4, y: 0 })
        .unwrap()
        .expect("word selection");
    t.set_selection(Some(&sel)).unwrap();

    let state = RenderState::new().unwrap();
    let mut state = state;
    state.update(&t).unwrap();
    let rows = state.rows().unwrap();
    assert_eq!(rows[0].selection, Some((4, 6)));
    assert!(rows[0].cells[4].selected);
    assert!(!rows[0].cells[3].selected);
}

// --- Formatter -----------------------------------------------------------

#[test]
fn t_formatter_plain_and_vt_round_trip() {
    let mut t = terminal();
    write(&mut t, "hello \x1b[32mgreen\x1b[0m\r\nworld");

    let mut fmt = Formatter::new(&mut t).unwrap();
    fmt.set_format(Format::Plain).unwrap();
    let plain = fmt.format().unwrap();
    assert_eq!(String::from_utf8_lossy(&plain), "hello green\nworld");

    // VT round-trip: serialize without extras, replay into a second
    // terminal, and read the same plain text back out.
    fmt.set_format(Format::Vt).unwrap();
    fmt.set_extras(EXTRAS_NONE).unwrap();
    let vt = fmt.format().unwrap();
    let mut t2 = terminal();
    t2.vt_write(&vt);
    let mut fmt2 = Formatter::new(&mut t2).unwrap();
    fmt2.set_format(Format::Plain).unwrap();
    fmt2.set_unwrap(false).unwrap();
    fmt2.set_trim(true).unwrap();
    assert_eq!(fmt2.format().unwrap(), plain);
}

// --- Input encoders ------------------------------------------------------

#[test]
fn t_key_encoder_ctrl_c() {
    let mut event = KeyEvent::new().unwrap();
    event
        .action(ghostty_vt::KeyAction::Press)
        .key(GHOSTTY_KEY_C)
        .mods(GHOSTTY_MODS_CTRL);
    let mut encoder = KeyEncoder::new().unwrap();
    let encoded = encoder.encode(&event).unwrap();
    assert_eq!(encoded, vec![0x03]);
}

#[test]
fn t_key_encoder_kitty_and_text() {
    let mut event = KeyEvent::new().unwrap();
    event
        .action(ghostty_vt::KeyAction::Press)
        .key(GHOSTTY_KEY_A);
    event.text("a").unshifted_codepoint(0x61);
    let mut encoder = KeyEncoder::new().unwrap();
    encoder
        .kitty_flags(ghostty_vt::GHOSTTY_KITTY_KEY_DISAMBIGUATE)
        .unwrap();
    let encoded = encoder.encode(&event).unwrap();
    // Kitty protocol encodes unmodified 'a' as plain text.
    assert_eq!(encoded, b"a");
}

#[test]
fn t_mouse_encoder_sgr_press() {
    let mut event = ghostty_vt::MouseEvent::new().unwrap();
    event.action(MouseAction::Press).button(MouseButton::Left);
    event.position(15.0, 25.0);
    let mut encoder = MouseEncoder::new().unwrap();
    encoder.tracking(TrackingMode::Normal).unwrap();
    encoder.format(MouseFormat::Sgr).unwrap();
    encoder.size(800, 600, 10, 20).unwrap();
    let encoded = encoder.encode(&event).unwrap();
    // Column 15/10 = 1 -> cell 2 (1-based); row 25/20 = 1 -> cell 2.
    assert_eq!(encoded, b"\x1b[<0;2;2M".to_vec());
}

// --- Paste ---------------------------------------------------------------

#[test]
fn t_paste_safety_and_encoding() {
    assert!(paste_is_safe(b"plain text"));
    assert!(!paste_is_safe(b"line one\nline two"));
    assert!(!paste_is_safe(b"end\x1b[201~"));

    // Unbracketed: newline becomes carriage return.
    let encoded = paste_encode(b"one\ntwo\n".to_vec(), false).unwrap();
    assert_eq!(encoded, b"one\rtwo\r".to_vec());

    // Bracketed: newlines survive inside the framing.
    let encoded = paste_encode(b"a\nb".to_vec(), true).unwrap();
    assert_eq!(encoded, b"\x1b[200~a\nb\x1b[201~".to_vec());
}

#[test]
fn t_terminal_paste_bracketed() {
    let captured: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = captured.clone();
    let mut t = terminal();
    t.set_effects(
        Effects {
            write_pty: Some(Box::new(move |data| {
                sink.borrow_mut().extend_from_slice(data)
            })),
            ..Effects::default()
        },
        0,
    )
    .unwrap();
    t.set_mode(Mode::BracketedPaste, true).unwrap();

    let pasted = t.paste(&Paste::text(b"hello".to_vec())).unwrap();
    assert!(pasted);
    assert_eq!(*captured.borrow(), b"\x1b[200~hello\x1b[201~".to_vec());
}

// --- Kitty graphics ------------------------------------------------------

#[test]
fn t_kitty_graphics_storage_and_placement() {
    let mut t = Terminal::new(10, 4, None).unwrap();
    // Transmit a 1x1 RGB image (id 1) and place it 1x1 cell. "AAAA" is the
    // base64 of three zero bytes; q=1 silences responses.
    write(&mut t, "\x1b_Ga=t,f=24,s=1,v=1,i=1,q=1;AAAA\x1b\\");
    write(&mut t, "\x1b_Ga=p,i=1,c=1,r=1,q=1\x1b\\");

    let graphics = t.kitty_graphics().unwrap().expect("storage present");
    let image = graphics.image(1).expect("image stored");
    assert_eq!(image.width, 1);
    assert_eq!(image.height, 1);
    assert_eq!(image.format, ghostty_vt::ImageFormat::Rgb);
    assert_eq!(image.pixels.as_deref(), Some(&[0, 0, 0][..]));

    let placements = graphics.placements().unwrap();
    assert_eq!(placements.len(), 1);
    assert_eq!(placements[0].image_id, 1);
    assert_eq!(placements[0].columns, 1);
    assert_eq!(placements[0].rows, 1);
    assert!(!placements[0].is_virtual);
}

// --- Modes, scroll, scrollbar --------------------------------------------

#[test]
fn t_scrollbar_and_scrollback() {
    let mut t = Terminal::new(10, 4, None).unwrap();
    for i in 0..8 {
        write(&mut t, &format!("line {i}\r\n"));
    }
    assert_eq!(t.rows().unwrap(), 4);
    assert!(t.scrollback_rows().unwrap() > 0);

    let sb = t.scrollbar().unwrap();
    assert_eq!(sb.len, 4);
    assert!(sb.total >= 9);
    // Viewport follows the bottom by default.
    assert!(t.viewport_active().unwrap());

    t.scroll_viewport(ghostty_vt::ScrollViewport::Top).unwrap();
    assert!(!t.viewport_active().unwrap());
    t.scroll_viewport(ghostty_vt::ScrollViewport::Bottom)
        .unwrap();
    assert!(t.viewport_active().unwrap());
}

#[test]
fn t_scrollback_limits() {
    // A zero byte limit disables scrollback and erases retained history.
    let mut t = Terminal::new(10, 4, None).unwrap();
    for i in 0..6 {
        write(&mut t, &format!("line {i}\r\n"));
    }
    assert!(t.scrollback_rows().unwrap() > 0);
    t.set_scrollback_bytes(0).unwrap();
    write(&mut t, "after\r\n");
    assert_eq!(t.scrollback_rows().unwrap(), 0);
    assert_eq!(t.total_rows().unwrap(), 4);
}

#[test]
fn t_scrollback_line_limit() {
    // The line limit prunes at page granularity, so small limits retain
    // whole pages; it must never grow without bound though.
    let mut t = Terminal::new(10, 4, Some(4)).unwrap();
    for i in 0..200 {
        write(&mut t, &format!("line {i}\r\n"));
    }
    assert!(t.scrollback_rows().unwrap() < 200);
}

#[test]
fn t_resize_and_screen_switch() {
    let mut t = terminal();
    t.resize(40, 10, 8, 16).unwrap();
    assert_eq!(t.cols().unwrap(), 40);
    assert_eq!(t.rows().unwrap(), 10);

    write(&mut t, "\x1b[?1049h");
    assert_eq!(t.active_screen().unwrap(), ghostty_vt::Screen::Alternate);
    write(&mut t, "\x1b[?1049l");
    assert_eq!(t.active_screen().unwrap(), ghostty_vt::Screen::Primary);
}

#[test]
fn t_mouse_tracking_mode_report() {
    let mut t = terminal();
    assert!(!t.mouse_tracking().unwrap());
    write(&mut t, "\x1b[?1000h");
    assert!(t.mouse_tracking().unwrap());
    assert!(t.mode(Mode::MouseEventNormal).unwrap());

    // The encoder syncs from terminal state without error.
    let mut encoder = MouseEncoder::new().unwrap();
    encoder.set_from_terminal(&t).unwrap();
    // Normal tracking reports button events only: a motion with no button
    // encodes to nothing.
    encoder.format(MouseFormat::Sgr).unwrap();
    encoder.size(400, 200, 10, 20).unwrap();
    let mut event = ghostty_vt::MouseEvent::new().unwrap();
    event
        .action(MouseAction::Motion)
        .no_button()
        .position(0.0, 0.0);
    assert!(encoder.encode(&event).unwrap().is_empty());
}
