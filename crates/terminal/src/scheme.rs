use crate::{Error, Keys};
use contracts::terminal::{Scheme, SchemeParams};
use std::io::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Notices(bool),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub scheme: Scheme,
    background: [u8; 3],
    foreground: [u8; 3],
}

impl Palette {
    pub fn parse(params: &SchemeParams) -> Result<Self, Error> {
        Ok(Self {
            scheme: params.scheme,
            background: hex(&params.background)?,
            foreground: hex(&params.foreground)?,
        })
    }

    pub fn display(&self) -> serde_json::Value {
        let mut display = herdr::display();
        if let Some(fields) = display.as_object_mut() {
            fields.insert("fg".into(), hash_hex(self.foreground).into());
            fields.insert("bg".into(), hash_hex(self.background).into());
        }
        display
    }

    pub fn notice(&self, out: &mut Keys) {
        let code = match self.scheme {
            Scheme::Dark => 1,
            Scheme::Light => 2,
        };
        let _ = write!(out, "\x1b[?997;{code}n");
    }
}

fn hash_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn hex(text: &str) -> Result<[u8; 3], Error> {
    let bad = || Error::InvalidParams(format!("{text:?} is not a #rrggbb colour"));
    let digits = text.strip_prefix('#').ok_or_else(bad)?;
    let channel = |at: usize| {
        digits
            .get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    match (digits.len(), channel(0), channel(2), channel(4)) {
        (6, Some(r), Some(g), Some(b)) if digits.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Ok([r, g, b])
        }
        _ => Err(bad()),
    }
}

pub(crate) fn from_csi(
    first: Option<u8>,
    second: Option<u8>,
    params: &[&[u16]],
    last: char,
) -> Option<Request> {
    match (first, second, last) {
        (Some(b'?'), None, 'h' | 'l') if params.contains(&&[2031u16][..]) => {
            Some(Request::Notices(last == 'h'))
        }
        _ => None,
    }
}
