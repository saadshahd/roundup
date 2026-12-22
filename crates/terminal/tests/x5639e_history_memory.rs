#![allow(clippy::unwrap_used)]

use std::{alloc::System, sync::Mutex};

use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const COLS: u16 = 120;
static ALLOCATOR_TURN: Mutex<()> = Mutex::new(());

#[test]
fn x5639e_history_keeps_no_cells_for_a_blank_tail() {
    let _turn = ALLOCATOR_TURN
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let region = Region::new(ALLOCATOR);
    let mut parser = vt100::Parser::new(40, COLS, 1000);
    for line in 0..3000 {
        parser.process(format!("{line:030}\r\n").as_bytes());
    }
    let used = region.change();
    let held = used.bytes_allocated - used.bytes_deallocated;
    assert!(held < 2 * 1024 * 1024, "{held} bytes");

    let screen = parser.screen_mut();
    screen.set_scrollback(1000);
    assert_eq!(screen.cell(0, 29).unwrap().contents(), "1");
    let tail = screen.cell(0, COLS - 1).unwrap();
    assert_eq!(
        (tail.contents(), tail.bgcolor()),
        ("", vt100::Color::Default)
    );
    assert!(screen.cell(0, COLS).is_none());
}

#[test]
fn x5639e_history_keeps_a_coloured_tail() {
    let _turn = ALLOCATOR_TURN
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let mut parser = vt100::Parser::new(2, COLS, 10);
    parser.process(b"\x1b[41mred\x1b[K\x1b[0m\r\nplain\r\nlast");
    let screen = parser.screen_mut();
    let row = screen.scrollback_rows_formatted().next().unwrap();
    let mut shown = vt100::Parser::new(2, COLS, 0);
    shown.process(&row);
    let red = shown.screen().cell(0, COLS - 1).unwrap().bgcolor();
    assert_eq!(red, vt100::Color::Idx(1));
}

#[test]
fn x5639e_a_full_history_allocates_nothing_as_it_scrolls() {
    let _turn = ALLOCATOR_TURN
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lines: String = (0..3000).map(|line| format!("{line:030}\r\n")).collect();
    let mut parser = vt100::Parser::new(40, COLS, 1000);
    parser.process(lines.as_bytes());
    let region = Region::new(ALLOCATOR);
    parser.process(lines.as_bytes());
    let used = region.change();
    assert_eq!((used.allocations, used.reallocations), (0, 0));
}
