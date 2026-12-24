use std::thread;
use std::time::Duration;

use gpu_renderer::CursorStyle;
use gpu_terminal_engine::{
    GhosttyBackend, Size, Surroundings, TerminalBackend, default_theme_palette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Shown = (CursorStyle, bool);

const PHASE: Duration = Duration::from_millis(600);

fn focused() -> Result<GhosttyBackend, Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(Size { cols: 20, rows: 4 }, default_theme_palette())?;
    backend.set_focus(true);
    Ok(backend)
}

fn shown(backend: &mut GhosttyBackend) -> Result<Shown, Box<dyn std::error::Error>> {
    let cursor = backend.frame()?.cursor;
    Ok((cursor.style, cursor.visible))
}

fn next_phase(backend: &GhosttyBackend) -> TestResult {
    let left = backend.redraw_in().ok_or("the cursor blinks")?;
    assert!(left <= PHASE);
    thread::sleep(left);
    Ok(())
}

#[test]
fn gt35_the_focused_cursor_blinks_and_typing_keeps_it_lit() -> TestResult {
    let mut backend = focused()?;
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, true));
    next_phase(&backend)?;
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, false));
    next_phase(&backend)?;
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, true));
    next_phase(&backend)?;
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, false));

    assert!(backend.keep_cursor_lit());
    assert!(!backend.keep_cursor_lit());
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, true));
    Ok(())
}

#[test]
fn gt35_a_cursor_nobody_types_at_is_a_still_outline() -> TestResult {
    let away = Surroundings {
        window_active: false,
        reduce_motion: false,
    };
    let mut in_background = focused()?;
    in_background.set_surroundings(away);
    let mut unfocused = focused()?;
    unfocused.set_focus(false);

    for backend in [&mut in_background, &mut unfocused] {
        assert_eq!(shown(backend)?, (CursorStyle::Hollow, true));
        assert_eq!(backend.redraw_in(), None);
    }
    thread::sleep(PHASE);
    for backend in [&mut in_background, &mut unfocused] {
        assert_eq!(shown(backend)?, (CursorStyle::Hollow, true));
    }

    in_background.set_surroundings(Surroundings {
        window_active: true,
        ..away
    });
    assert_eq!(shown(&mut in_background)?, (CursorStyle::Block, true));
    assert!(in_background.redraw_in().is_some());
    Ok(())
}

#[test]
fn gt35_reduce_motion_keeps_the_focused_block_lit() -> TestResult {
    let mut backend = focused()?;
    backend.set_surroundings(Surroundings {
        window_active: true,
        reduce_motion: true,
    });
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, true));
    assert_eq!(backend.redraw_in(), None);
    thread::sleep(PHASE);
    assert_eq!(shown(&mut backend)?, (CursorStyle::Block, true));
    Ok(())
}

#[test]
fn gt35_the_program_picks_the_shape_and_the_blink() -> TestResult {
    let requests: [(&[u8], CursorStyle, bool); 7] = [
        (b"", CursorStyle::Block, true),
        (b"\x1b[2 q", CursorStyle::Block, false),
        (b"\x1b[5 q", CursorStyle::Bar, true),
        (b"\x1b[6 q", CursorStyle::Bar, false),
        (b"\x1b[4 q", CursorStyle::Underline, false),
        (b"\x1b[6 q\x1b[0 q", CursorStyle::Block, true),
        (b"\x1b[2 q\x1bc", CursorStyle::Block, true),
    ];
    for (request, style, blinks) in requests {
        let mut backend = focused()?;
        backend.write(request);
        let drawn = (shown(&mut backend)?, backend.redraw_in().is_some());
        assert_eq!(drawn, ((style, true), blinks), "{request:?}");
    }

    let mut hidden = focused()?;
    hidden.write(b"\x1b[?25l");
    assert!(!shown(&mut hidden)?.1);
    assert_eq!(hidden.redraw_in(), None);
    Ok(())
}
