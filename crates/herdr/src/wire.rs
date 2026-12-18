use bytes::BytesMut;
use smallvec::SmallVec;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::error::{Error, Result};

pub(crate) const DATA: u8 = 0;
pub(crate) const CREDIT: u8 = 1;
pub(crate) const CLOSE: u8 = 2;
pub(crate) const RESIZE: u8 = 3;
pub(crate) const FACTS: u8 = 5;

/// The longest frame payload read; a longer header is a corrupt or hostile stream.
pub(crate) const MAX_FRAME: usize = 16 << 20;

pub(crate) type Frame = SmallVec<[u8; 64]>;

pub(crate) fn frame(channel: u32, kind: u8, payload: &[u8]) -> Frame {
    let mut v = Frame::with_capacity(9 + payload.len());
    v.extend_from_slice(&channel.to_le_bytes());
    v.push(kind);
    v.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    v.extend_from_slice(payload);
    v
}

pub(crate) const CREDIT_FRAME: usize = 13;

pub(crate) fn credit_frame(channel: u32, len: u32) -> [u8; CREDIT_FRAME] {
    let mut f = [0u8; CREDIT_FRAME];
    f[..4].copy_from_slice(&channel.to_le_bytes());
    f[4] = CREDIT;
    f[5..9].copy_from_slice(&4u32.to_le_bytes());
    f[9..].copy_from_slice(&len.to_le_bytes());
    f
}

/// Reads one frame's header and fills `payload` with its bytes. `payload` keeps its capacity from
/// frame to frame and is never zeroed: the bytes are read straight into its spare capacity.
pub(crate) async fn read_frame<R: AsyncRead + Unpin>(
    r: &mut R,
    payload: &mut BytesMut,
) -> Result<(u32, u8)> {
    let mut h = [0u8; 9];
    r.read_exact(&mut h).await?;
    let channel = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    let len = u32::from_le_bytes([h[5], h[6], h[7], h[8]]) as usize;
    if len > MAX_FRAME {
        return Err(Error::Protocol(format!(
            "frame of {len} bytes exceeds the {MAX_FRAME} byte cap"
        )));
    }
    payload.clear();
    payload.reserve(len);
    let mut body = r.take(len as u64);
    while payload.len() < len {
        if body.read_buf(payload).await? == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
    }
    Ok((channel, h[4]))
}
