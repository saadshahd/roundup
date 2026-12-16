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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridCell {
    pub ch: char,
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

pub fn logical_line(rows: &[GridRow], row: usize) -> Option<LogicalLine> {
    let mut first = row;

    while first > 0 && rows.get(first - 1).is_some_and(|line| line.wrapped) {
        first -= 1;
    }

    let mut text = String::new();
    let mut cells: Vec<CellRef> = Vec::new();

    for (at, line) in rows.iter().enumerate().skip(first) {
        if at > first && !line.wrapped {
            break;
        }

        for (col, cell) in line.cells.iter().enumerate() {
            if cell.width == 0 {
                continue;
            }

            text.push(cell.ch);
            cells.push(CellRef {
                row: line.row,
                col,
                width: cell.width,
            });
        }
    }

    if cells.is_empty() {
        None
    } else {
        Some(LogicalLine { text, cells })
    }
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
mod tests {
    use super::*;

    struct FakeSuffixes;

    impl SuffixSource for FakeSuffixes {
        fn is_icann(&self, host: &str) -> bool {
            let labels: Vec<&str> = host.split('.').collect();
            let last = *labels.last().unwrap_or(&"");

            if matches!(last, "uk")
                && labels.len() >= 3
                && matches!(labels[labels.len() - 2], "gov" | "co")
            {
                return true;
            }

            if labels.len() >= 2 && labels[labels.len() - 2] == "github" {
                return false;
            }

            matches!(last, "com" | "org" | "uk" | "io")
        }
    }

    const SUFFIXES: FakeSuffixes = FakeSuffixes;

    fn printed(text: &str) -> Vec<String> {
        find_targets(text, false, &SUFFIXES)
            .into_iter()
            .map(|found| {
                text.chars()
                    .skip(found.start)
                    .take(found.end - found.start)
                    .collect()
            })
            .collect()
    }

    fn targets(text: &str) -> Vec<PrintedLink> {
        find_targets(text, false, &SUFFIXES)
            .into_iter()
            .map(|found| found.printed)
            .collect()
    }

    fn url(text: &str) -> String {
        match targets(text).first() {
            Some(PrintedLink::Url { url }) => url.clone(),
            other => format!("{other:?}"),
        }
    }

    fn path(text: &str) -> (String, Option<u32>) {
        match targets(text).first() {
            Some(PrintedLink::Path { path, line }) => (path.clone(), *line),
            other => (format!("{other:?}"), None),
        }
    }

    #[test]
    fn u365_recognises_links_and_paths() {
        assert_eq!(url("see https://example.com now"), "https://example.com");
        assert_eq!(path("/abs/path/a.ts"), ("/abs/path/a.ts".to_owned(), None));
        assert_eq!(path("at src/a.ts:42:7"), ("src/a.ts".to_owned(), Some(42)));
        assert_eq!(path("README.md"), ("README.md".to_owned(), None));

        for token in [
            "/tmp/moo-identity/taste/heading-logo-board.png",
            "/abs/folder",
            "/abs/folder/",
            "/tmp/",
            "./LICENSE",
            "/a.c",
            "/a.Z9",
            "/.env",
        ] {
            assert_eq!(path(token), (token.to_owned(), None), "{token}");
        }

        for token in [
            "hello",
            "1.5",
            "/",
            "/clear",
            "/context",
            "/hope:compose",
            "/word",
            "/word:word",
            "/LICENSE",
            "/tmp",
            "(/clear).",
            "/root.ts:word",
            "/word:42",
            "/word:42:7",
            "/word.1",
            "/word.é",
            "/word.a_b",
            "/word.a-b",
        ] {
            assert!(printed(token).is_empty(), "{token}");
        }

        for token in ["(/root.ts:42:7).", "'/root.ts:42',"] {
            assert_eq!(path(token), ("/root.ts".to_owned(), Some(42)));
        }
    }

    #[test]
    fn u365_trailing_punctuation_is_not_part_of_a_link() {
        assert_eq!(
            printed("(https://example.com/a)."),
            ["https://example.com/a"]
        );
        assert_eq!(
            printed("\"https://example.com\", next"),
            ["https://example.com"]
        );
        assert_eq!(printed("see src/a.ts:42."), ["src/a.ts:42"]);
    }

    #[test]
    fn u365c_a_wrapped_roundup_link_opens_the_object() {
        let wrapped = "https://roundup://todo/303?project=shark-tank-alternative";
        let text = format!("see ({wrapped}).");

        let found = find_targets(&text, true, &SUFFIXES);
        assert_eq!(found.len(), 1);
        assert_eq!(
            text.chars()
                .skip(found[0].start)
                .take(found[0].end - found[0].start)
                .collect::<String>(),
            wrapped
        );
        assert_eq!(
            found[0].printed,
            PrintedLink::Url {
                url: "roundup://todo/303?project=shark-tank-alternative".to_owned()
            }
        );

        assert!(targets(wrapped).is_empty());
        assert_eq!(
            find_targets("https://example.com/roundup://x", true, &SUFFIXES)[0].printed,
            PrintedLink::Url {
                url: "https://example.com/roundup://x".to_owned()
            }
        );
        assert!(find_targets(wrapped, false, &SUFFIXES).is_empty());
    }

    #[test]
    fn u365c_a_path_with_escaped_spaces_opens_whole() {
        let spaced = "/Users/me/Library/Application\\ Support/roundup/wt/row.png";

        assert_eq!(
            path(&format!("open {spaced} now")),
            (
                "/Users/me/Library/Application Support/roundup/wt/row.png".to_owned(),
                None
            )
        );
        assert_eq!(path(&format!("{spaced}:42")).1, Some(42));
        assert_eq!(
            printed("/Users/me/Library/Application Support/roundup/wt/row.png"),
            [
                "/Users/me/Library/Application",
                "Support/roundup/wt/row.png"
            ]
        );
        assert_eq!(printed("a\\ b.ts"), ["b.ts"]);
    }

    #[test]
    fn u365b_a_bare_domain_is_a_link() {
        for (text, expected) in [
            ("legislation.gov.uk", "legislation.gov.uk"),
            ("www.example.com/a", "www.example.com/a"),
            ("example.co.uk/x?y=1", "example.co.uk/x?y=1"),
            ("example.com?y=1.", "example.com?y=1"),
            ("(example.org#top)", "example.org#top"),
        ] {
            assert_eq!(path(text), (expected.to_owned(), None), "{text}");
        }

        assert_eq!(printed("example.com?y=1"), ["example.com?y=1"]);
    }

    #[test]
    fn u365b_a_non_suffix_token_stays_plain_text() {
        for token in [
            "foo.notatld?x=1",
            "a.b#c",
            "v1.2",
            "a@b.co",
            "mailto:a@b.co",
            "example.com:80?x",
        ] {
            assert!(printed(token).is_empty(), "{token}");
        }

        assert_eq!(path("file.txt"), ("file.txt".to_owned(), None));
    }

    #[test]
    fn u365b_a_bare_domain_needs_a_public_suffix_source() {
        assert!(find_targets("example.com?y=1", false, &NoSuffixes).is_empty());
        assert!(bare_domain_url(&SUFFIXES, "example.com").is_some());
        assert!(bare_domain_url(&SUFFIXES, "example.github.io").is_none());
        assert!(bare_domain_url(&SUFFIXES, "/abs").is_none());
        assert!(bare_domain_url(&SUFFIXES, "a@b.co").is_none());
    }

    #[test]
    fn u365b_bundled_psl_matches_icann_bare_domains_only() {
        assert_eq!(
            bare_domain_url(&BundledSuffixes, "example.com/foo"),
            Some("https://example.com/foo".to_owned())
        );
        assert_eq!(
            bare_domain_url(&BundledSuffixes, "EXAMPLE.COM"),
            Some("https://EXAMPLE.COM".to_owned())
        );
        assert_eq!(
            bare_domain_url(&BundledSuffixes, "legislation.gov.uk"),
            Some("https://legislation.gov.uk".to_owned())
        );
        assert_eq!(
            bare_domain_url(&BundledSuffixes, "example.co.uk/x?y=1"),
            Some("https://example.co.uk/x?y=1".to_owned())
        );
        assert_eq!(bare_domain_url(&BundledSuffixes, "co.uk"), None);
        assert_eq!(bare_domain_url(&BundledSuffixes, "example.github.io"), None);
        assert_eq!(bare_domain_url(&BundledSuffixes, "foo.notatld/a"), None);
        assert_eq!(
            find_targets("visit example.com/foo now", false, &BundledSuffixes)
                .into_iter()
                .map(|found| found.printed)
                .collect::<Vec<_>>(),
            vec![PrintedLink::Path {
                path: "example.com/foo".to_owned(),
                line: None,
            }]
        );
    }

    #[test]
    fn u365_paths_fold_dots_and_trailing_slashes() {
        assert_eq!(absolute_path("/a/b/", "/p"), "/a/b");
        assert_eq!(absolute_path("../x", "/p/q"), "/p/x");
        assert_eq!(absolute_path("./LICENSE", "/"), "/LICENSE");
        assert_eq!(absolute_path("~/notes", "/p"), "~/notes");
    }

    #[test]
    fn u365b_a_missing_file_falls_back_to_https_once_after_the_first_miss() {
        let plan = open_plan(
            &PrintedLink::Path {
                path: "legislation.gov.uk".to_owned(),
                line: None,
            },
            &["/p"],
            &SUFFIXES,
        );

        assert_eq!(
            plan,
            vec![
                PrintedLink::Path {
                    path: "/p/legislation.gov.uk".to_owned(),
                    line: None
                },
                PrintedLink::Url {
                    url: "https://legislation.gov.uk".to_owned()
                },
                PrintedLink::Path {
                    path: "~/legislation.gov.uk".to_owned(),
                    line: None
                },
            ]
        );

        let plain = open_plan(
            &PrintedLink::Path {
                path: "src/a.ts".to_owned(),
                line: Some(42),
            },
            &["/w/a", "/p"],
            &SUFFIXES,
        );

        assert_eq!(
            plain,
            vec![
                PrintedLink::Path {
                    path: "/w/a/src/a.ts".to_owned(),
                    line: Some(42)
                },
                PrintedLink::Path {
                    path: "/p/src/a.ts".to_owned(),
                    line: Some(42)
                },
                PrintedLink::Path {
                    path: "~/src/a.ts".to_owned(),
                    line: Some(42)
                },
            ]
        );

        let duplicated = open_plan(
            &PrintedLink::Path {
                path: "a.ts".to_owned(),
                line: None,
            },
            &["/p", "/p"],
            &SUFFIXES,
        );

        assert_eq!(duplicated.len(), 2);
        assert_eq!(
            open_plan(
                &PrintedLink::Url {
                    url: "https://x".to_owned()
                },
                &["/p"],
                &SUFFIXES
            ),
            vec![PrintedLink::Url {
                url: "https://x".to_owned()
            }]
        );
    }

    #[test]
    fn db2_a_box_link_opens_one_link_and_no_scheme_path() {
        assert_eq!(
            box_link("https://example.com/a", &SUFFIXES),
            Some(PrintedLink::Url {
                url: "https://example.com/a".to_owned()
            })
        );
        assert_eq!(
            box_link("/abs/a.ts", &SUFFIXES),
            Some(PrintedLink::Path {
                path: "/abs/a.ts".to_owned(),
                line: None
            })
        );
        assert_eq!(box_link("javascript:alert(1)", &SUFFIXES), None);
        assert_eq!(box_link("see https://example.com", &SUFFIXES), None);
        assert_eq!(box_link("src/a.ts:42 now", &SUFFIXES), None);
    }

    fn cell_row(text: &str, width: u8) -> Vec<GridCell> {
        text.chars().map(|ch| GridCell { ch, width }).collect()
    }

    fn cells_of(text: &str, row: usize, width: u8) -> Vec<CellRef> {
        text.chars()
            .enumerate()
            .map(|(col, _)| CellRef { row, col, width })
            .collect()
    }

    #[test]
    fn u365_a_plain_click_opens_once_at_its_columns() {
        let text = "go https://example.com ok";
        let line = LogicalLine {
            text: text.to_owned(),
            cells: cells_of(text, 0, 1),
        };

        assert_eq!(
            link_at(&line, 80, 4, 0, false, &SUFFIXES),
            Some(PrintedLink::Url {
                url: "https://example.com".to_owned()
            })
        );
        assert_eq!(
            link_at(&line, 80, 21, 0, false, &SUFFIXES),
            Some(PrintedLink::Url {
                url: "https://example.com".to_owned()
            })
        );
        assert_eq!(link_at(&line, 80, 2, 0, false, &SUFFIXES), None);
        assert_eq!(link_at(&line, 80, 22, 0, false, &SUFFIXES), None);
    }

    #[test]
    fn u365_wrapped_targets_open_from_each_row_and_wide_glyphs_hold_two_columns() {
        let rows = vec![
            GridRow {
                row: 0,
                wrapped: true,
                cells: cell_row("https://example.com/", 1),
            },
            GridRow {
                row: 1,
                wrapped: true,
                cells: cell_row("a/very/long/link", 1),
            },
        ];
        let line = logical_line(&rows, 1).unwrap_or_else(|| LogicalLine {
            text: String::new(),
            cells: Vec::new(),
        });

        assert_eq!(line.text, "https://example.com/a/very/long/link");
        assert_eq!(
            link_at(&line, 20, 3, 1, false, &SUFFIXES),
            Some(PrintedLink::Url {
                url: "https://example.com/a/very/long/link".to_owned()
            })
        );
        assert!(link_at(&line, 20, 3, 0, false, &SUFFIXES).is_some());
        assert!(link_at(&line, 20, 16, 1, false, &SUFFIXES).is_none());

        let wide = vec![GridRow {
            row: 5,
            wrapped: false,
            cells: vec![
                GridCell {
                    ch: '界', width: 2
                },
                GridCell { ch: ' ', width: 0 },
                GridCell { ch: 'a', width: 1 },
            ],
        }];
        let wide_line = logical_line(&wide, 0).unwrap_or_else(|| LogicalLine {
            text: String::new(),
            cells: Vec::new(),
        });

        assert_eq!(wide_line.text, "界a");
        assert_eq!(
            wide_line.cells,
            vec![
                CellRef {
                    row: 5,
                    col: 0,
                    width: 2
                },
                CellRef {
                    row: 5,
                    col: 2,
                    width: 1
                }
            ]
        );
    }
}
