//! U5984: the Daemon's `OSC 7503` payload, ported from `pictures.ts`: which picture id names which
//! file path, the direct placements a program asked for at the cursor, and the placeholder-cell
//! runs (`U+10EEEE` + row/column diacritics) a picture covers. The renderer draws the slices.

use crate::diacritics::index_of;
use std::collections::BTreeMap;

/// Kitty's placeholder glyph: the base character of every picture cell.
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// A picture id's file path, and the whole size a transmit declared (`U=1` with `c` and `r`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub path: String,
    pub cols: Option<usize>,
    pub rows: Option<usize>,
}

/// A direct placement: `a=T` or `a=p` with `c`×`r` cells at the cursor, one per id and placement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Direct {
    pub seq: usize,
    pub id: String,
    pub place: String,
    pub row: usize,
    pub col: usize,
    pub width: usize,
    pub height: usize,
    pub path: String,
}

/// What one `OSC 7503 ; picture` placement does to the cursor: the Kitty spec moves it past a
/// placement unless `C=1` — down `rows - 1` lines, then right of its last column, clamped to the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorAdvance {
    pub down_rows: usize,
    pub to_col: usize,
}

/// The picture table one Terminal holds: known ids, direct placements and the sweep sequence.
#[derive(Default)]
pub struct Pictures {
    known: BTreeMap<String, Known>,
    directs: Vec<Direct>,
    sequence: usize,
}

/// The `key=value` fields of one OSC 7503 body, first value wins, as `fields()` keeps them.
fn fields<'a>(parts: &[&'a str]) -> BTreeMap<&'a str, &'a str> {
    parts
        .iter()
        .filter_map(|part| part.split_once('=').filter(|(key, _)| !key.is_empty()))
        .collect()
}

fn count_of(value: Option<&&str>) -> Option<usize> {
    value.and_then(|text| text.parse::<usize>().ok())
}

impl Pictures {
    pub fn new() -> Self {
        Self::default()
    }

    /// U5984b–e: one `picture` body. Returns the new direct placement and the cursor move it asks
    /// for; a transmit that only declares size or path places nothing.
    pub fn place(
        &mut self,
        parts: &[&str],
        row: usize,
        col: usize,
        cols: usize,
    ) -> (Option<Direct>, Option<CursorAdvance>) {
        let keys = fields(parts);
        let id = keys.get("i").copied().unwrap_or("0").to_owned();

        if let Some(path) = keys.get("path") {
            let mut entry = Known {
                path: (*path).to_owned(),
                cols: None,
                rows: None,
            };

            if count_of(keys.get("c")).is_some_and(|c| c > 0)
                && count_of(keys.get("r")).is_some_and(|r| r > 0)
                && keys.get("U") == Some(&"1")
            {
                entry.cols = count_of(keys.get("c"));
                entry.rows = count_of(keys.get("r"));
            }

            self.known.insert(id.clone(), entry);
        }

        let entry = self.known.get(&id).cloned();
        let action = keys.get("a").copied();
        let Some(entry) = entry else {
            return (None, None);
        };

        if keys.get("U") == Some(&"1") || !matches!(action, Some("T") | Some("p")) {
            return (None, None);
        }

        let (Some(width), Some(height)) = (count_of(keys.get("c")), count_of(keys.get("r"))) else {
            return (None, None);
        };

        if width == 0 || height == 0 {
            return (None, None);
        }

        let place = keys.get("p").copied().unwrap_or("0").to_owned();
        // One placement per id and placement key: the newer replaces the older.
        self.forget(|direct| direct.id != id || direct.place != place);
        self.sequence += 1;

        let direct = Direct {
            seq: self.sequence,
            id,
            place,
            row,
            col,
            width,
            height,
            path: entry.path,
        };
        // C=1 keeps the cursor; otherwise it moves past the placement, clamped to the grid.
        let advance = if keys.get("C") == Some(&"1") {
            None
        } else {
            Some(CursorAdvance {
                down_rows: height.saturating_sub(1),
                to_col: col.saturating_add(width).min(cols.saturating_sub(1)),
            })
        };

        self.directs.push(direct.clone());

        (Some(direct), advance)
    }

