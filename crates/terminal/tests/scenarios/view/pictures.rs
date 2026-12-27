use std::collections::BTreeMap;

use super::*;

const WIDTH: u16 = 20;

#[derive(Default)]
struct Shown {
    known: BTreeMap<String, String>,
    placed: BTreeMap<(String, String), String>,
    drawn: usize,
}

impl Shown {
    fn paint(&mut self, frame: &str) {
        let mut parts = frame.split("\x1b]7503;");
        let mut before = parts.next().unwrap();
        for part in parts {
            let (body, after) = part.split_once("\x1b\\").unwrap();
            let (verb, fields) = body.split_once(';').unwrap();
            let fields: BTreeMap<&str, &str> = fields
                .split(';')
                .map(|field| field.split_once('=').unwrap())
                .collect();
            let field = |name: &str| fields.get(name).copied().unwrap_or("");
            match verb {
                "delete" => self.delete(field("d"), field("i"), fields.get("p").copied()),
                "picture" if field("a") == "T" && field("U") != "1" => {
                    let (row, col) = before
                        .rsplit_once("\x1b[")
                        .unwrap()
                        .1
                        .split_once(';')
                        .unwrap();
                    let part = if fields.contains_key("from") {
                        format!(" rows {}..{}", field("from"), field("to"))
                    } else {
                        String::new()
                    };
                    let at = format!(
                        "{} at {},{} {}x{}{part}",
                        name(field("path")),
                        col.strip_suffix('H').unwrap().parse::<u16>().unwrap() - 1,
                        row.parse::<u16>().unwrap() - 1,
                        field("c"),
                        field("r"),
                    );
                    assert_eq!(field("C"), "1", "a frame places its own cursor");
                    self.placed
                        .insert((field("i").into(), field("p").into()), at);
                    self.drawn += 1;
                }
                "picture" => {
                    let size = format!("{} {}x{}", name(field("path")), field("c"), field("r"));
                    self.known.insert(field("i").into(), size);
                }
                verb => panic!("{verb}"),
            }
            before = after;
        }
    }

    fn delete(&mut self, which: &str, id: &str, place: Option<&str>) {
        match which {
            "a" => (self.known, self.placed) = Default::default(),
            "i" => {
                self.placed
                    .retain(|at, _| at.0 != id || place.is_some_and(|place| at.1 != place));
                if place.is_none() {
                    self.known.remove(id);
                }
            }
            which => panic!("{which}"),
        }
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap()
}

struct Pictured {
    opened: Opened,
    shown: Shown,
}

impl Pictured {
    async fn with(rows: u16, text: &str) -> Self {
        let mut pictured = Self {
            opened: Opened::with(WIDTH, rows, text).await,
            shown: Shown::default(),
        };
        pictured.settle().await;
        pictured
    }

    async fn settle(&mut self) {
        settle(&mut self.opened.pane, &mut self.shown).await;
    }

    async fn after(&mut self, text: &str) -> Vec<&str> {
        self.opened.print(text);
        self.settle().await;
        self.placed()
    }

    async fn at(&mut self, line: Option<u64>) -> Vec<&str> {
        self.opened.pane.view.place().send_replace(line);
        self.settle().await;
        self.placed()
    }

    fn cursor(&self) -> (u16, u16) {
        let at = self.opened.pane.painter.cursor().unwrap();
        (at.x, at.y)
    }

