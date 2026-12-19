use crate::contract::PrintedLink;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub printed: PrintedLink,
}

pub trait SuffixSource: Send + Sync {
    fn is_icann(&self, host: &str) -> bool;
}

pub struct NoSuffixes;

impl SuffixSource for NoSuffixes {
    fn is_icann(&self, _host: &str) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BundledSuffixes;

impl SuffixSource for BundledSuffixes {
    fn is_icann(&self, host: &str) -> bool {
        let lower = host.to_ascii_lowercase();
        let Some(domain) = psl::domain(lower.as_bytes()) else {
            return false;
        };
        domain.suffix().typ() == Some(psl::Type::Icann)
    }
}

const OPENERS: [char; 4] = ['(', '\'', '"', '['];

const TRAILING: [char; 6] = ['.', ',', ';', ')', '\'', '"'];

const PATH_TRAILING: [char; 8] = ['.', ',', ';', ':', ')', '\'', '"', ']'];

fn is_space(c: char) -> bool {
    c == '\u{feff}' || c.is_whitespace()
}

fn starts_with_ignore_case(text: &str, head: &str) -> bool {
    text.get(..head.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(head))
}

fn strip_trailing<'a>(text: &'a str, trailing: &[char]) -> &'a str {
    text.trim_end_matches(trailing)
}

fn split_line(token: &str) -> Option<(&str, Option<u32>)> {
    for (at, _) in token.char_indices() {
        if let Some(line) = line_of(&token[at..]) {
            return Some((&token[..at], line));
        }
    }

    Some((token, None))
}

fn line_of(rest: &str) -> Option<Option<u32>> {
    if rest.is_empty() {
        return Some(None);
    }

    let digits = rest.strip_prefix(':')?;
    let (line, after) = match digits.split_once(':') {
        Some((line, after)) => (line, Some(after)),
        None => (digits, None),
    };

    if after.is_some_and(|column| column.parse::<u32>().is_err()) {
        return None;
    }

    Some(Some(line.parse::<u32>().ok()?))
}

fn has_extension(path: &str) -> bool {
    let Some((_, after)) = path.rsplit_once('.') else {
        return false;
    };

    let mut units = after.chars();

    units
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && units.all(|unit| unit.is_ascii_alphanumeric())
}

pub fn has_scheme(token: &str) -> bool {
    let Some((head, _)) = token.split_once(':') else {
        return false;
    };

    let mut units = head.chars();

    units
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && units.all(|unit| unit.is_ascii_alphanumeric() || matches!(unit, '+' | '.' | '-'))
}

fn is_label(label: &str) -> bool {
    let mut units = label.chars();
    let Some(first) = units.next() else {
        return false;
    };
    let Some(last) = label.chars().next_back() else {
        return false;
    };

    first.is_ascii_alphanumeric()
        && last.is_ascii_alphanumeric()
        && label
            .chars()
            .skip(1)
            .take(label.chars().count().saturating_sub(2))
            .all(|unit| unit.is_ascii_alphanumeric() || unit == '-')
}

pub fn bare_domain_url(suffixes: &dyn SuffixSource, token: &str) -> Option<String> {
    if token
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '/' | '.' | '~'))
        || token.contains('@')
        || token.contains(':')
    {
        return None;
    }

    let host = token.split(['/', '?', '#']).next().unwrap_or("");
    let labels: Vec<&str> = host.split('.').collect();

    if labels.len() < 2 || !labels.iter().all(|label| is_label(label)) {
        return None;
    }

    suffixes.is_icann(host).then(|| format!("https://{token}"))
}

fn wrapped_roundup_len(token: &str) -> Option<usize> {
    for head in ["http://", "https://"] {
        if starts_with_ignore_case(token, head)
            && starts_with_ignore_case(&token[head.len()..], "roundup://")
            && token[head.len() + "roundup://".len()..]
                .chars()
                .next()
                .is_some_and(|next| !is_space(next))
        {
            return Some(head.len());
        }
    }

    None
}