    /// One `delete` body: `d=a`/`A` all, `d=i`/`I` one id, optionally one placement of it.
    pub fn delete(&mut self, parts: &[&str]) {
        let keys = fields(parts);

        match keys.get("d").copied().unwrap_or("a") {
            "a" | "A" => {
                self.forget(|_| false);
                self.known.clear();
            }
            "i" | "I" => {
                let Some(id) = keys.get("i") else {
                    return;
                };

                self.forget(|direct| {
                    direct.id != *id
                        || (keys.contains_key("p")
                            && direct.place != keys.get("p").copied().unwrap_or("0"))
                });

                if !keys.contains_key("p") {
                    self.known.remove(*id);
                }
            }
            _ => {}
        }
    }

    fn forget(&mut self, keep: impl Fn(&Direct) -> bool) {
        self.directs.retain(keep);
    }

    /// U5984d: a snapshot lists the pictures its screen still references, picture id to file path,
    /// before the snapshot is written. Direct placements go, the engine re-finds the rest through
    /// the screen's placeholder cells.
    pub fn set_pictures(&mut self, pictures: Option<&BTreeMap<String, String>>) {
        self.forget(|_| false);
        self.known = pictures
            .map(|list| {
                list.iter()
                    .map(|(id, path)| {
                        (
                            id.clone(),
                            Known {
                                path: path.clone(),
                                cols: None,
                                rows: None,
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
    }

    /// U5984d: the file path a picture id names, from the table a snapshot restored or the stream
    /// filled.
    pub fn resolve_picture_path(&self, id: &str) -> Option<&str> {
        self.known.get(id).map(|entry| entry.path.as_str())
    }

    /// The direct placements the renderer still holds (a sweep or a delete removed the rest).
    pub fn directs(&self) -> &[Direct] {
        &self.directs
    }

    /// The known picture table, id to path and whole size.
    pub fn known(&self) -> impl Iterator<Item = (&str, &Known)> {
        self.known.iter().map(|(id, entry)| (id.as_str(), entry))
    }
}

/// A decoded placeholder cell: the picture id (the foreground colour, with the third diacritic's
/// high bits), and the row and column the cell's diacritics name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureMark {
    pub id: String,
    pub row: Option<u16>,
    pub col: Option<u16>,
}

/// The mark of one placeholder cell's chars, as `markOf` reads it: the glyph is the placeholder and
/// the diacritics after it name row, then column, then the id's high bits.
pub fn mark_of(chars: &str, fg_colour: u32) -> PictureMark {
    let mut row = None;
    let mut col = None;
    let mut high: u32 = 0;

    for (at, point) in chars.chars().skip(1).enumerate() {
        match at {
            0 => row = index_of(point),
            1 => col = index_of(point),
            2 => high = u32::from(index_of(point).unwrap_or(0)),
            _ => {}
        }
    }

    // `(high * 2 ** 24 + colour) >>> 0`.
    let id = high
        .wrapping_mul(1 << 24)
        .wrapping_add(fg_colour)
        .to_string();

    PictureMark { id, row, col }
}

/// One run of consecutive placeholder cells that shows one part of one picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub line: usize,
    pub x: usize,
    pub width: usize,
    pub id: String,
    pub row: u16,
    pub col: u16,
}

/// The glyph of a placeholder paints up to two cells right of its own: how many of the two cells
/// after a run are blank, and so covered with the picture's decoration (program text there stays).
pub fn spill_cells(cells: &[Option<&str>], cols: usize, run: &Run) -> usize {
    let mut blank = 0;

    while blank < 2
        && run.x + run.width + blank < cols
        && cells
            .get(run.x + run.width + blank)
            .is_some_and(|text| text.is_none_or(str::is_empty))
    {
        blank += 1;
    }

    blank
}

/// U5984b: the placeholder runs of one buffer line: consecutive cells with one image id whose
/// column diacritics count up on one row diacritic.
pub fn runs_on_line<F>(line: usize, cols: usize, cell_at: F) -> Vec<Run>
where
    F: Fn(usize) -> Option<(String, Option<u32>)>,
{
    let mut runs: Vec<Run> = Vec::new();
    // The open run, as its index into `runs`: `extend` mutates the run the list already holds.
    let mut open: Option<usize> = None;

    for x in 0..cols {
        let Some((chars, fg)) = cell_at(x) else {
            open = None;

            continue;
        };

        let Some(first) = chars.chars().next() else {
            open = None;

            continue;
        };

        if first != PLACEHOLDER {
            open = None;

            continue;
        }

        let mark = mark_of(&chars, fg.unwrap_or(0));
        let opened = open.and_then(|at| runs.get(at));
        // A markless cell continues the run's part; an open run joins when id, row and column agree.
        let run_row = mark.row.unwrap_or_else(|| opened.map_or(0, |run| run.row));
        let run_col = mark
            .col
            .unwrap_or_else(|| opened.map_or(0, |run| run.col + run.width as u16));
        let joins = opened.is_some_and(|run| {
            run.id == mark.id && run.row == run_row && run.col + run.width as u16 == run_col
        });

        if joins {
            if let Some(run) = open.and_then(|at| runs.get_mut(at)) {
                run.width += 1;
            }
        } else {
            runs.push(Run {
                line,
                x,
                width: 1,
                id: mark.id,
                row: run_row,
                col: run_col,
            });
            open = runs.len().checked_sub(1);
        }
    }

    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diacritics::CODE_POINTS;

    /// Builds a line's cells from `(chars, fg)` pairs so `runs_on_line` can read them.
    fn line_of_cells(cells: &[(String, u32)]) -> impl Fn(usize) -> Option<(String, Option<u32>)> {
        let cells: Vec<(String, Option<u32>)> = cells
            .iter()
            .map(|(chars, fg)| (chars.clone(), Some(*fg)))
            .collect();

        move |x| cells.get(x).cloned()
    }

    /// The diacritic that names row `n` in the tests.
    fn row_mark(n: u16) -> char {
        char::from_u32(CODE_POINTS[usize::from(n)]).unwrap_or(PLACEHOLDER)
    }

    /// The diacritic that names column `n` in the tests.
    fn column_mark(n: u16) -> char {
        char::from_u32(CODE_POINTS[usize::from(n)]).unwrap_or(PLACEHOLDER)
    }

    /// The chars of one placeholder cell naming row `row`, column `col`.
    fn placeholder(row: u16, col: u16) -> String {
        let mut chars = String::new();

        chars.push(PLACEHOLDER);
        chars.push(row_mark(row));
        chars.push(column_mark(col));

        chars
    }

    #[test]
    fn u5984b_a_picture_declares_its_path_and_whole_size() {
        let mut pictures = Pictures::new();

        pictures.place(
            &["i=u1", "p=u1", "path=/p/a.png", "U=1", "c=60", "r=5"],
            0,
            0,
            80,
        );

        assert_eq!(pictures.resolve_picture_path("u1"), Some("/p/a.png"));
        assert_eq!(
            pictures
                .known()
                .next()
                .map(|(id, entry)| (id, (entry.cols, entry.rows))),
            Some(("u1", (Some(60), Some(5))))
        );
        // `U=1` is a size declaration only: no direct placement and no cursor move.
        assert!(pictures.directs().is_empty());
    }

    #[test]
    fn u5984e_a_direct_placement_draws_at_the_cursor_and_moves_it() {
        let mut pictures = Pictures::new();

        pictures.place(&["i=N", "path=/p/pet.png"], 0, 0, 80);
        let (direct, advance) =
            pictures.place(&["a=T", "i=N", "p=u1", "c=9", "r=5", "f=100"], 3, 7, 80);

        assert_eq!(
            direct,
            Some(Direct {
                seq: 1,
                id: "N".to_owned(),
                place: "u1".to_owned(),
                row: 3,
                col: 7,
                width: 9,
                height: 5,
                path: "/p/pet.png".to_owned()
            })
        );
        // The cursor moves past the placement: 4 rows down, right of the last column.
        assert_eq!(
            advance,
            Some(CursorAdvance {
                down_rows: 4,
                to_col: 16
            })
        );
    }

    #[test]
    fn u5984e_c_equals_one_keeps_the_cursor() {
        let mut pictures = Pictures::new();

        pictures.place(&["i=N", "path=/p/pet.png"], 0, 0, 80);
        let (direct, advance) =
            pictures.place(&["a=T", "i=N", "p=u1", "c=9", "r=5", "C=1"], 3, 7, 80);

        assert!(direct.is_some());
        assert_eq!(advance, None);
    }

    #[test]
    fn u5984e_a_new_placement_replaces_the_same_id_and_placement() {
        let mut pictures = Pictures::new();

        pictures.place(&["i=N", "path=/p/one.png"], 0, 0, 80);
        pictures.place(&["a=T", "i=N", "p=u1", "c=9", "r=5"], 0, 0, 80);
        pictures.place(&["a=T", "i=N", "p=u1", "c=9", "r=5"], 2, 1, 80);

        assert_eq!(pictures.directs().len(), 1);
        assert_eq!(
            pictures
                .directs()
                .first()
                .map(|direct| (direct.seq, direct.row, direct.col)),
            Some((2, 2, 1))
        );

        // Another placement key holds beside it.
        pictures.place(&["a=T", "i=N", "p=u2", "c=9", "r=5"], 0, 0, 80);

        assert_eq!(pictures.directs().len(), 2);
    }

    #[test]
    fn u5984c_a_delete_sweeps_all_or_one() {
        let mut pictures = Pictures::new();

        pictures.place(&["i=N", "path=/p/pet.png"], 0, 0, 80);
        pictures.place(&["a=T", "i=N", "p=u1", "c=9", "r=5"], 0, 0, 80);
        pictures.place(&["i=M", "path=/p/other.png"], 0, 0, 80);

        // One placement of one id goes; with a `p` key the id's path stays.
        pictures.delete(&["d=I", "i=N", "p=u1"]);
        assert!(pictures.directs().is_empty());
        assert_eq!(pictures.resolve_picture_path("N"), Some("/p/pet.png"));
        assert_eq!(pictures.resolve_picture_path("M"), Some("/p/other.png"));

        // Without a `p` key the whole id goes, placements and path.
        pictures.place(&["a=T", "i=N", "p=u1", "c=9", "r=5"], 0, 0, 80);
        pictures.delete(&["d=I", "i=N"]);
        assert_eq!(pictures.directs().len(), 0);
        assert_eq!(pictures.resolve_picture_path("N"), None);

        pictures.delete(&["d=A"]);
        assert!(pictures.directs().is_empty());
        assert!(pictures.known().next().is_none());
    }

    #[test]
    fn u5984d_a_snapshot_restores_the_picture_table() {
        let mut pictures = Pictures::new();
        let mut table = BTreeMap::new();

        table.insert("u1".to_owned(), "/p/a.png".to_owned());
        pictures.set_pictures(Some(&table));

        assert_eq!(pictures.resolve_picture_path("u1"), Some("/p/a.png"));

        pictures.set_pictures(None);

        assert!(pictures.known().next().is_none());
    }

    #[test]
    fn u5984b_a_placeholder_run_holds_one_id_and_counts_its_columns() {
        let cells = vec![
            (placeholder(0, 0), 100u32),
            (placeholder(0, 1), 100),
            (placeholder(0, 2), 100),
            ("x".to_owned(), 100),
            (placeholder(0, 0), 100),
        ];
        let runs = runs_on_line(4, 5, line_of_cells(&cells));

        // One 3-wide run of picture 100, then a new run where the id repeats.
        assert_eq!(runs.len(), 2);
        assert_eq!(
            runs[0],
            Run {
                line: 4,
                x: 0,
                width: 3,
                id: "100".to_owned(),
                row: 0,
                col: 0
            }
        );
        assert_eq!(
            runs[1],
            Run {
                line: 4,
                x: 4,
                width: 1,
                id: "100".to_owned(),
                row: 0,
                col: 0
            }
        );

        // A run's markless cells join it: id, row and column must agree.
        let joined = vec![
            (placeholder(2, 0), 7u32),
            (PLACEHOLDER.to_string(), 7),
            (PLACEHOLDER.to_string(), 7),
        ];
        let runs = runs_on_line(1, 3, line_of_cells(&joined));

        assert_eq!(
            runs,
            vec![Run {
                line: 1,
                x: 0,
                width: 3,
                id: "7".to_owned(),
                row: 2,
                col: 0
            }]
        );
    }

    #[test]
    fn u5984b_the_high_diacritic_and_the_colour_name_the_picture() {
        let mut chars = String::new();

        chars.push(PLACEHOLDER);
        chars.push(row_mark(1));
        chars.push(column_mark(2));
        chars.push(row_mark(3));

        let mark = mark_of(&chars, 41);

        // high * 2^24 + colour.
        assert_eq!(mark.id, ((3u32 * (1 << 24)) + 41).to_string());
        assert_eq!(mark.row, Some(1));
        assert_eq!(mark.col, Some(2));
    }

    #[test]
    fn u5984b_a_run_covers_the_blank_cells_its_glyph_paints() {
        let run = Run {
            line: 0,
            x: 0,
            width: 2,
            id: "1".to_owned(),
            row: 0,
            col: 0,
        };
        // Two blanks right of the run, then program text: the spill covers two cells only.
        let cells: Vec<Option<&str>> =
            vec![Some(""), Some(""), Some(""), Some(""), Some("x"), None];

        assert_eq!(spill_cells(&cells, 6, &run), 2);

        let narrow: Vec<Option<&str>> = vec![Some(""), Some("y"), Some("")];

        assert_eq!(spill_cells(&narrow, 3, &run), 1);
    }
}
