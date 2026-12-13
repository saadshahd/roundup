use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

fn parse_positive_ordinal(value: &str) -> Option<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[specta(type = String)]
#[schemars(with = "String")]
#[schemars(
    description = "A positive decimal count (an Attempt or a Status revision), a string on the wire.\nA malformed value fails at deserialize."
)]
pub struct Ordinal {
    digits: [u8; 19],
    len: u8,
}

impl Ordinal {
    pub fn new(n: i64) -> Option<Self> {
        (n > 0).then(|| Self::of(n))
    }

    pub fn parse(value: &str) -> Option<Self> {
        parse_positive_ordinal(value).map(Self::of)
    }

    pub fn first() -> Self {
        Self::of(1)
    }

    fn of(n: i64) -> Self {
        let mut digits = [0; 19];
        let mut len = 0;
        let mut rest = n;
        while rest > 0 {
            len += 1;
            rest /= 10;
        }
        rest = n;
        for slot in digits.iter_mut().take(len).rev() {
            *slot = b'0' + (rest % 10) as u8;
            rest /= 10;
        }
        Self {
            digits,
            len: len as u8,
        }
    }

    pub fn next(&self) -> Option<Self> {
        self.get().checked_add(1).and_then(Self::new)
    }

    pub fn as_str(&self) -> &str {
        self.digits
            .get(..usize::from(self.len))
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .unwrap_or_default()
    }

    pub fn get(&self) -> i64 {
        self.as_str().parse().unwrap_or_default()
    }
}

impl Ord for Ordinal {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.len, self.digits).cmp(&(other.len, other.digits))
    }
}

impl PartialOrd for Ordinal {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl TryFrom<String> for Ordinal {
    type Error = crate::Error;

    fn try_from(value: String) -> Result<Self, crate::Error> {
        Self::parse(&value).ok_or(crate::Error::InvalidOrdinal(value))
    }
}

impl From<Ordinal> for String {
    fn from(value: Ordinal) -> String {
        value.as_str().to_owned()
    }
}

macro_rules! ordinal_eq {
    ($($other:ty),*) => {$(
        impl PartialEq<$other> for Ordinal {
            fn eq(&self, other: &$other) -> bool {
                *self.as_str() == **other
            }
        }
        impl PartialEq<Ordinal> for $other {
            fn eq(&self, other: &Ordinal) -> bool {
                *other.as_str() == **self
            }
        }
    )*};
}
ordinal_eq!(&str, String);

impl std::ops::Deref for Ordinal {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for Ordinal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
