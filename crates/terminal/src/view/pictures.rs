use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use ghostty_vt::{
    EXTRA_SCROLLING_REGION, Format, Formatter, PointCoord, PointTag, Screen, Terminal,
    TrackedGridRef,
};

use crate::pictures::MOST;

const HEAD: &[u8] = b"\x1b]7503;";
const LONGEST: usize = 4096;
const MARK_COL: u16 = 1;

type Known = BTreeMap<Arc<str>, File>;

#[derive(Clone)]
struct File {
    path: Arc<str>,
    size: Option<(u16, u16)>,
    age: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Top {
    On(u16),
    Above,
    WhollyAbove,
}

struct Direct {
    id: Arc<str>,
    place: Arc<str>,
    path: Arc<str>,
    mark: TrackedGridRef,
    top: Top,
    x: u16,
    cols: u16,
    rows: u16,
    kept: u16,
    alternate: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct RowMove {
    pub(crate) by: u8,
    pub(crate) count: u16,
}

#[derive(Clone, Copy)]
pub(crate) struct Before {
    cursor: u16,
    top: u16,
    bottom: u16,
    whole: bool,
}

#[derive(Default)]
pub(crate) struct Pictures {
    half: Vec<u8>,
    known: Arc<Known>,
    directs: VecDeque<Direct>,
    count: u64,
}

#[derive(PartialEq)]
struct Spot {
    id: Arc<str>,
    place: Arc<str>,
    path: Arc<str>,
    x: u16,
    y: u16,
    cols: u16,
    rows: u16,
    from: u16,
    to: u16,
}

pub(super) struct Shown {
    known: Arc<Known>,
    spots: Vec<Spot>,
}

impl Pictures {
    pub(crate) fn hear(&mut self, part: &[u8], ended: bool) -> Option<String> {
        if ended {
            self.half.extend_from_slice(part);
            let whole = std::mem::take(&mut self.half);
            let at = whole.windows(HEAD.len()).rposition(|at| at == HEAD)?;
            let text = std::str::from_utf8(whole.get(at + HEAD.len()..)?).ok()?;
            let text = text.trim_end_matches(['\x1b', '\\', '\x07']);
            return (!text.contains(char::is_control)).then(|| text.to_owned());
        }
        if self.half.is_empty() {
            let start = part.iter().rposition(|byte| *byte == 0x1b)?;
            self.half = part.get(start..)?.to_vec();
        } else {
            self.half.extend_from_slice(part);
        }
        let head = self.half.iter().zip(HEAD).all(|(half, head)| half == head);
        if !head || self.half.len() > LONGEST {
            self.half.clear();
        }
        None
    }

    pub(crate) fn take(&mut self, terminal: &Terminal, text: &str) -> Option<(u16, u16)> {
        let mut fields = text.split(';');
        let verb = fields.next()?;
        let keys: BTreeMap<&str, &str> = fields.filter_map(|key| key.split_once('=')).collect();
        match verb {
            "picture" => self.put(terminal, &keys),
            "delete" => {
                self.delete(&keys);
                None
            }
            _ => None,
        }
    }

    fn put(&mut self, terminal: &Terminal, keys: &BTreeMap<&str, &str>) -> Option<(u16, u16)> {
        let id: Arc<str> = keys.get("i").copied().unwrap_or("0").into();
        let number = |key| keys.get(key)?.parse::<u16>().ok().filter(|n| *n > 0);
        let size = number("c").zip(number("r"));
        let by_cells = keys.get("U") == Some(&"1");
        if let Some(path) = keys.get("path") {
            self.learn(&id, path, size.filter(|_| by_cells));
        }
        let path = Arc::clone(&self.known.get(&id)?.path);
        let (cols, rows) = size?;
        if by_cells || !matches!(keys.get("a"), Some(&("T" | "p"))) {
            return None;
        }
        let cursor = terminal.cursor().ok()?;
        let at = PointCoord {
            x: MARK_COL,
            y: u32::from(cursor.y),
        };
        let mark = terminal.tracked_grid_ref(PointTag::Active, at).ok()?;
        let place: Arc<str> = keys.get("p").copied().unwrap_or("0").into();
        self.directs
            .retain(|direct| direct.id != id || direct.place != place);
        if self.directs.len() >= MOST {
            self.directs.pop_front();
        }
        self.directs.push_back(Direct {
            id,
            place,
            path,
            mark,
            top: Top::On(cursor.y),
            x: cursor.x,
            cols,
            rows,
            kept: rows,
            alternate: terminal.active_screen() == Ok(Screen::Alternate),
        });
        (keys.get("C") != Some(&"1")).then_some((cols, rows))
    }

    fn learn(&mut self, id: &Arc<str>, path: &str, size: Option<(u16, u16)>) {
        let same = |file: &File| *file.path == *path && file.size == size;
        if self.known.get(id).is_some_and(same) {
            return;
        }
        self.count += 1;
        let file = File {
            path: path.into(),
            size,
            age: self.count,
        };
        Arc::make_mut(&mut self.known).insert(Arc::clone(id), file);
        if self.known.len() > MOST {
            let oldest = self.known.iter().min_by_key(|(_, file)| file.age);
            if let Some(oldest) = oldest.map(|(id, _)| Arc::clone(id)) {
                self.forget(&oldest);
            }
        }
    }

