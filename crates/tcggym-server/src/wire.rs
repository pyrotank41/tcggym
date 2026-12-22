//! Only the live seat stream and its move acknowledgements opt in.
use super::{ClockBeat, RESPONSE_LIMIT};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use serde::{Deserialize, Serialize};

pub(crate) const HEADER: &str = "x-tcggym-wire";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change<P> {
    pub seq: u64,
    pub from: usize,
    pub position: Option<P>,
    pub status: super::RoomStatus,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Beat {
    pub seq: u64,
    pub beat: ClockBeat,
}

// Keep only the last zlib window of this socket's previous change. A new
// connection starts empty, even if the same player just disconnected.
#[derive(Default)]
pub(crate) struct Codec(Box<[u8]>);

impl Codec {
    fn remember(&mut self, bytes: &[u8]) {
        self.0 = bytes[bytes.len().saturating_sub(32 * 1024)..].into();
    }

    pub(crate) fn encode(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        if bytes.len() > RESPONSE_LIMIT {
            return None;
        }
        let mut output = Vec::with_capacity((bytes.len() + 128).min(RESPONSE_LIMIT));
        output.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        let mut z = Compress::new(Compression::fast(), true);
        if !self.0.is_empty() {
            z.set_dictionary(&self.0).ok()?;
        }
        let end = z
            .compress_vec(bytes, &mut output, FlushCompress::Finish)
            .ok()?;
        if end != Status::StreamEnd {
            return None;
        }
        self.remember(bytes);
        Some(output)
    }

    // Bound allocation before inflating. Require the checksum, end marker
    // and exact end of the message before accepting another dictionary.
    pub(crate) fn decode(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        let (size, data) = bytes.split_first_chunk::<4>()?;
        let size = u32::from_be_bytes(*size) as usize;
        if size > RESPONSE_LIMIT || bytes.len() > RESPONSE_LIMIT {
            return None;
        }
        let mut output = Vec::with_capacity(size);
        let mut z = Decompress::new(true);
        let end = match z.decompress_vec(data, &mut output, FlushDecompress::Finish) {
            Ok(end) => end,
            Err(e) => {
                e.needs_dictionary()?;
                z.set_dictionary(&self.0).ok()?;
                z.decompress_vec(
                    data.get(z.total_in() as usize..)?,
                    &mut output,
                    FlushDecompress::Finish,
                )
                .ok()?
            }
        };
        if end != Status::StreamEnd || output.len() != size || z.total_in() != data.len() as u64 {
            return None;
        }
        self.remember(&output);
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_stream_has_the_dictionary() {
        let mut sender = Codec::default();
        let mut reader = Codec::default();
        let full = vec![7; 64 * 1024];
        let first = sender.encode(&full).unwrap();
        assert_eq!(reader.decode(&first).unwrap(), full);
        assert_eq!(sender.0.len(), 32 * 1024);
        let change = sender.encode(b"the next change").unwrap();
        assert!(Codec::default().decode(&change).is_none());
        assert_eq!(reader.decode(&change).unwrap(), b"the next change");
    }

    #[test]
    fn require_a_single_complete_bounded_message() {
        let encode = |bytes: &[u8]| Codec::default().encode(bytes);
        let decode = |bytes: &[u8]| Codec::default().decode(bytes);
        let plain = vec![42; RESPONSE_LIMIT];
        let good = encode(&plain).unwrap();
        assert_eq!(decode(&good).unwrap(), plain);
        for len in [0, 3, 4, good.len() - 1] {
            assert!(decode(&good[..len]).is_none());
        }
        let mut bad = good.clone();
        bad.push(0);
        assert!(decode(&bad).is_none());
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decode(&bad).is_none());
        for size in [0, 8, RESPONSE_LIMIT - 1, RESPONSE_LIMIT + 1] {
            let mut bad = good.clone();
            bad[..4].copy_from_slice(&(size as u32).to_be_bytes());
            assert!(decode(&bad).is_none());
        }
        assert!(encode(&vec![0; RESPONSE_LIMIT + 1]).is_none());
    }
}
