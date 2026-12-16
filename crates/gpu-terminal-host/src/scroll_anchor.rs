use crate::contract::{ScrollPlace, ScrollRange};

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

        assert_eq!(
            read_scroll_place(screen.base_y, 3, |row| screen.line(row)),
            None
        );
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

        assert_eq!(
            resolve_scroll_line(screen.base_y, &place, |row| screen.line(row)),
            3
        );

        let moved = ScrollPlace {
            line: 3,
            anchor: "one".to_owned(),
        };

        assert_eq!(
            resolve_scroll_line(screen.base_y, &moved, |row| screen.line(row)),
            0
        );

        let gone = ScrollPlace {
            line: 2,
            anchor: "lost".to_owned(),
        };

        assert_eq!(
            resolve_scroll_line(screen.base_y, &gone, |row| screen.line(row)),
            0
        );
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