    fn forget(&mut self, id: &str) {
        self.directs.retain(|direct| *direct.id != *id);
        Arc::make_mut(&mut self.known).remove(id);
    }

    fn delete(&mut self, keys: &BTreeMap<&str, &str>) {
        match (keys.get("d").copied(), keys.get("i"), keys.get("p")) {
            (None | Some("a" | "A"), ..) => {
                self.directs.clear();
                self.known = Arc::default();
            }
            (Some("i" | "I"), Some(id), None) => self.forget(id),
            (Some("i" | "I"), Some(id), Some(place)) => self
                .directs
                .retain(|direct| *direct.id != **id || *direct.place != **place),
            _ => {}
        }
    }

    pub(crate) fn files(&self) -> Vec<PathBuf> {
        let known = self.known.values().map(|file| &file.path);
        let placed = self.directs.iter().map(|direct| &direct.path);
        known.chain(placed).map(|path| (**path).into()).collect()
    }

    pub(crate) fn settle(&mut self, terminal: &Terminal) -> Option<Before> {
        if self.directs.is_empty() {
            return None;
        }
        let before = Before::read(terminal)?;
        self.hold(terminal, &before);
        Some(before)
    }

    pub(crate) fn settle_part(&mut self, terminal: &Terminal) {
        if self.directs.is_empty() {
            return;
        }
        if let Some(before) = Before::read(terminal).filter(|before| !before.whole) {
            self.hold(terminal, &before);
        }
    }

    fn hold(&mut self, terminal: &Terminal, before: &Before) {
        let alternate = terminal.active_screen() == Ok(Screen::Alternate);
        let live = terminal.scrollback_rows().unwrap_or(0) as u64;
        self.directs.retain_mut(|direct| {
            if direct.alternate != alternate {
                return alternate;
            }
            match direct.top {
                Top::WhollyAbove => return true,
                Top::On(row) if before.holds(row) => return direct.set(terminal, row),
                _ => {}
            }
            let Some(at) = direct.mark.point(PointTag::Screen) else {
                return false;
            };
            direct.top = match u64::from(at.y).checked_sub(live) {
                Some(row) => Top::On(u16::try_from(row).unwrap_or(u16::MAX)),
                None if u64::from(at.y) + u64::from(direct.kept) > live => Top::Above,
                None => Top::WhollyAbove,
            };
            !alternate || at.x == MARK_COL
        });
    }

    pub(crate) fn rewrapped(&mut self) {
        for direct in &mut self.directs {
            if direct.top == Top::WhollyAbove {
                direct.top = Top::Above;
            }
        }
    }

    pub(crate) fn moved(&mut self, terminal: &Terminal, before: Before, by: RowMove) {
        let alternate = terminal.active_screen() == Ok(Screen::Alternate);
        let live = terminal.scrollback_rows().unwrap_or(0) as u64;
        let first = before.first_changed(by);
        self.directs.retain_mut(|direct| {
            if direct.alternate != alternate || direct.top == Top::WhollyAbove {
                return true;
            }
            let Top::On(row) = direct.top else {
                if let (Some(first), Some(at)) = (first, direct.mark.point(PointTag::Screen)) {
                    let own = (live + u64::from(first)).saturating_sub(u64::from(at.y));
                    direct.kept = direct.kept.min(u16::try_from(own).unwrap_or(u16::MAX));
                }
                return true;
            };
            if by.by == b'S' && before.top == 0 && !alternate && row <= before.bottom {
                return true;
            }
            match before.after(by, row) {
                Some(row) => direct.set(terminal, row),
                None => false,
            }
        });
    }

    pub(super) fn shown(&self, header: &super::Header) -> Shown {
        let top = header.top - header.first;
        let rows = u64::from(header.rows);
        let spots = self
            .directs
            .iter()
            .filter(|direct| direct.alternate == header.alternate)
            .filter_map(|direct| {
                let at = u64::from(direct.mark.point(PointTag::Screen)?.y);
                let from = u16::try_from(top.saturating_sub(at)).ok()?;
                (from < direct.kept && at < top + rows).then(|| Spot {
                    id: Arc::clone(&direct.id),
                    place: Arc::clone(&direct.place),
                    path: Arc::clone(&direct.path),
                    x: direct.x,
                    y: u16::try_from(at.saturating_sub(top)).unwrap_or(0),
                    cols: direct.cols,
                    rows: direct.rows,
                    from,
                    to: direct.kept,
                })
            })
            .collect();
        Shown {
            known: Arc::clone(&self.known),
            spots,
        }
    }
}

impl Direct {
    fn set(&mut self, terminal: &Terminal, row: u16) -> bool {
        self.top = Top::On(row);
        let at = PointCoord {
            x: MARK_COL,
            y: u32::from(row),
        };
        self.mark.set(terminal, PointTag::Active, at).is_ok()
    }
}

impl Before {
    fn read(terminal: &Terminal) -> Option<Self> {
        let last = terminal.rows().ok()?.checked_sub(1)?;
        let (top, bottom) = region(terminal).unwrap_or((0, last));
        Some(Self {
            cursor: terminal.cursor().ok()?.y,
            top,
            bottom,
            whole: (top, bottom) == (0, last),
        })
    }

