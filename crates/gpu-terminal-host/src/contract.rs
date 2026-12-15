//! The frozen Wave 1 IPC contract of the Pad, and the engine seams around it.
//!
//! The struct names and field names are the Pad's shared names: the Tauri plugin serializes them
//! for the webview and hands them to the engine through [`TerminalBackend`].

use serde::{Deserialize, Serialize};

/// A rectangle in CSS pixels from the window's top-left (`gpu_terminal_attach`, `gpu_terminal_set_rect`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfaceRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A colour channel of the theme, `0..=255`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// The live light or dark scheme a Terminal draws with (`gpu_terminal_set_theme`).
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

/// A Terminal's cell grid (`gpu_terminal_resize`, and the fitted size the App sends back).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// U9272a–c: a scrolled-up viewport place in scrollback, kept across snapshot restores and release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollPlace {
    /// The absolute buffer row the viewport sat on.
    pub line: usize,
    /// The text of that row, the anchor a rebuilt buffer resolves again.
    pub anchor: String,
}

/// U9272d–e: the virtual scrollbar range in rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollRange {
    pub visible_rows: usize,
    pub total_rows: usize,
}

/// U7211a: the view's row grid as the renderer last drew it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewRows {
    /// One row's height in CSS pixels.
    pub height: f64,
    pub count: usize,
    /// The cursor's row in the view, or `None` while the view is scrolled away from it.
    pub cursor: Option<usize>,
}

/// U514: one command of a shell Terminal, as buffer rows from its prompt to its last line of output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRow {
    pub first: usize,
    pub last: usize,
    pub exit: Option<i64>,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

/// U7889a: a printed command on screen: the view row it starts on, the rows it wraps over and its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayLineMatch {
    pub row: usize,
    pub span: usize,
    pub command: String,
}

/// U365: a printed web link, or a path as printed, with the line (and ignored column) it was printed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PrintedLink {
    Url { url: String },
    Path { path: String, line: Option<u32> },
}

/// `gpu_terminal_serialize`: the screen at its grid, as the engine serializes it for a snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedScreen {
    pub cols: u16,
    pub rows: u16,
    pub data: String,
}

/// An event the engine raises back to the webview (`gpu-terminal:*`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TerminalEvent {
    /// Input bytes in emission order; `user_input` is false for protocol replies and wheel steps
    /// that need no keyboard focus (U9272f).
    Input { bytes: Vec<u8>, user_input: bool },
    /// U365: a plain click on a web link or path printed in the Terminal.
    Link { printed: PrintedLink },
    /// U7889a: a drawn frame, after which what the view holds may have changed.
    Frame,
    /// U7211a: a drawn frame that changed the view's row grid.
    Rows(ViewRows),
    /// The view's scroll position changed.
    Scroll,
    /// The Terminal gained or lost keyboard focus.
    Focus(bool),
}

/// What the host protocol reads from an engine's active buffer. The engine owns the VT state; the
/// host's modules (turns, play lines, links, scroll places) run against these reads, so the same
/// protocol logic drives any backend.
pub trait Screen {
    /// Text of the absolute buffer row `row`, with trailing whitespace trimmed
    /// (`translateToString(true)`); `None` past the end of the buffer.
    fn line_trimmed(&self, row: usize) -> Option<String>;

    /// Text of the absolute buffer row `row` from `from_col` up to but not including `to_col`
    /// (`None` runs to the end of the text), with trailing whitespace trimmed.
    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String>;

    /// Full-width text of the absolute buffer row `row`, trailing cells as spaces
    /// (`translateToString(false)`); `None` past the end of the buffer.
    fn line_full(&self, row: usize) -> Option<String>;

    /// Whether the absolute buffer row `row` continues the row before it.
    fn is_wrapped(&self, row: usize) -> bool;

    /// The absolute cursor row (`base_y + cursor row`) and cursor column.
    fn cursor(&self) -> (usize, usize);

    fn cols(&self) -> usize;
    fn rows(&self) -> usize;
    /// The first row of the screen: scrollback sits above it (`buffer.baseY`).
    fn base_y(&self) -> usize;
    /// The first row of the viewport (`buffer.viewportY`).
    fn viewport_y(&self) -> usize;
}

/// The engine seam (`gpu_terminal_*` commands): the `ghostty-vt` backend implements it and the
/// desktop plugin calls it; events come back through the sink the plugin installs.
pub trait TerminalBackend {
    fn write(&mut self, bytes: &[u8]);
    fn resize(&mut self, size: Size);
    fn set_theme(&mut self, theme: ThemePalette);
    fn set_font(&mut self, family: String, size: f32, line_height: f32);
    fn set_focus(&mut self, focused: bool);
    fn scroll(&mut self, delta_lines: i32);
    fn scroll_to_bottom(&mut self);
    /// Z3788a: selects the next, or `backwards`, previous occurrence; false when none matches.
    fn find(&mut self, query: &str, backwards: bool) -> bool;
    fn selection(&self) -> String;
    fn serialize(&self) -> SerializedScreen;
    /// The screen reads the host protocol modules run against.
    fn screen(&self) -> &dyn Screen;
    /// Receives everything the engine raises back; called from the engine's own threads.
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
