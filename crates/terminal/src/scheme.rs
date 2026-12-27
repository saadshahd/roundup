use crate::{Error, Keys};
use contracts::terminal::{Scheme, SchemeParams};
use std::io::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Query {
    Foreground,
    Background,
    DeviceAttributes,
    Scheme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Ask(Query),
    Notices(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Palette {
    pub scheme: Scheme,
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub cursor: [u8; 3],
    pub ansi: [[u8; 3]; 16],
}

impl Palette {
    pub fn parse(params: &SchemeParams) -> Result<Self, Error> {
        Ok(Self {
            scheme: params.scheme,
            background: hex(&params.background)?,
            foreground: hex(&params.foreground)?,
            cursor: hex(&params.cursor)?,
            ansi: sixteen(&params.palette)?,
        })
    }

    pub fn answer(&self, query: Query, out: &mut Keys) {
        match query {
            Query::Foreground => osc_colour(10, self.foreground, out),
            Query::Background => osc_colour(11, self.background, out),
            Query::DeviceAttributes => out.extend_from_slice(b"\x1b[?62;22c"),
            Query::Scheme => self.notice(out),
        }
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

fn sixteen(palette: &[String]) -> Result<[[u8; 3]; 16], Error> {
    palette
        .iter()
        .map(|colour| hex(colour))
        .collect::<Result<Vec<_>, _>>()?
        .try_into()
        .map_err(|_| Error::InvalidParams("palette holds 16 colours".to_owned()))
}

fn osc_colour(code: u8, [r, g, b]: [u8; 3], out: &mut Keys) {
    let _ = write!(
        out,
        "\x1b]{code};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}\x1b\\"
    );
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

#[cfg(not(feature = "ghostty-vt"))]
pub(crate) fn from_osc(params: &[&[u8]]) -> Option<Request> {
    match params {
        [b"10", b"?"] => Some(Request::Ask(Query::Foreground)),
        [b"11", b"?"] => Some(Request::Ask(Query::Background)),
        _ => None,
    }
}

#[cfg(not(feature = "ghostty-vt"))]
pub(crate) fn from_csi(
    first: Option<u8>,
    second: Option<u8>,
    params: &[&[u16]],
    last: char,
) -> Option<Request> {
    match (first, second, last) {
        (None, None, 'c') if matches!(params, [] | [[] | [0]]) => {
            Some(Request::Ask(Query::DeviceAttributes))
        }
        (Some(b'?'), None, 'n') if params == [&[996u16][..]] => Some(Request::Ask(Query::Scheme)),
        (Some(b'?'), None, 'h' | 'l') if params.contains(&&[2031u16][..]) => {
            Some(Request::Notices(last == 'h'))
        }
        _ => None,
    }
}
