use crate::{CoreError, Result};
use std::{fs, io::Read, path::Path};

const MAX_WAV_BYTES: u64 = 10 * 1024 * 1024;

/// Reads a 16 kHz mono 16-bit PCM WAV file; anything else is `InvalidAudio`.
pub fn read_wav(path: impl AsRef<Path>) -> Result<Vec<i16>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_WAV_BYTES + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_err(|_| CoreError::InvalidAudio)? > MAX_WAV_BYTES {
        return Err(CoreError::InvalidAudio);
    }
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(CoreError::InvalidAudio);
    }
    let riff_len = u64::from(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]])) + 8;
    if riff_len > u64::try_from(bytes.len()).map_err(|_| CoreError::InvalidAudio)? || riff_len < 12
    {
        return Err(CoreError::InvalidAudio);
    }
    let limit = usize::try_from(riff_len).map_err(|_| CoreError::InvalidAudio)?;
    let mut offset = 12usize;
    let mut format_ok = false;
    let mut samples = None;
    while offset < limit {
        let header_end = offset.checked_add(8).ok_or(CoreError::InvalidAudio)?;
        if header_end > limit {
            return Err(CoreError::InvalidAudio);
        }
        let size = u64::from(u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]));
        let data_start = header_end;
        let data_end = u64::try_from(data_start)
            .map_err(|_| CoreError::InvalidAudio)?
            .checked_add(size)
            .ok_or(CoreError::InvalidAudio)?;
        if data_end > riff_len {
            return Err(CoreError::InvalidAudio);
        }
        let end = usize::try_from(data_end).map_err(|_| CoreError::InvalidAudio)?;
        let chunk = &bytes[data_start..end];
        match &bytes[offset..offset + 4] {
            b"fmt " => {
                if chunk.len() < 16 {
                    return Err(CoreError::InvalidAudio);
                }
                let read_u16 = |at: usize| u16::from_le_bytes([chunk[at], chunk[at + 1]]);
                let read_u32 = |at: usize| {
                    u32::from_le_bytes([chunk[at], chunk[at + 1], chunk[at + 2], chunk[at + 3]])
                };
                format_ok = read_u16(0) == 1
                    && read_u16(2) == 1
                    && read_u32(4) == 16_000
                    && read_u32(8) == 32_000
                    && read_u16(12) == 2
                    && read_u16(14) == 16;
            }
            b"data" => {
                if chunk.len() % 2 != 0 {
                    return Err(CoreError::InvalidAudio);
                }
                let values = chunk
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| i16::from_le_bytes(*pair))
                    .collect();
                samples = Some(values);
            }
            _ => {}
        }
        let padded_end = end
            .checked_add(chunk.len() % 2)
            .ok_or(CoreError::InvalidAudio)?;
        if padded_end > limit {
            return Err(CoreError::InvalidAudio);
        }
        offset = padded_end;
    }
    if !format_ok {
        return Err(CoreError::InvalidAudio);
    }
    samples.ok_or(CoreError::InvalidAudio)
}
