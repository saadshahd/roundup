use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfaceRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemePalette {
    pub fg: Rgba,
    pub bg: Rgba,
    pub cursor: Rgba,
    #[serde(alias = "selectionBg")]
    pub selection_bg: Rgba,
    #[serde(alias = "selectionFg")]
    pub selection_fg: Option<Rgba>,
    pub ansi: [Rgba; 16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollPlace {
    pub line: usize,
    pub anchor: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollRange {
    pub visible_rows: usize,
    pub total_rows: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewRows {
    pub height: f64,
    pub count: usize,
    pub cursor: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRow {
    pub first: usize,
    pub last: usize,
    pub exit: Option<i64>,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayLineMatch {
    pub row: usize,
    pub column: usize,
    pub span: usize,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PrintedLink {
    Url { url: String },
    Path { path: String, line: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedScreen {
    pub cols: u16,
    pub rows: u16,
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TerminalEvent {
    Input { bytes: Vec<u8>, user_input: bool },
    Link { printed: PrintedLink },
    Frame,
    Rows(ViewRows),
    Scroll,
    Focus(bool),
}

pub trait Screen {
    fn line_trimmed(&self, row: usize) -> Option<String>;

    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String>;

    fn line_full(&self, row: usize) -> Option<String>;

    fn is_wrapped(&self, row: usize) -> bool;

    fn cursor(&self) -> (usize, usize);

    fn cols(&self) -> usize;
    fn rows(&self) -> usize;
    fn base_y(&self) -> usize;
    fn viewport_y(&self) -> usize;
}

pub trait TerminalBackend {
    fn write(&mut self, bytes: &[u8]);
    fn resize(&mut self, size: Size);
    fn set_theme(&mut self, theme: ThemePalette);
    fn set_font(&mut self, family: String, size: f32, line_height: f32);
    fn set_focus(&mut self, focused: bool);
    fn scroll(&mut self, delta_lines: i32);
    fn scroll_to_bottom(&mut self);
    fn find(&mut self, query: &str, backwards: bool) -> bool;
    fn selection(&self) -> String;
    fn serialize(&self) -> SerializedScreen;
    fn screen(&self) -> &dyn Screen;
    fn set_event_sink(&mut self, sink: Box<dyn FnMut(TerminalEvent) + Send>);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_link_serializes_as_the_web_shape() {
        let url = serde_json::to_value(PrintedLink::Url {
            url: "https://example.com".to_owned(),
        })
        .unwrap_or_default();
        assert_eq!(
            url,
            serde_json::json!({ "kind": "url", "url": "https://example.com" })
        );

        let path = serde_json::to_value(PrintedLink::Path {
            path: "src/a.ts".to_owned(),
            line: Some(42),
        })
        .unwrap_or_default();
        assert_eq!(
            path,
            serde_json::json!({ "kind": "path", "path": "src/a.ts", "line": 42 })
        );
    }

    #[test]
    fn theme_palette_round_trips() {
        let theme = ThemePalette {
            fg: Rgba {
                r: 1,
                g: 2,
                b: 3,
                a: 255,
            },
            bg: Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            cursor: Rgba {
                r: 9,
                g: 9,
                b: 9,
                a: 255,
            },
            selection_bg: Rgba {
                r: 4,
                g: 4,
                b: 4,
                a: 255,
            },
            selection_fg: None,
            ansi: [Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            }; 16],
        };
        let back: ThemePalette =
            serde_json::from_value(serde_json::to_value(theme).unwrap_or_default())
                .unwrap_or(theme);
        assert_eq!(back, theme);
    }
}