fn url_at(token: &str, object_links: bool) -> Option<String> {
    let web = |head: &str| {
        starts_with_ignore_case(token, head)
            && token[head.len()..]
                .chars()
                .next()
                .is_some_and(|next| !is_space(next))
    };

    if web("http://") || web("https://") || (object_links && web("roundup://")) {
        Some(strip_trailing(token, &TRAILING).to_owned())
    } else {
        None
    }
}

pub fn find_targets(text: &str, object_links: bool, suffixes: &dyn SuffixSource) -> Vec<Found> {
    let units: Vec<char> = text.chars().collect();
    let mut found: Vec<Found> = Vec::new();
    let mut at = 0;

    while at < units.len() {
        let start = at;
        let mut end = at;

        while end < units.len() {
            if units.get(end).copied() == Some('\\') && units.get(end + 1) == Some(&' ') {
                end += 2;
            } else if units.get(end).is_none_or(|unit| !is_space(*unit)) {
                end += 1;
            } else {
                break;
            }
        }

        let mut whole: Vec<char> = units.get(start..end).unwrap_or_default().to_vec();
        while whole.get(whole.len().checked_sub(2).unwrap_or(usize::MAX)) == Some(&'\\')
            && whole.last() == Some(&' ')
        {
            if whole.len() < 2 {
                break;
            }

            whole.pop();
            whole.pop();
        }

        let lead = whole
            .iter()
            .take_while(|unit| OPENERS.contains(unit))
            .count();

        if whole.windows(2).any(|pair| pair == ['\\', ' ']) && whole.get(lead) != Some(&'/') {
            let run_end = whole
                .iter()
                .position(|unit| is_space(*unit))
                .unwrap_or(whole.len());

            whole.truncate(run_end);
        }

        let resume = (start + whole.len()).max(start + 1);
        let token: String = whole.iter().skip(lead).collect();
        let token_start = start + lead;

        at = resume;

        if let Some(head) = wrapped_roundup_len(&token) {
            if !object_links {
                continue;
            }

            let url = url_at(&token[head..], true).unwrap_or_default();

            found.push(Found {
                start: token_start,
                end: token_start + head + url.chars().count(),
                printed: PrintedLink::Url { url },
            });

            continue;
        }

        if let Some(url) = url_at(&token, object_links) {
            found.push(Found {
                start: token_start,
                end: token_start + url.chars().count(),
                printed: PrintedLink::Url { url },
            });

            continue;
        }

        let trimmed = strip_trailing(&token, &PATH_TRAILING);

        if let Some(printed) = path_at(trimmed, suffixes) {
            found.push(Found {
                start: token_start,
                end: token_start + trimmed.chars().count(),
                printed,
            });
        }
    }

    found
}

fn path_at(token: &str, suffixes: &dyn SuffixSource) -> Option<PrintedLink> {
    let (raw, line) = split_line(token)?;
    let path = raw.replace("\\ ", " ");

    if path.is_empty() || path == "/" {
        return None;
    }

    if path.contains('/')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
    {
        return None;
    }

    if !path.contains('/') && (path.contains('@') || has_scheme(&path)) {
        return None;
    }

    let from = usize::from(path.starts_with('/'));
    let no_directory = !path.chars().skip(from).any(|unit| unit == '/');

    if no_directory && !has_extension(&path) && bare_domain_url(suffixes, &path).is_none() {
        return None;
    }

    Some(PrintedLink::Path { path, line })
}

pub fn absolute_path(path: &str, base: &str) -> String {
    if path == "~" || path.starts_with("~/") {
        return path.to_owned();
    }

    let joined = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{base}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();

    for part in joined.split('/') {
        if part == ".." {
            parts.pop();
        } else if !part.is_empty() && part != "." {
            parts.push(part);
        }
    }

    format!("/{}", parts.join("/"))
}

