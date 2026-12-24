use std::thread;

use gpu_terminal_engine::{
    FrameSnapshot, GhosttyBackend, Size, Surroundings, TerminalBackend, default_theme_palette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PROMPT: &str = "\x1b[H\x1b[2Jreply 0\x1b[6;3H";
const REPAINTS: [&str; 3] = [
    "\x1b[?2026h\x1b[?25l\x1b[H\x1b[5Greply\x1b[H\x1b[Kreply 1\r\x1b[2B\x1b[9Gwork\x1b[6;1H\x1b[6;4H\x1b[?25h\x1b[?2026l",
    "\x1b[?2026h\x1b[H\x1b[2J\x1b[Hreply 2\x1b[4;12Htool\x1b[6;5H\x1b[?2026l",
    "\x1b[?2026h\x1b[?25l\x1b[H\x1b[Kreply 3\x1b[3;1H\x1b[J\x1b[?25h\x1b[6;6H\x1b[?2026l",
];

fn backend() -> Result<GhosttyBackend, Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(Size { cols: 20, rows: 6 }, default_theme_palette())?;
    backend.set_focus(true);
    backend.set_surroundings(Surroundings {
        window_active: true,
        reduce_motion: true,
    });
    backend.write(PROMPT.as_bytes());
    Ok(backend)
}

fn shown(frame: &FrameSnapshot) -> (bool, u16, u16, String) {
    let first_row = frame
        .rows_data
        .first()
        .map(|row| {
            row.cells
                .iter()
                .take(7)
                .map(|cell| cell.text.as_str(&mut [0; 4]).to_owned())
                .collect()
        })
        .unwrap_or_default();
    (
        frame.cursor.visible,
        frame.cursor.row,
        frame.cursor.col,
        first_row,
    )
}

#[test]
fn gt34_a_repaint_cut_at_any_byte_never_shows_its_cursor() -> TestResult {
    let stream = REPAINTS.concat();
    let ends: Vec<usize> = REPAINTS
        .iter()
        .scan(0, |at, repaint| {
            *at += repaint.len();
            Some(*at)
        })
        .collect();
    let settled = |cut: usize| {
        let done = ends.iter().filter(|end| **end <= cut).count();
        (
            true,
            5_u16,
            u16::try_from(2 + done).unwrap_or(0),
            format!("reply {done}"),
        )
    };

    for cut in 0..=stream.len() {
        let (head, tail) = stream.as_bytes().split_at(cut);
        let mut backend = backend()?;
        backend.write(head);
        assert_eq!(shown(&backend.frame()?), settled(cut), "cut at byte {cut}");
        backend.write(tail);
        assert_eq!(
            shown(&backend.frame()?),
            settled(stream.len()),
            "after byte {cut}"
        );
    }
    Ok(())
}

#[test]
fn gt34_a_repaint_that_never_ends_is_shown_after_the_limit() -> TestResult {
    let mut backend = backend()?;
    backend.write(b"\x1b[?2026h\x1b[Hstuck 1\x1b[2;4H");
    assert_eq!(shown(&backend.frame()?), (true, 5, 2, "reply 0".to_owned()));

    let left = backend.hold_left().ok_or("the repaint holds the frame")?;
    thread::sleep(left);

    assert_eq!(shown(&backend.frame()?), (true, 1, 3, "stuck 1".to_owned()));
    assert_eq!(backend.hold_left(), None);
    Ok(())
}
