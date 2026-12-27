use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;

use ghostty_vt::{CellRef, Rgb, RowCellsIter, Style, StyleColor, UnderlineStyle, Wide};

pub(super) type Links = Vec<Option<String>>;

#[derive(Default, PartialEq)]
pub(super) struct Row {
    bytes: Vec<u8>,
    wraps: bool,
}

fn joins_nothing(c: char) -> bool {
    matches!(
        c,
        '\0'..='~'
            | '\u{a1}'..='\u{ac}'
            | '\u{ae}'..='\u{2ff}'
            | '\u{370}'..='\u{482}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2100}'..='\u{262f}'
            | '\u{2690}'..='\u{2bff}'
            | '\u{3041}'..='\u{3096}'
            | '\u{30a0}'..='\u{30ff}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{ac00}'..='\u{d7a3}'
            | '\u{e000}'..='\u{f8ff}'
    )
}

fn wide_since_unicode_9(c: char) -> bool {
    matches!(
        c,
        '\u{231a}'..='\u{231b}'
            | '\u{23e9}'..='\u{23ec}'
            | '\u{23f0}'
            | '\u{23f3}'
            | '\u{25fd}'..='\u{25fe}'
            | '\u{2614}'..='\u{2615}'
            | '\u{2693}'
            | '\u{26a1}'
            | '\u{26aa}'..='\u{26ab}'
            | '\u{26bd}'..='\u{26be}'
            | '\u{26c4}'..='\u{26c5}'
            | '\u{26ce}'
            | '\u{26d4}'
            | '\u{26ea}'
            | '\u{26f2}'..='\u{26f3}'
            | '\u{26f5}'
            | '\u{26fa}'
            | '\u{26fd}'
            | '\u{2705}'
            | '\u{270a}'..='\u{270b}'
            | '\u{2728}'
            | '\u{274c}'
            | '\u{274e}'
            | '\u{2753}'..='\u{2755}'
            | '\u{2757}'
            | '\u{2795}'..='\u{2797}'
            | '\u{27b0}'
            | '\u{27bf}'
            | '\u{2b1b}'..='\u{2b1c}'
            | '\u{2b50}'
            | '\u{2b55}'
    )
}

fn same_width_everywhere(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| joins_nothing(c) && !wide_since_unicode_9(c))
        && chars.next().is_none()
}

pub(crate) fn may_join(output: &[u8]) -> bool {
    !output.is_ascii() && !String::from_utf8_lossy(output).chars().all(joins_nothing)
}

pub(super) struct Edges {
    pub(super) cols: u16,
    pub(super) joined: bool,
    pub(super) wraps: bool,
}

struct Pen<'a> {
    row: Row,
    style: Style,
    link: Option<&'a str>,
    col: u16,
    blank_from: Option<u16>,
    blank_fill: Option<StyleColor>,
}

impl Row {
    pub(super) fn encode(cells: &mut RowCellsIter, links: &Links, edges: &Edges) -> Self {
        let mut pen = Pen {
            row: Row {
                wraps: edges.wraps,
                ..Row::default()
            },
            style: Style::default(),
            link: None,
            col: 0,
            blank_from: None,
            blank_fill: None,
        };
        cells.for_each_cell(|cell| {
            pen.cell(&cell, links, edges);
            pen.col = pen.col.saturating_add(1);
        });
        pen.finish()
    }
}

impl<'a> Pen<'a> {
    fn cell(&mut self, cell: &CellRef<'_>, links: &'a Links, edges: &Edges) {
        if cell.wide == Wide::SpacerTail {
            return;
        }
        let link = links
            .get(usize::from(self.col))
            .filter(|_| cell.has_hyperlink())
            .and_then(Option::as_deref);
        if cell.text.is_empty() {
            let fill = cell.fill().or(cell.style.bg);
            let at_seam = self.col == 0 && edges.joined
                || self.col.saturating_add(1) == edges.cols && edges.wraps;
            return if at_seam || link.is_some() || is_drawn(&cell.style) {
                let style = Style {
                    bg: fill,
                    ..cell.style
                };
                self.print(" ", style, link);
            } else {
                self.blank(fill);
            };
        }
        if same_width_everywhere(cell.text) {
            return self.print(cell.text, cell.style, link);
        }
        let width = if cell.wide == Wide::Wide { 2 } else { 1 };
        let whole = format!("\x1b]7504;{width};{}\x07", cell.text);
        self.print(&whole, cell.style, link);
    }

    fn blank(&mut self, fill: Option<StyleColor>) {
        if self.blank_from.is_some() && self.blank_fill == fill {
            return;
        }
        self.move_here();
        self.blank_from = Some(self.col);
        self.blank_fill = fill;
    }

    fn move_here(&mut self) {
        if let Some(from) = self.blank_from.take() {
            if self.blank_fill.is_some() {
                self.fill_blanks(from);
            }
            let _ = write!(self.row.bytes, "\x1b[{}G", self.col.saturating_add(1));
        }
    }

