use ghostty_vt::{
    GHOSTTY_MODS_ALT, GHOSTTY_MODS_CTRL, GHOSTTY_MODS_SHIFT, Key, KeyAction, KeyEvent, Mods,
};

use crate::EngineError;

pub(crate) fn key_event(
    action: KeyAction,
    key: Key,
    mods: Mods,
    text: Option<&str>,
    unshifted_codepoint: Option<u32>,
) -> Result<KeyEvent, EngineError> {
    let consumed = consumes_shift(mods, text);
    let sent = if consumed {
        mods & !GHOSTTY_MODS_SHIFT
    } else {
        mods
    };
    let mut event = KeyEvent::new()?;
    event.action(action).key(key).mods(sent);
    if let Some(cp) = unshifted_codepoint {
        event.unshifted_codepoint(if mods & GHOSTTY_MODS_SHIFT != 0 {
            unshift(cp)
        } else {
            cp
        });
        if consumed {
            event.consumed_mods(GHOSTTY_MODS_SHIFT);
        }
    }
    if let Some(text) = text {
        event.text(text);
    }
    Ok(event)
}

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
