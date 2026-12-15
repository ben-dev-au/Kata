// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unpacking an entry, counting bytes as they come: a size a header states
//! is never trusted, so a bomb stops at the cap however it is packed.

use std::io::{self, Read, Write};

use ruzstd::decoding::{FrameDecoder, StreamingDecoder};

use crate::ImportError;

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
/// The largest zstd window accepted. Anki's own are a few MB; a frame
/// that asks for more is refused before anything is allocated for it.
const MAX_WINDOW: u64 = 32 << 20;

/// `reader`, unpacked as zstd when it starts with zstd's magic number.
pub(crate) fn maybe_zstd<'a>(mut reader: impl Read + 'a) -> Result<Box<dyn Read + 'a>, ImportError> {
    let mut head = [0u8; 4];
    let mut got = 0;
    while got < head.len() {
        match reader.read(&mut head[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(ImportError::Damaged(e.to_string())),
        }
    }
    let whole = io::Cursor::new(head[..got].to_vec()).chain(reader);
    if head[..got] != ZSTD_MAGIC {
        return Ok(Box::new(whole));
    }
    let mut frames = FrameDecoder::new();
    frames.set_max_window_size(MAX_WINDOW);
    let decoder =
        StreamingDecoder::new_with_decoder(whole, frames).map_err(|e| ImportError::Damaged(e.to_string()))?;
    Ok(Box::new(decoder))
}

/// Copies `reader` into `out`, refusing at the first byte past `cap`.
/// `unpacked` counts every byte unpacked, those before a failure too.
/// A failure to read is damage; a failure to write is the disk's.
pub(crate) fn capped_copy(
    reader: &mut dyn Read,
    out: &mut dyn Write,
    cap: u64,
    unpacked: &mut u64,
) -> Result<u64, ImportError> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(ImportError::Damaged(e.to_string())),
        };
        total += n as u64;
        *unpacked += n as u64;
        if total > cap {
            return Err(ImportError::TooLarge { what: "too much data once unpacked" });
        }
        out.write_all(&buf[..n])?;
    }
    Ok(total)
}
