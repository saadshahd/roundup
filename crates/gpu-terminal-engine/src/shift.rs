use ghostty_vt::{GHOSTTY_MODS_ALT, GHOSTTY_MODS_CTRL, GHOSTTY_MODS_SHIFT, Mods};

pub(crate) fn consumes_shift(mods: Mods, text: Option<&str>) -> bool {
    mods & GHOSTTY_MODS_SHIFT != 0
        && mods & (GHOSTTY_MODS_CTRL | GHOSTTY_MODS_ALT) == 0
        && text.is_some_and(|t| !t.is_empty())
}

pub(crate) fn unshift(cp: u32) -> u32 {
    let Some(ch) = char::from_u32(cp) else {
        return cp;
    };
    let mapped = match ch {
        '!' => '1',
        '@' => '2',
        '#' => '3',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        ')' => '0',
        '_' => '-',
        '+' => '=',
        '{' => '[',
        '}' => ']',
        '|' => '\\',
        ':' => ';',
        '"' => '\'',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        '~' => '`',
        c => c.to_lowercase().next().unwrap_or(c),
    };
    u32::from(mapped)
}
