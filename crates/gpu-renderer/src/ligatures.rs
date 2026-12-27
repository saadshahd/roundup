use crate::types::RenderCell;

/// The strings `@xterm/addon-ligatures` 0.11 joins when the page cannot read font files, which a
/// `WKWebView` cannot. Longest first, as the addon sorts them.
const JOINED: [&str; 60] = [
    "<---->", "<====>", "<--->", "<===>", "<!---", "<---", "--->", "<===", "===>", "<-->", "<==>",
    "!===", "<!--", "<--", "<<-", "->>", "-->", "<==", "<<=", "=>>", "==>", ">>=", "<->", "<=>",
    ":::", "<~~", "</>", "~~>", "===", "!==", "<*>", "<|>", "+++", "<-", "->", "<=", "=>", ">=",
    "::", "</", "/>", "==", "!=", "/=", "~=", "<>", "<:", ":=", "*=", "*+", "<*", "*>", "<|", "|>",
    "+*", "=*", "=:", ":>", "/*", "*/",
];

const LONGEST: usize = 6;

fn same_style(a: &RenderCell, b: &RenderCell) -> bool {
    a.fg == b.fg && a.bg == b.bg && a.flags == b.flags
}

/// How many cells, from the first, xterm.js draws as one string; 1 for a cell drawn alone.
pub(crate) fn joined_cells(cells: &[RenderCell]) -> usize {
    let mut text = [0u8; LONGEST];
    let mut len = 0usize;
    let Some(first) = cells.first() else {
        return 1;
    };
    for (slot, cell) in text.iter_mut().zip(cells) {
        match cell.text.single_char().map(u8::try_from) {
            Some(Ok(byte)) if byte.is_ascii_punctuation() && same_style(first, cell) => {
                *slot = byte;
                len += 1;
            }
            _ => break,
        }
    }
    let text = text.get(..len).unwrap_or(&[]);
    JOINED
        .iter()
        .find(|joined| text.starts_with(joined.as_bytes()))
        .map_or(1, |joined| joined.len())
}
