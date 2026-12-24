//! Message receipts in a Claude transcript.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const MSG_ID_PREFIX: &str = "00000000-0000-4000-8000-";

/// The transcript `msg_id` of Message `id`.
pub fn msg_id(id: u32) -> String {
    format!("{MSG_ID_PREFIX}{id:012x}")
}

fn message_of(msg_id: &str) -> Option<u32> {
    u32::from_str_radix(msg_id.strip_prefix(MSG_ID_PREFIX)?, 16).ok()
}

/// The ids of the peer Messages recorded in the complete lines of the transcript at `path`
/// after byte `from`, and the end of the last complete line.
pub fn recorded(path: &Path, from: u64) -> (Vec<u32>, u64) {
    let Ok(file) = std::fs::File::open(path) else {
        return (Vec::new(), from);
    };
    recorded_from(file, from)
}

/// [`recorded`] over an open transcript.
pub fn recorded_from(mut file: impl Read + Seek, from: u64) -> (Vec<u32>, u64) {
    scan(&mut file, from)
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

// Not generic, so the scanner is compiled in this crate, at this crate's opt-level.
fn scan(file: &mut dyn ReadSeek, from: u64) -> (Vec<u32>, u64) {
    let mut read = || -> std::io::Result<_> {
        let end = file.seek(SeekFrom::End(0))?;
        let start = from.min(end);
        file.seek(SeekFrom::Start(start))?;
        let line = ReceiptLine {
            reader: std::cell::RefCell::new(BufReader::new(file.take(end - start))),
            complete: std::cell::Cell::new(false),
            bytes: std::cell::Cell::new(0),
            valid: std::cell::Cell::new(true),
            pending: std::cell::RefCell::new(([0; 256], 0, 0)),
        };
        let mut de = serde_json::Deserializer::from_reader(&line);
        let mut ids = Vec::new();
        let mut cursor = start;
        loop {
            use serde::de::DeserializeSeed;
            let result = ReceiptFields::Record.deserialize(&mut de).and_then(|id| {
                de.end()?;
                Ok(id)
            });
            if let Err(error) = &result
                && error.is_io()
            {
                return Err(std::io::Error::other(error.to_string()));
            }
            std::io::copy(&mut &line, &mut std::io::sink())?;
            if !line.complete.get() {
                break;
            }
            cursor = start + line.bytes.get();
            if line.valid.get()
                && let Ok((_, Some(id))) = &result
            {
                ids.push(*id);
            }
            if result.is_err() {
                de = serde_json::Deserializer::from_reader(&line);
            }
            line.complete.set(false);
            line.valid.set(true);
        }
        Ok((ids, cursor))
    };
    read().unwrap_or_else(|_| (Vec::new(), from))
}

enum ReceiptFields {
    Record,
    Attachment,
    Origin,
    Text,
}
impl<'de> serde::de::DeserializeSeed<'de> for ReceiptFields {
    type Value = (bool, Option<u32>);
    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        de.deserialize_any(self)
    }
}
impl<'de> serde::de::Visitor<'de> for ReceiptFields {
    type Value = (bool, Option<u32>);
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("receipt fields")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        use serde::Deserialize;
        #[derive(Deserialize)]
        #[serde(field_identifier)]
        enum Field {
            #[serde(rename = "origin")]
            Origin,
            #[serde(rename = "attachment")]
            Attachment,
            #[serde(rename = "kind")]
            Kind,
            #[serde(rename = "msg_id")]
            MsgId,
            #[serde(other)]
            Other,
        }
        let mut origin = (false, None);
        let mut attachment = None;
        let mut kind = false;
        let mut id = None;
        while let Some(field) = map.next_key::<Field>()? {
            match (&self, field) {
                (Self::Record | Self::Attachment, Field::Origin) => {
                    origin = map.next_value_seed(ReceiptFields::Origin)?
                }
                (Self::Record, Field::Attachment) => {
                    attachment = map.next_value_seed(ReceiptFields::Attachment)?.1
                }
                (Self::Origin, Field::Kind) => kind = map.next_value_seed(ReceiptFields::Text)?.0,
                (Self::Origin, Field::MsgId) => id = map.next_value_seed(ReceiptFields::Text)?.1,
                _ => {
                    map.next_value::<Skipped>()?;
                }
            }
        }
        Ok((
            !matches!(self, Self::Text),
            if matches!(self, Self::Origin) {
                kind.then_some(id).flatten()
            } else if origin.0 {
                origin.1
            } else {
                attachment
            },
        ))
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<Skipped>()?.is_some() {}
        Ok((false, None))
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(if matches!(self, Self::Text) {
            (value == "peer", message_of(value))
        } else {
            (false, None)
        })
    }
}

struct ReceiptLine<R> {
    reader: std::cell::RefCell<R>,
    complete: std::cell::Cell<bool>,
    bytes: std::cell::Cell<u64>,
    valid: std::cell::Cell<bool>,
    pending: std::cell::RefCell<([u8; 256], usize, usize)>,
}

fn scratch_error() -> std::io::Error {
    std::io::Error::other("receipt scratch range out of bounds")
}

fn store(out: &mut [u8], at: usize, bytes: &[u8]) -> std::io::Result<()> {
    out.get_mut(at..at + bytes.len())
        .ok_or_else(scratch_error)?
        .copy_from_slice(bytes);
    Ok(())
}

