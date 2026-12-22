use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

pub const MARK: u8 = 0;
pub const HEAD: usize = 17;
pub const MAX_BYTES: usize = 16 << 20;

pub fn head(handle: u32, offset: u64, len: usize) -> [u8; HEAD] {
    let mut head = [MARK; HEAD];
    head[1..5].copy_from_slice(&((len + 12) as u32).to_be_bytes());
    head[5..9].copy_from_slice(&handle.to_be_bytes());
    head[9..].copy_from_slice(&offset.to_be_bytes());
    head
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub handle: u32,
    pub offset: u64,
    pub bytes: Vec<u8>,
}

pub(crate) enum Incoming {
    Closed,
    Line,
    Output(Chunk),
}

pub(crate) async fn read<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
) -> std::io::Result<Incoming> {
    match reader.fill_buf().await?.first() {
        None => Ok(Incoming::Closed),
        Some(&MARK) => {
            reader.consume(1);
            let mut head = [0u8; HEAD - 1];
            reader.read_exact(&mut head).await?;
            let [l0, l1, l2, l3, h0, h1, h2, h3, rest @ ..] = head;
            let len = u32::from_be_bytes([l0, l1, l2, l3]) as usize;
            let Some(len) = len.checked_sub(12).filter(|len| *len <= MAX_BYTES) else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "an output frame has a length that is not 12 to 12 + 16 MiB",
                ));
            };
            let mut bytes = Vec::with_capacity(len);
            let mut body = (&mut *reader).take(len as u64);
            while bytes.len() < len {
                if body.read_buf(&mut bytes).await? == 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
            }
            Ok(Incoming::Output(Chunk {
                handle: u32::from_be_bytes([h0, h1, h2, h3]),
                offset: u64::from_be_bytes(rest),
                bytes,
            }))
        }
        Some(_) => {
            line.clear();
            reader.read_until(b'\n', line).await?;
            Ok(Incoming::Line)
        }
    }
}