fn homes_of(path: &str, bases: &[&str]) -> Vec<String> {
    let mut homes: Vec<String> = Vec::new();

    for base in bases {
        let home = absolute_path(path, base);

        if !homes.contains(&home) {
            homes.push(home);
        }
    }

    if !path.starts_with('/') && !path.starts_with('~') {
        let home = format!("~/{path}");

        if !homes.contains(&home) {
            homes.push(home);
        }
    }

    homes
}

pub fn open_plan(
    printed: &PrintedLink,
    bases: &[&str],
    suffixes: &dyn SuffixSource,
) -> Vec<PrintedLink> {
    let PrintedLink::Path { path, line } = printed else {
        return vec![printed.clone()];
    };

    let mut plan: Vec<PrintedLink> = homes_of(path, bases)
        .into_iter()
        .map(|home| PrintedLink::Path {
            path: home,
            line: *line,
        })
        .collect();

    if let Some(url) = bare_domain_url(suffixes, path) {
        plan.insert(1, PrintedLink::Url { url });
    }

    plan
}

pub fn box_link(link: &str, suffixes: &dyn SuffixSource) -> Option<PrintedLink> {
    let found = find_targets(link, false, suffixes);
    let [only] = found.as_slice() else {
        return None;
    };

    if only.start != 0 || only.end != link.chars().count() {
        return None;
    }

    if matches!(only.printed, PrintedLink::Path { .. }) && has_scheme(link) {
        return None;
    }

    Some(only.printed.clone())
}

