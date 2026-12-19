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

fn cell_row(text: &str, width: u8) -> Vec<GridCell> {
    text.chars()
        .map(|ch| GridCell {
            text: ch.to_string(),
            width,
        })
        .collect()
}

fn cells_of(text: &str, row: usize, width: u8) -> Vec<CellRef> {
    text.chars()
        .enumerate()
        .map(|(col, _)| CellRef { row, col, width })
        .collect()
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
            wrapped: false,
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
                text: "界".to_owned(),
                width: 2,
            },
            GridCell {
                text: String::new(),
                width: 0,
            },
            GridCell {
                text: "⚠️".to_owned(),
                width: 2,
            },
            GridCell {
                text: String::new(),
                width: 0,
            },
            GridCell {
                text: " ".to_owned(),
                width: 1,
            },
            GridCell {
                text: "a".to_owned(),
                width: 1,
            },
            GridCell {
                text: ".".to_owned(),
                width: 1,
            },
            GridCell {
                text: "t".to_owned(),
                width: 1,
            },
            GridCell {
                text: "s".to_owned(),
                width: 1,
            },
        ],
    }];
    let wide_line = logical_line(&wide, 0).unwrap_or_else(|| LogicalLine {
        text: String::new(),
        cells: Vec::new(),
    });

    assert_eq!(wide_line.text, "界⚠️ a.ts");
    assert_eq!(
        link_at(&wide_line, 20, 5, 5, false, &SUFFIXES),
        Some(PrintedLink::Path {
            path: "a.ts".to_owned(),
            line: None,
        })
    );
    assert_eq!(link_at(&wide_line, 20, 4, 5, false, &SUFFIXES), None);
    assert!(link_at(&wide_line, 20, 8, 5, false, &SUFFIXES).is_some());
    assert_eq!(link_at(&wide_line, 20, 9, 5, false, &SUFFIXES), None);
}

#[test]
fn u365d_boxed_rows_join_roundup_and_exclude_borders_and_tables() {
    let rows = [
        GridRow {
            row: 10,
            wrapped: false,
            cells: cell_row("│ see roundup://pad/Aa?x=1 │  ", 1),
        },
        GridRow {
            row: 11,
            wrapped: false,
            cells: cell_row("│ &y=2 ok                  │  ", 1),
        },
    ];
    let boxed: Vec<BoxRow> = rows.iter().filter_map(box_row).collect();
    assert_eq!(boxed.len(), 2);

    let line = boxed_line(&boxed.iter().collect::<Vec<_>>(), 1).unwrap_or_else(|| LogicalLine {
        text: String::new(),
        cells: Vec::new(),
    });
    let expected = Some(PrintedLink::Url {
        url: "roundup://pad/Aa?x=1&y=2".to_owned(),
    });

    assert_eq!(boxed_link_at(&line, 6, 10, true, &SUFFIXES), expected);
    assert_eq!(boxed_link_at(&line, 25, 10, true, &SUFFIXES), expected);
    assert_eq!(boxed_link_at(&line, 0, 10, true, &SUFFIXES), None);
    assert_eq!(boxed_link_at(&line, 27, 10, true, &SUFFIXES), None);

    assert_eq!(boxed_link_at(&line, 2, 11, true, &SUFFIXES), expected);
    assert_eq!(boxed_link_at(&line, 5, 11, true, &SUFFIXES), expected);
    assert_eq!(boxed_link_at(&line, 0, 11, true, &SUFFIXES), None);
    assert_eq!(boxed_link_at(&line, 7, 11, true, &SUFFIXES), None);

    let table = GridRow {
        row: 12,
        wrapped: false,
        cells: cell_row("│ a/b.ts │ c │", 1),
    };
    assert!(box_row(&table).is_none());
}

#[test]
fn u365d_boxed_rows_with_no_open_target_are_read_apart() {
    let rows = [
        GridRow {
            row: 10,
            wrapped: false,
            cells: cell_row("│ see a.ts │", 1),
        },
        GridRow {
            row: 11,
            wrapped: false,
            cells: cell_row("│ and b.ts │", 1),
        },
    ];
    let boxed: Vec<BoxRow> = rows.iter().filter_map(box_row).collect();
    let all: Vec<&BoxRow> = boxed.iter().collect();

    assert_eq!(
        boxed_line(&all, 0).map(|line| line.text),
        Some("see a.ts".to_owned())
    );
    assert_eq!(
        boxed_line(&all, 1).map(|line| line.text),
        Some("and b.ts".to_owned())
    );
}

#[test]
fn u365e_and_u365g_hyperlink_scheme_guard_and_numeric_ratios() {
    assert_eq!(
        allowed_hyperlink_url("https://example.com/a"),
        Some("https://example.com/a".to_owned())
    );
    assert_eq!(
        allowed_hyperlink_url("roundup://todo/714?project=p"),
        Some("roundup://todo/714?project=p".to_owned())
    );
    assert_eq!(
        allowed_hyperlink_url("https://roundup://todo/714?project=p"),
        Some("roundup://todo/714?project=p".to_owned())
    );
    for blocked in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "mailto:a@b.co",
        "https://",
        "",
    ] {
        assert_eq!(allowed_hyperlink_url(blocked), None, "{blocked}");
    }

    for ratio in ["1/2", "3/10", "2026/12/15", "1/2:3"] {
        assert!(printed(ratio).is_empty(), "{ratio}");
    }
    for kept in ["/1/2", "1/2/", "src/a.ts", "legislation.gov.uk"] {
        assert_eq!(printed(kept), [kept], "{kept}");
    }
}