impl<R: BufRead> ReceiptLine<R> {
    fn byte(&self) -> std::io::Result<Option<u8>> {
        let mut reader = self.reader.borrow_mut();
        let next = reader.fill_buf()?.first().copied();
        if next.is_some() {
            reader.consume(1);
            self.bytes.set(self.bytes.get() + 1);
        }
        if next == Some(b'\n') {
            self.complete.set(true);
            return Ok(None);
        }
        Ok(next)
    }

    fn string(&self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut length = 1;
        store(out, 0, b"\"")?;
        let mut overflow = false;
        let mut high_surrogate = false;
        loop {
            let mut reader = self.reader.borrow_mut();
            let buffer = reader.fill_buf()?;
            let run = buffer
                .iter()
                .position(|b| !matches!(b, 0x20..=0x21 | 0x23..=0x5b | 0x5d..=0x7f))
                .unwrap_or(buffer.len());
            if run > 0 {
                if high_surrogate {
                    self.valid.set(false);
                }
                if !overflow && length + run < out.len() {
                    let chunk = buffer.get(..run).ok_or_else(scratch_error)?;
                    store(out, length, chunk)?;
                    length += run;
                } else {
                    overflow = true;
                }
                reader.consume(run);
                self.bytes.set(self.bytes.get() + run as u64);
                continue;
            }
            drop(reader);
            let Some(byte) = self.byte()? else {
                return Ok(0);
            };
            let mut unit = [0; 12];
            unit[0] = byte;
            let mut count = 1;
            match byte {
                b'"' => {
                    if high_surrogate {
                        self.valid.set(false);
                    }
                    if overflow {
                        store(out, 0, b"\"~\"")?;
                        return Ok(3);
                    }
                    store(out, length, b"\"")?;
                    return Ok(length + 1);
                }
                b'\\' => {
                    let Some(escape) = self.byte()? else {
                        return Ok(0);
                    };
                    unit[1] = escape;
                    count = 2;
                    if escape == b'u' {
                        let mut value = 0u16;
                        for slot in unit.iter_mut().skip(2).take(4) {
                            let Some(hex) = self.byte()? else {
                                return Ok(0);
                            };
                            *slot = hex;
                            if let Some(digit) = (hex as char).to_digit(16) {
                                value = (value << 4) | digit as u16;
                            } else {
                                self.valid.set(false);
                            }
                        }
                        count = 6;
                        if high_surrogate {
                            if !(0xdc00..=0xdfff).contains(&value) {
                                self.valid.set(false);
                            }
                            high_surrogate = false;
                        } else if (0xd800..=0xdbff).contains(&value) {
                            high_surrogate = true;
                        } else if (0xdc00..=0xdfff).contains(&value) {
                            self.valid.set(false);
                        }
                    } else {
                        if high_surrogate
                            || !matches!(
                                escape,
                                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't'
                            )
                        {
                            self.valid.set(false);
                        }
                        high_surrogate = false;
                    }
                }
                0x80..=0xff => {
                    if high_surrogate {
                        self.valid.set(false);
                    }
                    count = match byte {
                        0xc2..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf4 => 4,
                        _ => 1,
                    };
                    for slot in unit.iter_mut().skip(1).take(count - 1) {
                        let Some(next) = self.byte()? else {
                            return Ok(0);
                        };
                        *slot = next;
                    }
                    if unit
                        .get(..count)
                        .is_none_or(|bytes| std::str::from_utf8(bytes).is_err())
                    {
                        self.valid.set(false);
                    }
                }
                _ => {
                    self.valid.set(false);
                }
            }
            if !overflow && length + count < out.len() {
                let piece = unit.get(..count).ok_or_else(scratch_error)?;
                store(out, length, piece)?;
                length += count;
            } else {
                overflow = true;
            }
        }
    }
}

impl<R: BufRead> Read for &ReceiptLine<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut pending = self.pending.borrow_mut();
        let (buffer, offset, length) = &mut *pending;
        if *offset == *length {
            if self.complete.get() {
                return Ok(0);
            }
            let Some(byte) = self.byte()? else {
                return Ok(0);
            };
            *offset = 0;
            *length = if byte == b'"' {
                let length = self.string(buffer)?;
                if length == 0 {
                    self.valid.set(false);
                }
                length
            } else {
                buffer[0] = byte;
                1
            };
        }
        let count = out.len().min(*length - *offset);
        let (Some(to), Some(from)) = (out.get_mut(..count), buffer.get(*offset..*offset + count))
        else {
            return Err(scratch_error());
        };
        to.copy_from_slice(from);
        *offset += count;
        Ok(count)
    }
}

struct Skipped;
impl<'de> serde::Deserialize<'de> for Skipped {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Skipped;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON value")
            }
            fn visit_bool<E>(self, _: bool) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_i64<E>(self, _: i64) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_u64<E>(self, _: u64) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_str<E>(self, _: &str) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_unit<E>(self) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Skipped, A::Error> {
                while seq.next_element::<Skipped>()?.is_some() {}
                Ok(Skipped)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Skipped, A::Error> {
                while map.next_key::<Skipped>()?.is_some() {
                    map.next_value::<Skipped>()?;
                }
                Ok(Skipped)
            }
        }
        de.deserialize_any(Visitor)
    }
}