    fn fill_blanks(&mut self, from: u16) {
        self.link(None);
        self.style(Style {
            bg: self.blank_fill,
            ..Style::default()
        });
        let count = self.col.saturating_sub(from);
        let _ = write!(
            self.row.bytes,
            "\x1b[{}G\x1b[{count}X",
            from.saturating_add(1)
        );
    }

    fn print(&mut self, text: &str, style: Style, link: Option<&'a str>) {
        self.move_here();
        self.style(style);
        self.link(link);
        self.row.bytes.extend_from_slice(text.as_bytes());
    }

    fn style(&mut self, style: Style) {
        if self.style != style {
            self.style = style;
            write_style(&mut self.row.bytes, &style);
        }
    }

    fn link(&mut self, link: Option<&'a str>) {
        if self.link == link {
            return;
        }
        self.link = link;
        let _ = match link {
            Some(uri) => {
                let mut hash = DefaultHasher::new();
                uri.hash(&mut hash);
                write!(self.row.bytes, "\x1b]8;id={:x};{uri}\x1b\\", hash.finish())
            }
            None => self.row.bytes.write_all(b"\x1b]8;;\x1b\\"),
        };
    }

    fn finish(mut self) -> Row {
        if self.blank_fill.is_some()
            && let Some(from) = self.blank_from.take()
        {
            self.fill_blanks(from);
        }
        self.style(Style::default());
        self.link(None);
        self.row
    }
}

fn is_drawn(style: &Style) -> bool {
    *style
        != Style {
            bg: style.bg,
            ..Style::default()
        }
}

fn write_style(out: &mut Vec<u8>, style: &Style) {
    out.extend_from_slice(b"\x1b[0");
    let flags: [(bool, &[u8]); 8] = [
        (style.bold, b";1"),
        (style.faint, b";2"),
        (style.italic, b";3"),
        (style.blink, b";5"),
        (style.inverse, b";7"),
        (style.invisible, b";8"),
        (style.strikethrough, b";9"),
        (style.overline, b";53"),
    ];
    for (_, code) in flags.iter().filter(|(on, _)| *on) {
        out.extend_from_slice(code);
    }
    out.extend_from_slice(match style.underline {
        UnderlineStyle::None => b"",
        UnderlineStyle::Single => b";4",
        UnderlineStyle::Double => b";4:2",
        UnderlineStyle::Curly => b";4:3",
        UnderlineStyle::Dotted => b";4:4",
        UnderlineStyle::Dashed => b";4:5",
    });
    let _ = match style.fg {
        Some(StyleColor::Palette(n @ 0..=7)) => write!(out, ";3{n}"),
        Some(StyleColor::Palette(n @ 8..=15)) => write!(out, ";9{}", n - 8),
        color => write_color(out, "38", color),
    };
    let _ = match style.bg {
        Some(StyleColor::Palette(n @ 0..=7)) => write!(out, ";4{n}"),
        Some(StyleColor::Palette(n @ 8..=15)) => write!(out, ";10{}", n - 8),
        color => write_color(out, "48", color),
    };
    let _ = match style.underline_color {
        Some(StyleColor::Palette(n)) => write!(out, ";58:5:{n}"),
        Some(StyleColor::Rgb(Rgb { r, g, b })) => write!(out, ";58:2::{r}:{g}:{b}"),
        None => Ok(()),
    };
    out.push(b'm');
}

fn write_color(out: &mut Vec<u8>, kind: &str, color: Option<StyleColor>) -> std::io::Result<()> {
    match color {
        Some(StyleColor::Palette(n)) => write!(out, ";{kind};5;{n}"),
        Some(StyleColor::Rgb(Rgb { r, g, b })) => write!(out, ";{kind};2;{r};{g};{b}"),
        None => Ok(()),
    }
}

pub(super) fn paint_changed<R: AsRef<Row>>(out: &mut Vec<u8>, rows: &[R], sent: &[R]) {
    let mut top = 0;
    while top < rows.len() {
        let height = rows
            .iter()
            .skip(top)
            .take_while(|row| row.as_ref().wraps)
            .count()
            + 1;
        let end = (top + height).min(rows.len());
        if (top..end).any(|y| changed(rows, sent, y)) {
            paint_line(out, top, rows.get(top..end).unwrap_or(&[]));
        }
        top = end;
    }
}

fn changed<R: AsRef<Row>>(rows: &[R], sent: &[R], y: usize) -> bool {
    let differs = |y: usize, same: fn(&Row, &Row) -> bool| match (rows.get(y), sent.get(y)) {
        (Some(new), Some(old)) => !same(new.as_ref(), old.as_ref()),
        _ => true,
    };
    differs(y, |new, old| std::ptr::eq(new, old) || new == old)
        || y.checked_sub(1)
            .is_some_and(|above| differs(above, |new, old| new.wraps == old.wraps))
}

fn paint_line<R: AsRef<Row>>(out: &mut Vec<u8>, top: usize, rows: &[R]) {
    for y in (top..).take(rows.len()) {
        let _ = write!(out, "\x1b[{};1H\x1b[K", y + 1);
    }
    if rows.len() > 1 {
        let _ = write!(out, "\x1b[{};1H", top + 1);
    }
    for row in rows {
        out.extend_from_slice(&row.as_ref().bytes);
    }
}
