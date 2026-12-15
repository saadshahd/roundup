//! U9272a–e: the scrolled-up viewport place and the scrollbar range, ported from `emulator.ts`.
//!
//! A saved place keeps the row the viewport sat on and that row's text as the anchor; a rebuilt
//! buffer resolves the row closest to it whose text matches again.

use crate::contract::{ScrollPlace, ScrollRange};

/// U9272a–c: reads the current scrolled-up viewport place, or `None` while at the newest line.
/// `line` reads one absolute buffer row's text, right-trimmed.
pub fn read_scroll_place(
    base_y: usize,
    viewport_y: usize,
    line: impl Fn(usize) -> Option<String>,
) -> Option<ScrollPlace> {
    if viewport_y >= base_y {
        return None;
    }

    Some(ScrollPlace {
        line: viewport_y,
        anchor: line(viewport_y).unwrap_or_default(),
    })
}

/// U9272a–c: finds the restored row closest to `place.line` that matches `place.anchor`, or row 0
/// if the anchor was trimmed from the top.
pub fn resolve_scroll_line(
    base_y: usize,
    place: &ScrollPlace,
    line: impl Fn(usize) -> Option<String>,
) -> usize {
    let clamped = place.line.min(base_y);

    if place.anchor.is_empty() || line(clamped).as_deref() == Some(place.anchor.as_str()) {
        return clamped;
    }

    let mut best: Option<usize> = None;
    let mut distance = usize::MAX;

    for candidate in 0..=base_y {
        if line(candidate).as_deref() != Some(place.anchor.as_str()) {
            continue;
        }

        let delta = candidate.abs_diff(place.line);

        if delta < distance {
            best = Some(candidate);
            distance = delta;
        }
    }

    best.unwrap_or(0)
}

/// U9272d–e: the virtual scrollbar range in rows, as the viewport's scrollable element holds it.
/// Without a measured cell there is no range yet.
pub fn scroll_range(cell_height: f64, height: f64, scroll_height: f64) -> ScrollRange {
    if cell_height <= 0.0 {
        return ScrollRange {
            visible_rows: 0,
            total_rows: 0,
        };
    }

    ScrollRange {
        visible_rows: (height / cell_height).round() as usize,
        total_rows: (scroll_height / cell_height).round() as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer of named rows, right-trimmed.
    struct Buffer {
        rows: Vec<String>,
        base_y: usize,
    }

    impl Buffer {
        fn line(&self, row: usize) -> Option<String> {
            self.rows.get(row).cloned()
        }
    }

    fn buffer(rows: &[&str], base_y: usize) -> Buffer {
        Buffer {
            rows: rows.iter().map(|row| (*row).to_owned()).collect(),
            base_y,
        }
    }

    #[test]
    fn u9272a_a_scrolled_up_view_reports_its_place_with_its_anchor() {
        let screen = buffer(&["one", "two", "three", "four", "five"], 3);

        // At the newest line there is no place.
        assert_eq!(
            read_scroll_place(screen.base_y, 3, |row| screen.line(row)),
            None
        );
        // Scrolled up, the place names the row and its text.
        assert_eq!(
            read_scroll_place(screen.base_y, 1, |row| screen.line(row)),
            Some(ScrollPlace {
                line: 1,
                anchor: "two".to_owned()
            })
        );
    }

    #[test]
    fn u9272a_a_restore_finds_the_closest_row_with_the_same_anchor() {
        let screen = buffer(&["one", "two", "three", "two", "five", "six"], 4);
        let place = ScrollPlace {
            line: 3,
            anchor: "two".to_owned(),
        };

        // The clamped row matches, so it stands.
        assert_eq!(
            resolve_scroll_line(screen.base_y, &place, |row| screen.line(row)),
            3
        );

        // The anchor moved: the closest row with the same text wins.
        let moved = ScrollPlace {
            line: 3,
            anchor: "one".to_owned(),
        };

        assert_eq!(
            resolve_scroll_line(screen.base_y, &moved, |row| screen.line(row)),
            0
        );

        // An anchor trimmed from the top restores row 0.
        let gone = ScrollPlace {
            line: 2,
            anchor: "lost".to_owned(),
        };

        assert_eq!(
            resolve_scroll_line(screen.base_y, &gone, |row| screen.line(row)),
            0
        );
        // An empty anchor keeps the clamped row.
        let empty = ScrollPlace {
            line: 2,
            anchor: String::new(),
        };

        assert_eq!(
            resolve_scroll_line(screen.base_y, &empty, |row| screen.line(row)),
            2
        );
    }

    #[test]
    fn u9272d_a_scroll_range_counts_the_rows_the_pane_holds() {
        assert_eq!(
            scroll_range(20.0, 200.0, 2_000.0),
            ScrollRange {
                visible_rows: 10,
                total_rows: 100
            }
        );
        assert_eq!(
            scroll_range(0.0, 200.0, 2_000.0),
            ScrollRange {
                visible_rows: 0,
                total_rows: 0
            }
        );
        // A fraction rounds, as the pane's pixel heights do.
        assert_eq!(
            scroll_range(19.5, 199.0, 1_996.0),
            ScrollRange {
                visible_rows: 10,
                total_rows: 102
            }
        );
    }

    #[test]
    fn u9272c_a_released_terminal_restores_its_place_through_a_rebuilt_buffer() {
        // The buffer the release kept, and the rebuilt one after a snapshot.
        let rebuilt = buffer(&["new", "kept", "after"], 1);
        let place = ScrollPlace {
            line: 1,
            anchor: "kept".to_owned(),
        };

        assert_eq!(
            resolve_scroll_line(rebuilt.base_y, &place, |row| rebuilt.line(row)),
            1
        );
    }
}
