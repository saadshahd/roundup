use ghostty_vt::{PointCoord, PointTag, RenderState};

use super::{Opened, assert_same, engine, shown};

#[tokio::test(start_paused = true)]
async fn oe1_joined_characters_take_the_cells_they_take_today_and_none_is_lost() {
    for (text, cells) in [
        ("🇮🇳", 2),
        ("a🇮🇳🇳🇱", 5),
        ("漢🇮🇳", 4),
        ("☝\u{fe0f}", 1),
        ("1\u{fe0f}\u{20e3}", 1),
        ("❤\u{fe0f}", 1),
    ] {
        let mut opened = Opened::with(20, 2, &format!("{text}x")).await;
        opened.pane.settle().await;
        assert_eq!(opened.row(0), format!("{text}x"));
        let after = PointCoord { x: cells, y: 0 };
        let next = opened
            .pane
            .painter
            .cell_graphemes_at(PointTag::Viewport, after);
        assert_eq!(next.unwrap(), "x", "{text} takes {cells} cells");
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_erasing_a_wrapped_row_parts_it_from_the_row_above() {
    for erase in ["\r\x1b[K", "\r\x1b[J", "\x1b[2K\r", "\x1b[2J\r"] {
        let mut opened = Opened::with(6, 2, "\r\nabcdefgh").await;
        opened.print(&format!("{erase}\x1b[1;1Habcdef\x1b[2;1Hxy"));
        opened.pane.settle().await;
        assert_eq!(opened.text((0, 0), (9, 9)), "\nabcdef\nxy", "{erase:?}");
    }
    let mut opened = Opened::with(6, 2, "abcdefgh\r\nz\x1b[2J\x1b[Hxy").await;
    opened.pane.settle().await;
    assert_eq!(opened.text((0, 0), (9, 9)), "abcdef\nxy");
}

async fn looks_as(size: (u16, u16), pairs: &[(&str, &str)]) {
    for (program, plain) in pairs {
        let mut opened = Opened::with(size.0, size.1, program).await;
        opened.pane.settle().await;
        let mut expected = engine(size.0, size.1);
        expected.vt_write(plain.as_bytes());
        assert_same(&expected, &opened.pane.painter, &format!("{program:?}"));
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_only_the_character_right_before_a_repeat_is_repeated() {
    let pairs = [
        ("ab\x1b[2b", "abbb"),
        ("a\x1b[m\x1b[2b", "a"),
        ("a\x1b[b\x1b[b", "aa"),
        ("a\r\x1b[b", "a\r"),
        ("a\x1b]2;title\x07\x1b[b", "a"),
    ];
    looks_as((10, 3), &pairs).await;
}

async fn screens_as((cols, rows): (u16, u16), pairs: &[(&str, &str)]) {
    for (program, plain) in pairs {
        let mut opened = Opened::with(cols, rows, program).await;
        opened.pane.settle().await;
        let mut expected = engine(cols, rows);
        expected.vt_write(plain.as_bytes());
        let (seen, expected) = (shown(&opened.pane.painter), shown(&expected));
        assert_eq!(seen.cells, expected.cells, "{program:?}");
        assert_eq!(seen.cursor, expected.cursor, "{program:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_an_alternate_screen_opens_in_the_background_colour() {
    let pairs = [
        ("\x1b[44m\x1b[?1049h\x1b[mmenu", "\x1b[44m\x1b[2J\x1b[mmenu"),
        ("abcdefghij\x1b[?1049hq", "\x1b[2;1Hq"),
        ("\x1b[?1049hold\x1b[?1049hnew", "old\x1b[1;4Hnew"),
        ("\x1b[?47hkept\x1b[?47l\x1b[?47h", "\x1b[1;5H"),
        ("\x1b[2;4r\x1b[?1049hhead\x1b[M", "\x1b[1;1H"),
        ("aa\x1bH\x1b[?47h\x1b[2;1H\t|", "\x1b[2;9H|"),
    ];
    screens_as((10, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_signs_take_the_cells_they_take_today() {
    let one = ["☰", "⚊", "⸺", "𝌆", "𝍠", "🫠", "🛖"].map(|sign| (sign, format!("{sign}\x1b[1;2H")));
    let zero = [("a\u{1171e}", "a\u{1171e}\x1b[1;2H".to_owned())];
    let two = ["🤻", "🥆"].map(|sign| (sign, format!("{sign}\x1b[1;3H")));
    for (text, placed) in one.iter().chain(&zero).chain(&two) {
        looks_as((10, 3), &[(&format!("{text}x"), &format!("{placed}x"))]).await;
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_a_program_that_asks_for_joined_characters_changes_none() {
    let start = "\x1b[?2027h";
    for text in ["👨\u{200d}🔧ab", "👋🏾ab", "7\u{fe0f}\u{20e3}ab"] {
        looks_as((12, 4), &[(&format!("{start}{text}"), text)]).await;
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_a_reverse_index_at_the_right_edge_writes_on_the_top_row() {
    looks_as((8, 3), &[("sentence\x1bM.", "\x1b[2;1Hsentence\x1b[1;8H.")]).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_count_of_nothing_counts_as_one() {
    for end in ["I", "S", "Z", "L", "M", "P", "a", "e"] {
        let start = "abc\r\ndef\r\nghi\x1b[2;2H";
        let pair = (
            format!("{start}\x1b[0{end}z"),
            format!("{start}\x1b[1{end}z"),
        );
        looks_as((12, 4), &[(&pair.0, &pair.1)]).await;
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_one_mouse_mode_is_on_and_any_reset_ends_it() {
    let pairs = [
        ("\x1b[?1002h\x1b[?1003l", ""),
        ("\x1b[?1003h\x1b[?1000h", "\x1b[?1000h"),
        ("\x1b[?1000h\x1b[?1002h\x1b[?1002l", ""),
        ("\x1b[?1002h\x1b[?1006h", "\x1b[?1002h\x1b[?1006h"),
    ];
    looks_as((10, 3), &pairs).await;
}

async fn copies_as((cols, rows): (u16, u16), pairs: &[(&str, &str)]) {
    for (program, text) in pairs {
        let mut opened = Opened::with(cols, rows, program).await;
        let header = opened.pane.settle().await.unwrap();
        let copied = opened.text((header.top, 0), (header.end, 0));
        assert_eq!(copied.trim_end(), *text, "{program:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_a_row_that_scrolls_keeps_whether_it_goes_on_from_the_one_above() {
    let pairs = [
        ("abcdefghij\r\nx\x1b[2;4r\x1b[4;1H\n", "abcdefgh\nx"),
        (
            "q\r\nr\r\nabcdefghij\x1b[1;3r\x1b[3;1H\n",
            "r\nabcdefgh\n\nij",
        ),
        (
            "q\r\nr\r\nabcdefghij\x1b[1;3r\x1b[3;1H\x1b[S",
            "r\nabcdefgh\n\nij",
        ),
        (
            "abcdefghij\r\nx\x1b[2;4r\x1b[4;1Hklmnopqrst",
            "abcdefgh\nx\nklmnopqrst",
        ),
        ("abcdefghij\x1b[H\x1bM", "\nabcdefghij"),
        ("abcdefghij\x1b[2H\x1b[L", "abcdefgh\n\nij"),
        ("abcdefghijklmnopqr\x1b[2H\x1b[M", "abcdefghqr"),
    ];
    copies_as((8, 5), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_only_a_line_feed_or_an_erase_from_the_start_parts_a_wrapped_row() {
    let pairs = [
        ("abcdefghij\x1b[H\nX", "abcdefgh\nXj"),
        ("abcdefghij\x1b[1;4H\x1b[K", "abc     ij"),
        ("abcdefghij\x1b[1;4H\x1b[PX", "abcXfgh ij"),
        ("1234567890\x1b[H12345678\r\nab", "12345678\nab"),
        ("abcdefghij\x1b[1;4H\x1b[2X", "abc  fghij"),
    ];
    copies_as((8, 5), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_an_erase_after_the_last_column_erases_nothing() {
    let pairs = [("abcdef\x1b[K", "abcdef"), ("abcdef\x1b[J", "abcdef")];
    looks_as((6, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_scrolling_up_puts_no_row_into_history() {
    let mut opened = Opened::with(10, 3, "a\r\nb\r\nc\x1b[S").await;
    let header = opened.pane.settle().await.unwrap();
    assert_eq!((header.top, opened.row(0).as_str()), (0, "b"));
}

#[tokio::test(start_paused = true)]
async fn oe1_a_saved_cursor_stays_on_its_text() {
    let pairs = [
        ("a\r\nb\x1b7\r\nc\r\nd\r\ne\x1b8X", "bX\nc\nd\ne"),
        ("a\r\n\x1b[4;3H\x1b7\n\n\x1b8X", "\n  X"),
        ("ab\x1b7\r\n\n\n\n\n\x1b8X", "  X"),
    ];
    copies_as((10, 4), &pairs).await;
    looks_as((5, 3), &[("aaaaa\x1b7\x1b8b", "aaaab")]).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_an_underline_without_its_colour_is_white() {
    let white = "\x1b[4;58;2;255;255;255mx";
    looks_as((10, 3), &[("\x1b[4;58;5;1;59mx", white)]).await;
}

#[tokio::test(start_paused = true)]
async fn oe5_coloured_blanks_make_no_row_in_a_narrower_window() {
    let mut opened = Opened::with(
        8,
        4,
        "\x1b[41mabcdefg\x1b[K\x1b[m\r\n\x1b[41mhi\x1b[K\x1b[m\r\nz",
    )
    .await;
    opened.terminals.resize_read_only(&opened.id, 4, 4).unwrap();
    opened.pane.settle().await;
    let rows = [0, 1, 2, 3].map(|y| opened.row(y));
    assert_eq!(rows, ["abcd", "efg", "hi", "z"]);
    let wrapped = |y| {
        opened
            .pane
            .painter
            .row_wrapped(PointTag::Viewport, y)
            .unwrap()
    };
    assert_eq!([0, 1, 2].map(wrapped), [true, false, false]);
}

#[tokio::test(start_paused = true)]
async fn oe1_clearing_at_a_marked_prompt_puts_no_row_into_scrollback() {
    let prompt = "\x1b]133;A\x07$ \x1b]133;B\x07";
    let mut opened = Opened::with(10, 4, &format!("one\r\n{prompt}\x1b[H\x1b[2J{prompt}")).await;
    let header = opened.pane.settle().await.unwrap();
    assert_eq!((header.top, opened.row(0).as_str()), (0, "$"));
}

#[tokio::test(start_paused = true)]
async fn oe1_a_prompt_mark_moves_nothing() {
    let pairs = [
        ("out\x1b]133;A\x07$ \x1b]133;B\x07x", "out$ x"),
        ("out\x1b]133;N\x07$ ", "out$ "),
        ("out\x1b]133;L\x07$ ", "out$ "),
        ("abcdefghijk\r\x1b]133;A\x07$ ", "abcdefghijk\r$ "),
    ];
    looks_as((10, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_resize_keeps_a_marked_prompt() {
    let marked = |options| format!("\x1b]133;A{options}\x07$ \x1b]133;B\x07ls");
    for options in ["", ";redraw=1", ";redraw=last"] {
        let mut opened = Opened::with(10, 4, &marked(options)).await;
        opened
            .terminals
            .resize_read_only(&opened.id, 12, 4)
            .unwrap();
        opened.pane.settle().await;
        assert_eq!(opened.row(0), "$ ls", "{options:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_blank_rows_of_a_marked_prompt_add_none_in_a_new_width() {
    let mut opened = Opened::with(10, 4, "abcdefgh\r\n\r\n\x1b]133;A\x07\r\n\x1b[H").await;
    opened.terminals.resize_read_only(&opened.id, 4, 4).unwrap();
    let header = opened.pane.settle().await.unwrap();
    assert_eq!((header.top, opened.row(0).as_str()), (0, "abcd"));
}

async fn resizes_to(sizes: [(u16, u16); 2], program: &str, shown: (&str, (u16, u16), u64)) {
    let [(cols, rows), (to_cols, to_rows)] = sizes;
    let mut opened = Opened::with(cols, rows, program).await;
    opened
        .terminals
        .resize_read_only(&opened.id, to_cols, to_rows)
        .unwrap();
    let header = opened.pane.settle().await.unwrap();
    let seen: Vec<_> = (0..to_rows).map(|y| opened.row(y.into())).collect();
    let mut state = RenderState::new().unwrap();
    state.update(&opened.pane.painter).unwrap();
    let cursor = state.cursor().unwrap().unwrap();
    let seen = (seen.join("/"), (cursor.x, cursor.y), header.top);
    let (text, cursor, top) = shown;
    let what = format!("{program:?} {sizes:?}");
    assert_eq!(seen, (text.to_owned(), cursor, top), "{what}");
}

#[tokio::test(start_paused = true)]
async fn oe5_fewer_rows_cut_the_rows_below_the_cursor_first() {
    for (from, to, program, shown) in [
        (
            (8, 6),
            (8, 4),
            "1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[2A",
            ("1/2/3/4", (1, 3), 0),
        ),
        (
            (8, 6),
            (8, 3),
            "1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[2A",
            ("2/3/4", (1, 2), 1),
        ),
        (
            (6, 6),
            (6, 3),
            "\x1b[?1049hk\r\nl\r\nm\r\nn\r\no\r\np\x1b[4;1H",
            ("l/m/n", (0, 2), 0),
        ),
        ((4, 3), (4, 2), "abcd", ("abcd/", (3, 0), 0)),
    ] {
        resizes_to([from, to], program, shown).await;
    }
}

#[tokio::test(start_paused = true)]
async fn oe5_a_new_width_wraps_every_line_and_the_cursor_stays_after_its_text() {
    for (from, to, program, shown) in [
        ((6, 4), (12, 4), "abcdefghij", ("abcdefghij///", (10, 0), 0)),
        (
            (20, 4),
            (10, 4),
            "> abc def ghi jkl",
            ("> abc def/ghi jkl//", (7, 1), 0),
        ),
        ((6, 4), (4, 4), "abcdef", ("abcd/ef//", (2, 1), 0)),
        ((9, 4), (4, 4), "abcdefgh", ("abcd/efgh//", (3, 1), 0)),
        ((9, 4), (4, 4), "ab\x1b[1;9H", ("ab///", (3, 0), 0)),
        (
            (8, 3),
            (5, 3),
            "\r\nabcdefghijklmno\x1b[H",
            ("/abcde/klmno", (0, 1), 0),
        ),
        (
            (8, 3),
            (16, 3),
            "some long word plus\r\n\n\n\x1b[2A",
            ("//", (0, 0), 2),
        ),
    ] {
        resizes_to([from, to], program, shown).await;
    }
}

#[tokio::test(start_paused = true)]
async fn oe5_a_program_that_goes_on_after_a_new_width_writes_after_its_text() {
    for (from, to, rows) in [(10, 6, ["abcdef", "ghX"]), (9, 4, ["abcd", "efgh"])] {
        let mut opened = Opened::with(from, 4, "abcdefgh").await;
        opened
            .terminals
            .resize_read_only(&opened.id, to, 4)
            .unwrap();
        opened.print("X");
        opened.pane.settle().await;
        assert_eq!([opened.row(0), opened.row(1)], rows);
    }
}

#[tokio::test(start_paused = true)]
async fn oe5_a_restore_without_a_save_follows_the_rows() {
    for (from, to, program, rows) in [
        ((8, 4), (5, 4), "abcdefghijkl\r\n", ["abcde", "Xghij"]),
        ((6, 4), (6, 6), "a\r\n\n\n\n", ["X", ""]),
    ] {
        let mut opened = Opened::with(from.0, from.1, program).await;
        opened
            .terminals
            .resize_read_only(&opened.id, to.0, to.1)
            .unwrap();
        opened.print("\x1b[uX");
        opened.pane.settle().await;
        assert_eq!([opened.row(0), opened.row(1)], rows, "{program:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe5_a_row_cut_by_a_new_width_leaves_the_rows_around_it_joined() {
    let mut opened = Opened::with(8, 4, "aa aa\x1b[3Hbbbbbbbbcccc\x1b[H").await;
    for (cols, after) in [(3, "\n\n\n\n"), (8, "")] {
        opened
            .terminals
            .resize_read_only(&opened.id, cols, 4)
            .unwrap();
        opened.print(after);
    }
    opened.at(Some(0)).await;
    assert_eq!([opened.row(0), opened.row(1)], ["aa aabb", "cccc"]);
}

#[tokio::test(start_paused = true)]
async fn oe1_a_byte_that_is_no_text_shows_nothing() {
    for (program, text) in [
        ([&b"on\xe9 x"[..], b""], "on x"),
        ([b"a\xe2\x82", b"b"], "ab"),
        ([b"a\xe2\x82", b"\xacb"], "a\u{20ac}b"),
        ([b"a\xef\xbf\xbdb", b""], "a\u{fffd}b"),
    ] {
        let mut opened = Opened::with(10, 3, "").await;
        for part in program {
            opened.terminals.append(&opened.id, part).unwrap();
        }
        opened.pane.settle().await;
        assert_eq!(opened.row(0), text, "{program:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_a_cut_colour_sets_no_other_style() {
    let pairs = [
        ("\x1b[38;1ma", "a"),
        ("\x1b[4;48;2;1ma", "\x1b[4;48;2;1;0;0ma"),
    ];
    looks_as((10, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_cursor_shape_outlives_the_alternate_screen() {
    looks_as((10, 3), &[("\x1b[?1049h\x1b[4 q\x1b[?1049l", "\x1b[4 q")]).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_delete_and_a_soft_hyphen_take_no_cell() {
    looks_as((10, 3), &[("a\x7fb", "ab"), ("co\u{ad}op", "coop")]).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_sign_in_a_string_prints_nothing_of_the_string() {
    looks_as((10, 3), &[("\x1b_ab\u{2217}c\x1b\\d", "d")]).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_sign_ends_the_sequence_it_cuts() {
    looks_as((10, 3), &[("\x1b[\u{1f4bb}a", "a")]).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_cell_painters_may_measure_differently_states_its_width() {
    for (text, sent) in [
        ("word é 日本 한 ─", "word é 日本 한 ─"),
        ("✅ ok", "\x1b]7504;2;✅\x07 ok"),
        ("🫠x", "\x1b]7504;1;🫠\x07x"),
        ("e\u{301}x", "\x1b]7504;1;e\u{301}\x07x"),
        ("a\u{85}\u{9c}b", "ab"),
    ] {
        let mut opened = Opened::with(20, 2, text).await;
        let frame = String::from_utf8(opened.pane.frame().await.unwrap()).unwrap();
        assert!(frame.contains(sent), "{text:?}: {frame:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_a_132_column_request_leaves_the_width_and_the_text() {
    let pairs = [("\x1b[?40h\x1b[?3hword\x1b[2;1Hnext", "word\x1b[2;1Hnext")];
    screens_as((10, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_restore_brings_back_what_a_save_kept_and_no_more() {
    let link = "\x1b]8;;http://a.b\x1b\\";
    let linked = [
        (format!("{link}\x1b8here"), "here".to_owned()),
        (
            format!("\x1b[4m\x1b8{link}word"),
            format!("\x1b[4m{link}word"),
        ),
    ];
    let linked = linked.each_ref().map(|(a, b)| (a.as_str(), b.as_str()));
    let pairs = [
        ("\x1b[?7l\x1b8long sentence", "long sentence"),
        ("\x1b[?7l\x1b7\x1b[?7h\x1b8long sentence", "long see"),
        ("\x1b(0\x1b8a|", "\x1b(0a|"),
    ];
    screens_as((8, 3), &pairs).await;
    screens_as((8, 3), &linked).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_each_control_moves_and_styles_as_today() {
    let pairs = [
        ("\x1b[1m\x1b#8", "\x1b[1mEEEEE\r\nEEEEE\r\nEEEEE\x1b[H"),
        ("\x1b[?6h\x1b[2;3r\x1b[Aup", "\x1b[3;1Hup"),
        ("\x1b[1:1ma", "\x1b[1ma"),
        ("ab\x1b[0T|", "\x1b[2;1Hab\x1b[1;3H|"),
        ("top\x1b[44m\x1b[T", "\x1b[2;1Htop\x1b[1;4H"),
        ("\x1bVkeep\x1bW\x1b[2K", "\x1b[1;5H"),
        ("\x1b[?45h\x1b[?1045h\x08z", "z"),
        ("\x1b[?45habcdef\x1b[3DX", "abcdeX"),
        ("\x1b[9mo漢\x1b[2Gx", "\x1b[9mox \x08"),
    ];
    screens_as((5, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe1_a_move_back_past_the_last_column_joins_rows_as_today() {
    let pairs = [
        ("sixth\x1b[Zs", "sixths"),
        ("\x1b[?45habcdef\r\x08X", "abcdX\nf"),
    ];
    copies_as((5, 3), &pairs).await;
}

#[tokio::test(start_paused = true)]
async fn oe5_a_wider_alternate_screen_keeps_its_rows_joined() {
    let mut opened = Opened::with(8, 3, "\x1b[?1049habcdefghij").await;
    opened
        .terminals
        .resize_read_only(&opened.id, 12, 3)
        .unwrap();
    opened.pane.settle().await;
    assert_eq!(opened.text((0, 0), (1, 2)), "abcdefgh    ij");
}

#[tokio::test(start_paused = true)]
async fn oe5_custom_tab_stops_outlive_a_new_width() {
    let mut opened = Opened::with(10, 3, "aa\x1bH").await;
    opened
        .terminals
        .resize_read_only(&opened.id, 20, 3)
        .unwrap();
    opened.print("\r\tX");
    opened.pane.settle().await;
    assert_eq!(opened.text((0, 0), (0, 20)), "aaX");
}

#[tokio::test(start_paused = true)]
async fn oe5_a_wrapped_line_keeps_no_colour_after_its_text_in_a_new_width() {
    for (cols, row, coloured) in [(6, 1, vec![5]), (12, 0, vec![])] {
        let mut opened = Opened::with(8, 4, "abcdefghij\x1b[41m\x1b[K").await;
        opened
            .terminals
            .resize_read_only(&opened.id, cols, 4)
            .unwrap();
        opened.pane.settle().await;
        let cells = &shown(&opened.pane.painter).cells[row];
        let filled = (0..cells.len()).filter(|x| cells[*x].style.bg.is_some());
        assert_eq!(filled.collect::<Vec<_>>(), coloured, "{cols}");
    }
}