pub fn allowed_hyperlink_url(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    if let Some(head) = wrapped_roundup_len(trimmed) {
        return Some(trimmed[head..].to_owned());
    }
    let allowed = |head: &str| {
        starts_with_ignore_case(trimmed, head)
            && trimmed[head.len()..]
                .chars()
                .next()
                .is_some_and(|next| !is_space(next))
    };
    if allowed("http://") || allowed("https://") || allowed("roundup://") {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridCell {
    pub text: String,
    pub width: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridRow {
    pub row: usize,
    pub wrapped: bool,
    pub cells: Vec<GridCell>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRef {
    pub row: usize,
    pub col: usize,
    pub width: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalLine {
    pub text: String,
    pub cells: Vec<CellRef>,
}

fn push_row_cells(line: &GridRow, out_text: &mut String, out_cells: &mut Vec<CellRef>) {
    for (col, cell) in line.cells.iter().enumerate() {
        if cell.width == 0 {
            continue;
        }
        let cell_text = if cell.text.is_empty() {
            " "
        } else {
            cell.text.as_str()
        };
        for ch in cell_text.chars() {
            out_text.push(ch);
            out_cells.push(CellRef {
                row: line.row,
                col,
                width: cell.width,
            });
        }
    }
}

pub fn logical_line(rows: &[GridRow], row: usize) -> Option<LogicalLine> {
    if row >= rows.len() {
        return None;
    }

    let mut first = row;

    while first > 0 && rows.get(first).is_some_and(|line| line.wrapped) {
        first -= 1;
    }

    let mut text = String::new();
    let mut cells: Vec<CellRef> = Vec::new();

    for (at, line) in rows.iter().enumerate().skip(first) {
        if at > first && !line.wrapped {
            break;
        }

        push_row_cells(line, &mut text, &mut cells);
    }

    if cells.is_empty() {
        None
    } else {
        Some(LogicalLine { text, cells })
    }
}

fn box_row_parts(line: &GridRow) -> Option<(String, Vec<CellRef>)> {
    let mut chars: Vec<(char, CellRef)> = Vec::new();
    for (col, cell) in line.cells.iter().enumerate() {
        if cell.width == 0 {
            continue;
        }
        let cell_text = if cell.text.is_empty() {
            " "
        } else {
            cell.text.as_str()
        };
        for ch in cell_text.chars() {
            chars.push((
                ch,
                CellRef {
                    row: line.row,
                    col,
                    width: cell.width,
                },
            ));
        }
    }

    let first_non_ws = chars.iter().position(|(ch, _)| !is_space(*ch))?;
    let last_non_ws = chars.iter().rposition(|(ch, _)| !is_space(*ch))?;
    let first_ch = chars.get(first_non_ws)?.0;
    let last_ch = chars.get(last_non_ws)?.0;
    if first_non_ws >= last_non_ws
        || !matches!(first_ch, '│' | '┃')
        || !matches!(last_ch, '│' | '┃')
    {
        return None;
    }

    let inner = chars.get(first_non_ws + 1..last_non_ws)?;
    let inner_start = inner.iter().position(|(ch, _)| !is_space(*ch))?;
    let inner_end = inner.iter().rposition(|(ch, _)| !is_space(*ch))?;
    let kept = inner.get(inner_start..=inner_end)?;
    if kept.iter().any(|(ch, _)| matches!(ch, '│' | '┃')) {
        return None;
    }

    let mut text = String::with_capacity(kept.len());
    let mut cells = Vec::with_capacity(kept.len());
    for &(ch, cell) in kept {
        text.push(ch);
        cells.push(cell);
    }
    Some((text, cells))
}

pub fn is_boxed_row(line: &GridRow) -> bool {
    box_row_parts(line).is_some()
}

fn ends_with_roundup_address(text: &str) -> bool {
    let tail = text.rsplit(is_space).next().unwrap_or_default();
    tail.to_ascii_lowercase().contains("roundup://")
}

pub fn boxed_line(rows: &[GridRow], row: usize) -> Option<LogicalLine> {
    box_row_parts(rows.get(row)?)?;

    let mut first = row;
    while first > 0 && rows.get(first - 1).and_then(box_row_parts).is_some() {
        first -= 1;
    }

    let mut text = String::new();
    let mut cells: Vec<CellRef> = Vec::new();
    for line in rows.iter().skip(first) {
        let Some((row_text, row_cells)) = box_row_parts(line) else {
            break;
        };
        if let Some(&last) = cells.last()
            && !ends_with_roundup_address(&text)
        {
            text.push(' ');
            cells.push(last);
        }
        text.push_str(&row_text);
        cells.extend(row_cells);
    }

    if cells.is_empty() {
        None
    } else {
        Some(LogicalLine { text, cells })
    }
}

pub fn boxed_link_at(
    line: &LogicalLine,
    col: usize,
    row: usize,
    object_links: bool,
    suffixes: &dyn SuffixSource,
) -> Option<PrintedLink> {
    for found in find_targets(&line.text, object_links, suffixes) {
        let Some(slice) = line.cells.get(found.start..found.end) else {
            continue;
        };
        let mut head: Option<CellRef> = None;
        let mut tail: Option<CellRef> = None;
        for &cell in slice {
            if cell.row != row {
                continue;
            }
            if head.is_none() {
                head = Some(cell);
            }
            tail = Some(cell);
        }
        let (Some(head), Some(tail)) = (head, tail) else {
            continue;
        };
        let first_col = head.col;
        let last_col = tail.col + usize::from(tail.width).saturating_sub(1);
        if first_col <= last_col && (first_col..=last_col).contains(&col) {
            return Some(found.printed);
        }
    }

    None
}

pub fn link_at(
    line: &LogicalLine,
    cols: usize,
    col: usize,
    row: usize,
    object_links: bool,
    suffixes: &dyn SuffixSource,
) -> Option<PrintedLink> {
    for found in find_targets(&line.text, object_links, suffixes) {
        let (Some(from), Some(to)) = (
            line.cells.get(found.start),
            line.cells.get(found.end.checked_sub(1)?),
        ) else {
            continue;
        };

        if row < from.row || row > to.row {
            continue;
        }

        let first_col = if row == from.row { from.col } else { 0 };
        let last_col = if row == to.row {
            to.col + usize::from(to.width).saturating_sub(1)
        } else {
            cols.saturating_sub(1)
        };

        if (first_col..=last_col).contains(&col) {
            return Some(found.printed);
        }
    }

    None
}

#[cfg(test)]
#[path = "links_tests.rs"]
mod tests;