    fn holds(&self, row: u16) -> bool {
        !self.whole && (self.top > 0 || row > self.bottom)
    }

    fn first_changed(&self, by: RowMove) -> Option<u16> {
        match (by.by, by.count) {
            (b'J', 0) => Some(self.cursor + 1),
            (b'J', _) => Some(0),
            (b'L' | b'M', _) => Some(self.cursor),
            (b'S' | b'T', _) => Some(self.top),
            _ => None,
        }
    }

    fn after(&self, by: RowMove, row: u16) -> Option<u16> {
        let from = match by.by {
            b'L' | b'M' => self.cursor,
            _ => self.top,
        };
        let moves = (from..=self.bottom).contains(&row) && (self.top..=self.bottom).contains(&from);
        let count = by.count.max(1);
        match (by.by, by.count) {
            (b'J', 0) => (row <= self.cursor).then_some(row),
            (b'J', 1) => (row >= self.cursor).then_some(row),
            (b'J', 2) => None,
            (b'M' | b'S', _) if moves => row.checked_sub(count).filter(|row| *row >= from),
            (b'L' | b'T', _) if moves => row.checked_add(count).filter(|row| *row <= self.bottom),
            _ => Some(row),
        }
    }
}

fn region(terminal: &Terminal) -> Option<(u16, u16)> {
    let corner = PointCoord { x: 0, y: 0 };
    let cell = terminal
        .select_range(PointTag::Active, corner, PointTag::Active, corner, false)
        .ok()?;
    let mut formatter = Formatter::new(terminal).ok()?;
    formatter.set_format(Format::Vt).ok()?;
    formatter.set_extras(EXTRA_SCROLLING_REGION).ok()?;
    formatter.set_selection(Some(&cell)).ok()?;
    let text = String::from_utf8_lossy(&formatter.format().ok()?).into_owned();
    text.split("\x1b[").skip(1).find_map(|part| {
        let (top, bottom) = part.split_once('r')?.0.split_once(';')?;
        Some((
            top.parse::<u16>().ok()?.checked_sub(1)?,
            bottom.parse::<u16>().ok()?.checked_sub(1)?,
        ))
    })
}

impl Shown {
    pub(super) fn write_changes(&self, out: &mut Vec<u8>, sent: Option<&Self>) {
        let Some(sent) = sent else {
            out.extend_from_slice(b"\x1b]7503;delete;d=a\x1b\\");
            return self.write_new(out, &Known::new(), &[]);
        };
        for id in sent.known.keys().filter(|id| !self.known.contains_key(*id)) {
            let _ = write!(out, "\x1b]7503;delete;d=i;i={id}\x1b\\");
        }
        for Spot { id, place, .. } in sent.spots.iter().filter(|spot| !self.places(spot)) {
            let _ = write!(out, "\x1b]7503;delete;d=i;i={id};p={place}\x1b\\");
        }
        self.write_new(out, &sent.known, &sent.spots);
    }

    fn places(&self, other: &Spot) -> bool {
        self.spots
            .iter()
            .any(|spot| (&spot.id, &spot.place) == (&other.id, &other.place))
    }

    fn write_new(&self, out: &mut Vec<u8>, known: &Known, spots: &[Spot]) {
        let moved: Vec<&Spot> = self
            .spots
            .iter()
            .filter(|spot| !spots.contains(spot))
            .collect();
        for spot in &moved {
            spot.write(out);
        }
        let changed = |(id, file): &(&Arc<str>, &File)| {
            known.get(*id).is_none_or(|sent| sent.age != file.age)
                || moved.iter().any(|spot| spot.id == **id)
        };
        for (id, file) in self.known.iter().filter(changed) {
            let _ = write!(out, "\x1b]7503;picture;i={id};p=0;path={};U=1", file.path);
            if let Some((cols, rows)) = file.size {
                let _ = write!(out, ";c={cols};r={rows}");
            }
            out.extend_from_slice(b"\x1b\\");
        }
    }
}

impl Spot {
    fn write(&self, out: &mut Vec<u8>) {
        let Self {
            id,
            place,
            path,
            x,
            y,
            cols,
            rows,
            from,
            to,
        } = self;
        let _ = write!(
            out,
            "\x1b[{};{}H\x1b]7503;picture;i={id};p={place};path={path};a=T;c={cols};r={rows};C=1",
            y.saturating_add(1),
            x.saturating_add(1)
        );
        if (*from, *to) != (0, *rows) {
            let _ = write!(out, ";from={from};to={to}");
        }
        out.extend_from_slice(b"\x1b\\");
    }
}