    fn placed(&self) -> Vec<&str> {
        self.shown.placed.values().map(String::as_str).collect()
    }
}

async fn settle(pane: &mut Pane, shown: &mut Shown) {
    while let Some(frame) = pane.frame().await {
        shown.paint(&String::from_utf8(frame).unwrap());
    }
}

fn picture(id: u32, keys: &str) -> String {
    format!("\x1b]7503;picture;i={id};p=0;path=/store/{id}.png;{keys}\x1b\\")
}

#[tokio::test(start_paused = true)]
async fn oe9_a_picture_shows_where_the_program_put_it_and_moves_the_cursor_as_today() {
    let mut pictured = Pictured::with(6, &format!("ab{}cd", picture(1, "a=T;c=4;r=3"))).await;
    assert_eq!(pictured.placed(), ["1.png at 2,0 4x3"]);
    assert_eq!(pictured.opened.row(0), "ab");
    assert_eq!(pictured.opened.row(2), "cd");
    assert_eq!(pictured.cursor(), (8, 2), "right of its last row");

    let still = format!("\x1b[5;18H{}x", picture(2, "a=T;c=9;r=2;C=1"));
    assert_eq!(
        pictured.after(&still).await,
        ["1.png at 2,0 4x3", "2.png at 17,4 9x2"]
    );
    assert_eq!(pictured.opened.row(4), "x");
    assert_eq!(pictured.cursor(), (18, 4), "the program keeps its place");

    let edge = format!("\x1b[6;18H{}y", picture(3, "a=T;c=9;r=3"));
    assert_eq!(
        pictured.after(&edge).await,
        [
            "1.png at 2,0 4x3 rows 2..3",
            "2.png at 17,2 9x2",
            "3.png at 17,3 9x3"
        ],
        "its rows scroll the screen"
    );
    assert_eq!(pictured.opened.row(5), "y");
    assert_eq!(pictured.cursor(), (19, 5), "at the edge");

    let unshown = [
        picture(4, "a=T"),
        picture(4, "a=t;c=2;r=2"),
        "\x1b]7503;picture;i=9;p=0;a=p;c=2;r=2\x1b\\".into(),
        "\x1b]7503;other;i=9\x1b\\".into(),
    ];
    let before = pictured.placed().len();
    pictured.after("\x1b[H").await;
    for text in unshown {
        assert_eq!(pictured.after(&text).await.len(), before, "{text:?}");
    }
    pictured.after("Z").await;
    assert!(pictured.opened.row(0).starts_with('Z'));
}

#[tokio::test(start_paused = true)]
async fn oe9_a_picture_stays_on_its_rows_at_every_scroll_place() {
    let text = format!("{}{}\r\n", numbered(0..3), picture(1, "a=T;c=4;r=3"));
    let mut pictured = Pictured::with(6, &text).await;
    assert_eq!(pictured.placed(), ["1.png at 0,2 4x3"]);
    assert_eq!(pictured.after(&numbered(6..8)).await, ["1.png at 0,0 4x3"]);
    assert_eq!(
        pictured.after("\r\n").await,
        ["1.png at 0,0 4x3 rows 1..3"],
        "partly off the top"
    );
    assert!(pictured.after(&numbered(9..30)).await.is_empty());
    assert_eq!(pictured.at(Some(1)).await, ["1.png at 0,2 4x3"]);
    assert_eq!(pictured.at(Some(5)).await, ["1.png at 0,0 4x3 rows 2..3"]);
    let drawn = pictured.shown.drawn;
    assert_eq!(
        pictured.after(&numbered(30..40)).await,
        ["1.png at 0,0 4x3 rows 2..3"],
        "a scrolled place stays"
    );
    assert_eq!(pictured.shown.drawn, drawn, "and draws nothing again");
    assert!(pictured.at(None).await.is_empty());
    assert!(pictured.at(Some(9)).await.is_empty());
    assert_eq!(pictured.at(Some(3)).await, ["1.png at 0,0 4x3"]);
}

#[tokio::test(start_paused = true)]
async fn oe9_a_resize_keeps_a_picture_on_its_rows() {
    let long = "w".repeat(usize::from(WIDTH) + 10);
    let text = format!("{long}\r\nabc{}", picture(1, "a=T;c=4;r=2;C=1"));
    let mut pictured = Pictured::with(6, &text).await;
    assert_eq!(pictured.placed(), ["1.png at 3,2 4x2"]);
    for (cols, rows, at) in [(10, 6, 3), (40, 6, 1), (40, 3, 1), (WIDTH, 6, 2)] {
        let Opened { terminals, id, .. } = &pictured.opened;
        terminals.resize_read_only(id, cols, rows).unwrap();
        pictured.settle().await;
        assert_eq!(
            pictured.placed(),
            [format!("1.png at 3,{at} 4x2")],
            "{cols}x{rows}"
        );
        assert_eq!(pictured.opened.row(at), "abc");
    }
}

#[tokio::test(start_paused = true)]
async fn oe9_a_view_opened_later_shows_the_pictures_already_printed() {
    let text = format!(
        "{}{}{}",
        picture(1, "a=T;c=4;r=2"),
        picture(2, "a=T;U=1;c=3;r=2"),
        numbered(0..9)
    );
    let mut first = Pictured::with(6, &text).await;
    first.at(Some(0)).await;
    let Opened { terminals, id, .. } = &first.opened;
    let mut pane = Pane::new(terminals, id, WIDTH, 6);
    pane.view = terminals.subscribe_view(id, Some(0)).unwrap();
    let mut second = Shown::default();
    settle(&mut pane, &mut second).await;
    assert_eq!(first.placed(), ["1.png at 0,0 4x2"]);
    assert_eq!(second.placed, first.shown.placed);
    assert_eq!(second.known, first.shown.known);
    assert_eq!(
        second.known["2"], "2.png 3x2",
        "the size placeholders scale by"
    );

    let mut reused = Shown::default();
    reused.paint(&format!(
        "\x1b[1;1H{}{}",
        picture(8, "a=T;c=4;r=2;C=1"),
        picture(9, "U=1;c=3;r=2")
    ));
    let mut pane = Pane::new(terminals, id, WIDTH, 6);
    settle(&mut pane, &mut reused).await;
    assert!(reused.placed.is_empty(), "a reused painter forgets");
    assert_eq!(reused.known, second.known);
}

#[tokio::test(start_paused = true)]
async fn oe9_a_deleted_or_replaced_picture_leaves_the_view() {
    let other = "\x1b]7503;picture;i=1;p=7;path=/store/b.png;a=T;c=1;r=1;C=1\x1b\\";
    let start = format!(
        "{}{}{other}{}",
        picture(2, "a=T;U=1;c=3;r=2"),
        picture(1, "a=T;c=4;r=2;C=1"),
        picture(3, "a=T;c=2;r=2;C=1")
    );
    let mut pictured = Pictured::with(6, &start).await;
    let all = ["1.png at 0,0 4x2", "b.png at 0,0 1x1", "3.png at 0,0 2x2"];
    assert_eq!(pictured.placed(), all);

    let moved = "\x1b[3;2H\x1b]7503;picture;i=1;p=0;path=/store/c.png;a=T;c=4;r=2;C=1\x1b\\";
    let drawn = pictured.shown.drawn;
    assert_eq!(
        pictured.after(moved).await,
        ["c.png at 1,2 4x2", "b.png at 0,0 1x1", "3.png at 0,0 2x2"]
    );
    assert_eq!(pictured.shown.drawn, drawn + 1, "only the new one is drawn");
    let delete = |keys: &str| format!("\x1b]7503;delete;{keys}\x1b\\");
    assert_eq!(
        pictured.after(&delete("a=d;d=i;i=1;p=7")).await,
        ["c.png at 1,2 4x2", "3.png at 0,0 2x2"]
    );
    assert_eq!(pictured.after(&delete("a=d;d=z;i=1")).await.len(), 2);
    assert_eq!(
        pictured.after(&delete("a=d;d=I;i=1")).await,
        ["3.png at 0,0 2x2"]
    );
    assert_eq!(pictured.shown.known["2"], "2.png 3x2");
    pictured.after(&delete("a=d;d=I;i=2")).await;
    assert!(!pictured.shown.known.contains_key("2"));
    assert!(pictured.after(&delete("a=d")).await.is_empty());
    assert!(pictured.shown.known.is_empty());
}

const MOVES: [(&str, &str); 20] = [
    ("\x1b[10;1H\n\n", "-2 -1 0 1 2 3 4 5 6 7"),
    ("\x1b[1;6r\x1b[6;1H\n\n\n", "-3 -2 -1 0 1 2 6 7 8 9"),
    ("\x1b[3;6r\x1b[6;1H\n", "0 1 2 3 4 5 6 7 8 9"),
    ("\x1b[H\x1bM", "0 1 2 3 4 5 6 7 8 9"),
    ("\x1b[4;1H\x1b[2L", "0 1 2 5 6 7 8 9 - -"),
    ("\x1b[4;1H\x1b[2M", "0 1 2 - - 3 4 5 6 7"),
    ("\x1b[1;6r\x1b[4;1H\x1b[2L", "0 1 2 5 - - 6 7 8 9"),
    ("\x1b[1;6r\x1b[4;1H\x1b[2M", "0 1 2 - - 3 6 7 8 9"),
    ("\x1b[1;3r\x1b[7;1H\x1b[M", "0 1 2 3 4 5 6 7 8 9"),
    ("\x1b[3;6r\x1b[2S", "0 1 - - 2 3 6 7 8 9"),
    ("\x1b[3;6r\x1b[2T", "0 1 4 5 - - 6 7 8 9"),
    ("\x1b[T", "1 2 3 4 5 6 7 8 9 -"),
    ("\x1b[5;3H\x1b[J", "0 1 2 3 4 - - - - -"),
    ("\x1b[5;3H\x1b[1J", "- - - - 4 5 6 7 8 9"),
    ("\x1b[2J", "- - - - - - - - - -"),
    ("\x1b[5;1H\x1b[2Kover", "0 1 2 3 4 5 6 7 8 9"),
    ("\x1b[10;1H\n\n\n\x1b[2J", "-3 -2 -1 - - - - - - -"),
    ("\x1b[10;1H\n\n\n\x1b[3J", "- - - 0 1 2 3 4 5 6"),
    ("\x1b[?1049h\x1b[2J\n\x1b[?1049l", "0 1 2 3 4 5 6 7 8 9"),
    ("\x1bc", "- - - - - - - - - -"),
];

fn one_on_each_row() -> String {
    (0..10)
        .map(|y| format!("\x1b[{};1H{}", y + 1, picture(y, "a=T;c=1;r=1;C=1")))
        .collect()
}

fn on_rows(rows: &str, above: i32) -> Vec<String> {
    rows.split(' ')
        .enumerate()
        .filter_map(|(id, y)| Some((id, y.parse::<i32>().ok()? + above)))
        .filter(|(_, y)| (0..10).contains(y))
        .map(|(id, y)| format!("{id}.png at 0,{y} 1x1"))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn oe9_a_picture_moves_with_moved_rows_and_goes_with_erased_ones_as_today() {
    for (moves, rows) in MOVES {
        for cut in 0..=moves.len() {
            let mut pictured = Pictured::with(10, &format!("{}\x1b[m", one_on_each_row())).await;
            let (first, rest) = moves.split_at(cut);
            pictured.opened.print(first);
            assert_eq!(
                pictured.after(rest).await,
                on_rows(rows, 0),
                "{first:?} then {rest:?}"
            );
        }
        let mut pictured = Pictured::with(10, &(one_on_each_row() + moves)).await;
        assert_eq!(pictured.at(Some(0)).await, on_rows(rows, above(rows)));
    }
}

fn above(rows: &str) -> i32 {
    let first = rows.split(' ').next().and_then(|y| y.parse::<i32>().ok());
    -first.unwrap_or(0).min(0)
}

#[tokio::test(start_paused = true)]
async fn oe9_a_picture_partly_off_the_top_leaves_the_rows_a_program_erases() {
    for (erase, live, scrolled) in [
        ("\x1b[2J", "", "1.png at 0,0 4x5 rows 0..2"),
        (
            "\x1b[H\x1b[J",
            "1.png at 0,0 4x5 rows 2..3",
            "1.png at 0,0 4x5 rows 0..3",
        ),
        (
            "\x1b[2;1H\x1b[L",
            "1.png at 0,0 4x5 rows 2..3",
            "1.png at 0,0 4x5 rows 0..3",
        ),
    ] {
        let text = format!("{}\r\n\n\n", picture(1, "a=T;c=4;r=5"));
        let mut pictured = Pictured::with(6, &text).await;
        assert_eq!(pictured.placed(), ["1.png at 0,0 4x5 rows 2..5"]);
        assert_eq!(pictured.after(erase).await.concat(), live, "{erase:?}");
        assert_eq!(pictured.at(Some(0)).await, [scrolled], "{erase:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe9_each_screen_keeps_its_own_pictures() {
    let text = format!("\x1b[4;1H{}", picture(1, "a=T;c=4;r=2;C=1"));
    let mut pictured = Pictured::with(6, &text).await;
    let alternate = format!("\x1b[?1049h\x1b[2;3H{}", picture(2, "a=T;c=3;r=2;C=1"));
    assert_eq!(pictured.after(&alternate).await, ["2.png at 2,1 3x2"]);
    assert_eq!(
        pictured.after("\x1b[6;1H\n").await,
        ["2.png at 2,0 3x2"],
        "it scrolls with its rows"
    );
    assert!(pictured.after("\n").await.is_empty(), "and off the top");
    let again = format!("\x1b[2;3H{}", picture(2, "a=T;c=3;r=2;C=1"));
    pictured.after(&again).await;
    assert_eq!(pictured.after("\x1b[?1049l").await, ["1.png at 0,3 4x2"]);
    assert!(pictured.after("\x1b[?1049h").await.is_empty());
    assert_eq!(pictured.after("\x1b[?1049l").await, ["1.png at 0,3 4x2"]);
}

#[tokio::test(start_paused = true)]
async fn oe9_a_picture_split_over_reads_shows_once_and_leaves_no_text() {
    let text = format!("a{}b", picture(1, "a=T;c=4;r=1"));
    for cut in 0..text.len() {
        let mut pictured = Pictured::with(3, &text[..cut]).await;
        assert_eq!(
            pictured.after(&text[cut..]).await,
            ["1.png at 1,0 4x1"],
            "cut at {cut}"
        );
        assert_eq!(pictured.opened.row(0), "ab", "cut at {cut}");
        assert_eq!(pictured.cursor(), (6, 0), "cut at {cut}");
    }
}

#[tokio::test(start_paused = true)]
async fn oe9_a_thousand_pictures_and_more_keep_a_bounded_state() {
    let mut pictured = Pictured::with(6, "").await;
    let printed: String = (0..1500)
        .map(|id| format!("{}\r\n", picture(id, "a=T;c=1;r=1;C=1")))
        .collect();
    pictured.after(&printed).await;
    assert_eq!(pictured.shown.known.len(), 1000);
    assert_eq!(pictured.placed().len(), 5);
    assert_eq!(pictured.at(Some(500)).await.len(), 6);
    assert!(pictured.at(Some(494)).await.is_empty(), "the oldest went");

    let same = picture(7, "a=T;c=1;r=1;C=1").repeat(3000);
    pictured.at(None).await;
    pictured.after(&same).await;
    let mut later = Pane::new(&pictured.opened.terminals, &pictured.opened.id, WIDTH, 6);
    let first = later.frame().await.unwrap();
    assert!(first.len() < 80_000, "{} bytes", first.len());
}

fn drawn_by(bytes: &[u8]) -> String {
    let feed: Vec<String> = bytes.iter().map(|byte| format!("\\{byte:03o}")).collect();
    format!("printf '{}'; sleep 60", feed.concat())
}

#[tokio::test]
async fn oe9_a_program_that_prints_a_kitty_picture_shows_it_and_keeps_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let png = "iVBORw0KGgo=";
    let program = format!("ab\x1b_Ga=T,f=100,i=5,c=4,r=2;{png}\x1b\\cd");
    let spawned = terminals
        .spawn(sh(dir.path(), &drawn_by(program.as_bytes())))
        .await
        .unwrap();
    let mut view = terminals.subscribe_view(&spawned.id, None).unwrap();
    let mut painted = String::new();
    tokio::time::timeout(PATIENCE, async {
        while !painted.contains("cd") {
            let Some(Output::Bytes { bytes, .. }) = view.next().await else {
                panic!("the view ended")
            };
            painted.push_str(std::str::from_utf8(&bytes).unwrap());
        }
    })
    .await
    .unwrap();
    let mut shown = Shown::default();
    shown.paint(&painted);
    let placed: Vec<_> = shown.placed.values().collect();
    assert_eq!(placed.len(), 1);
    assert!(placed[0].ends_with(".png at 2,0 4x2"), "{placed:?}");
    let path = painted.split("path=").nth(1).unwrap();
    let path = std::path::Path::new(path.split(';').next().unwrap());
    terminals.snapshot(&spawned.id).unwrap();
    assert!(path.exists());
    terminals.kill(&spawned.id).await.ok();
}
