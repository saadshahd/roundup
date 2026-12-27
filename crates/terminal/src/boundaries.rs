use super::view::RowMove;

const PICTURE: &[u8] = b"7503;";

pub(super) enum Boundary {
    AltEnter,
    HistoryLoss,
    Picture,
    Rows(RowMove),
}

#[derive(Clone, Copy, Default)]
pub(super) enum BoundaryScan {
    #[default]
    Ground,
    Esc,
    Osc(usize),
    CsiStart,
    Csi {
        first: u16,
        more: bool,
    },
    DecPriv {
        param: u16,
        has_alt: bool,
    },
}

impl BoundaryScan {
    pub(super) fn step(&mut self, byte: u8) -> Option<Boundary> {
        let mut reached = None;
        *self = match (*self, byte) {
            (Self::Esc, b'c') => {
                reached = Some(Boundary::HistoryLoss);
                Self::Ground
            }
            (_, 0x1b) => Self::Esc,
            (Self::Esc, b'[') => Self::CsiStart,
            (Self::Esc, b']') => Self::Osc(0),
            (Self::Osc(at), _) if PICTURE.get(at) == Some(&byte) => {
                if at + 1 == PICTURE.len() {
                    reached = Some(Boundary::Picture);
                    Self::Ground
                } else {
                    Self::Osc(at + 1)
                }
            }
            (Self::CsiStart, b'?') => Self::DecPriv {
                param: 0,
                has_alt: false,
            },
            (Self::DecPriv { param, has_alt }, b'0'..=b'9') => Self::DecPriv {
                param: param
                    .saturating_mul(10)
                    .saturating_add(u16::from(byte - b'0')),
                has_alt,
            },
            (Self::DecPriv { param, has_alt }, b';') => Self::DecPriv {
                param: 0,
                has_alt: has_alt || is_alt_mode(param),
            },
            (Self::DecPriv { param, has_alt }, b'h') => {
                if has_alt || is_alt_mode(param) {
                    reached = Some(Boundary::AltEnter);
                }
                Self::Ground
            }
            (Self::CsiStart, b'0'..=b'9') => Self::Csi {
                first: u16::from(byte - b'0'),
                more: false,
            },
            (Self::Csi { first, more: false }, b'0'..=b'9') => Self::Csi {
                first: first
                    .saturating_mul(10)
                    .saturating_add(u16::from(byte - b'0')),
                more: false,
            },
            (Self::Csi { first, .. }, b'0'..=b';') => Self::Csi { first, more: true },
            (Self::CsiStart, b';') => Self::Csi {
                first: 0,
                more: true,
            },
            (Self::CsiStart, _) => {
                reached = rows_moved(0, false, byte);
                Self::Ground
            }
            (Self::Csi { first, more }, _) => {
                reached = rows_moved(first, more, byte);
                Self::Ground
            }
            _ => Self::Ground,
        };
        reached
    }
}

fn rows_moved(count: u16, more: bool, by: u8) -> Option<Boundary> {
    match (by, count) {
        (b'J', 3) if !more => Some(Boundary::HistoryLoss),
        (b'r', _) => Some(Boundary::Rows(RowMove { by, count })),
        (b'J' | b'L' | b'M' | b'S' | b'T', _) if !more => {
            Some(Boundary::Rows(RowMove { by, count }))
        }
        _ => None,
    }
}

fn is_alt_mode(param: u16) -> bool {
    matches!(param, 47 | 1047 | 1049)
}
