pub(super) fn as_today(reply: &[u8]) -> Option<String> {
    let reply = std::str::from_utf8(reply).ok()?;
    if let Some(clipboard) = reply.strip_prefix("\x1b]52;") {
        let text = clipboard.trim_end_matches(['\x07', '\x1b', '\\']);
        return Some(format!("\x1b]52;{text}\x07"));
    }
    if reply.starts_with("\x1b]") {
        return Some(colours(reply));
    }
    if reply.starts_with("\x1bP") {
        return setting(reply).map(str::to_owned);
    }
    let report = reply.strip_prefix("\x1b[")?;
    if let Some(mode) = report.strip_suffix("$y") {
        return mode_report(mode);
    }
    if report.starts_with('>') && report.ends_with('c') {
        return Some("\x1b[>0;276;0c".to_owned());
    }
    match (report.strip_prefix('?'), report.strip_suffix('R')) {
        (Some(private), Some(_)) => private
            .strip_suffix(";1R")
            .map(|place| format!("\x1b[?{place}R")),
        (None, Some(_)) => Some(reply.to_owned()),
        _ => (report == "0n").then(|| reply.to_owned()),
    }
}

fn colours(reply: &str) -> String {
    reply
        .split("\x1b]")
        .filter(|colour| colour.starts_with("4;") || colour.starts_with("12;"))
        .map(|colour| {
            let colour = colour.trim_end_matches(['\x07', '\x1b', '\\']);
            format!("\x1b]{colour}\x1b\\")
        })
        .collect()
}

fn setting(reply: &str) -> Option<&str> {
    let known = reply.strip_prefix("\x1bP1$r");
    match reply.trim_end_matches(['\x1b', '\\']).chars().last()? {
        'q' if !reply.contains('"') => known.map(|_| "\x1bP1$r2 q\x1b\\"),
        's' => Some("\x1bP0$r\x1b\\"),
        'm' => Some("\x1bP1$r0m\x1b\\"),
        _ => (known.is_some() || reply.starts_with("\x1bP0$r")).then_some(reply),
    }
}

fn mode_report(report: &str) -> Option<String> {
    let private = report.strip_prefix('?');
    let (mode, state) = private.unwrap_or(report).split_once(';')?;
    let number: u32 = mode.parse().ok()?;
    let state = if private.is_some() {
        private_mode(number, state)
    } else {
        ansi_mode(number, state)
    };
    let mark = private.map_or("", |_| "?");
    Some(format!("\x1b[{mark}{number};{state}$y"))
}

fn private_mode(mode: u32, state: &str) -> &str {
    match mode {
        1 | 6 | 7 | 9 | 25 | 45 | 47 | 66 | 1000 | 1002 | 1003 | 1004 | 1006 | 1016 | 1047
        | 1049 | 2004 | 2026 => state,
        1048 => "1",
        12 => "2",
        8 => "3",
        67 | 1005 | 1015 => "4",
        _ => "0",
    }
}

fn ansi_mode(mode: u32, state: &str) -> &str {
    match mode {
        4 | 20 => state,
        12 => "3",
        2 => "4",
        _ => "0",
    }
}

#[cfg(test)]
mod tests {
    use crate::scheme;
    use crate::screen_ghostty::GhosttyScreen;
    use contracts::terminal::{Scheme, SchemeParams};

    #[derive(serde::Deserialize)]
    struct Question {
        ask: String,
        today: String,
        #[serde(default)]
        copies: Vec<String>,
        view: Option<String>,
    }

    const LIGHT: [&str; 16] = [
        "#000000", "#c82829", "#718c00", "#eab700", "#4271ae", "#8959a8", "#3e999f", "#bfbfbf",
        "#000000", "#c82829", "#718c00", "#eab700", "#4271ae", "#8959a8", "#3e999f", "#ffffff",
    ];

    fn asked(ask: &str) -> (String, Vec<String>) {
        let mut screen = GhosttyScreen::new(24, 80, 100).unwrap();
        let light = scheme::Palette::parse(&SchemeParams {
            scheme: Scheme::Light,
            background: "#ffffff".into(),
            foreground: "#4d4d4c".into(),
            cursor: "#4d4d4c".into(),
            palette: LIGHT.map(str::to_owned).to_vec(),
        });
        screen.wear(light.ok()).unwrap();
        let seen = screen.feed_seen(ask.as_bytes());
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (
            text(seen.replies),
            seen.copies.into_iter().map(text).collect(),
        )
    }

    #[test]
    fn oe8_the_view_answers_as_the_table_of_questions_says() {
        let table = include_str!("../tests/fixtures/oe8_answers.json");
        let questions: Vec<Question> = serde_json::from_str(table).unwrap();
        let differ: Vec<_> = questions
            .into_iter()
            .filter_map(|question| {
                let told = (question.view.unwrap_or(question.today), question.copies);
                let heard = asked(&question.ask);
                (heard != told).then_some((question.ask, told, heard))
            })
            .collect();
        assert!(differ.is_empty(), "{} differ: {differ:#?}", differ.len());
    }

    #[test]
    fn oe8_a_new_size_is_not_written_to_the_program() {
        let mut screen = GhosttyScreen::new(24, 80, 100).unwrap();
        screen.feed_seen(b"\x1b[?2048h");
        screen.resize(30, 100, 100);
        assert!(screen.feed_seen(b"a").replies.is_empty());
    }
}
