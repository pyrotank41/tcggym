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

const HISTORY: usize = 16 * 1024;

thread_local! {
    // The referee runs on one thread. Reset the whole stream (including
    // the hash table) before borrowing this workspace for another seat.
    static ENCODER: std::cell::RefCell<Compress> =
        std::cell::RefCell::new(Compress::new(Compression::fast(), true));
}

// Keep only the tail of this socket's previous change. A new
// connection starts empty, even if the same player just disconnected.
#[derive(Default)]
pub(crate) struct Codec(Box<[u8]>);

impl Codec {
    fn remember(&mut self, bytes: &[u8]) {
        self.0 = bytes[bytes.len().saturating_sub(HISTORY)..].into();
    }

    pub(crate) fn encode(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        if bytes.len() > RESPONSE_LIMIT {
            return None;
        }
        let mut output = Vec::with_capacity((bytes.len() + 128).min(RESPONSE_LIMIT));
        output.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        let end = ENCODER.with_borrow_mut(|z| {
            z.reset();
            if !self.0.is_empty() {
                // Reset keeps the last seat's plaintext, and hashing the end
                // of a dictionary reads past it. Zero those bytes first, or
                // message sizes would hint at another seat's secrets.
                let mut scrub = self.0.to_vec();
                scrub.extend([0; 8]);
                z.set_dictionary(&scrub).ok()?;
                z.reset();
                z.set_dictionary(&self.0).ok()?;
            }
            z.compress_vec(bytes, &mut output, FlushCompress::Finish)
                .ok()
        })?;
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
        assert_eq!(sender.0.len(), HISTORY);
        let change = sender.encode(b"the next change").unwrap();
        assert!(Codec::default().decode(&change).is_none());
        assert_eq!(reader.decode(&change).unwrap(), b"the next change");
    }

    #[test]
    fn a_socket_owns_only_a_bounded_plaintext_tail() {
        let mut a = Codec::default();
        let mut b = Codec::default();
        let large = vec![42; RESPONSE_LIMIT];
        let first = a.encode(&large).unwrap();
        assert_eq!(b.encode(&large).unwrap(), first);
        assert_eq!(size_of::<Codec>(), size_of::<Box<[u8]>>());
        assert!(a.0.len() <= 16 * 1024);
        let next = a.encode(b"small").unwrap();
        assert_eq!(b.encode(b"small").unwrap(), next);
        assert_eq!(&*a.0, b"small");
    }

    #[test]
    fn another_seat_never_changes_a_message() {
        // An old message ends where the other seat's hidden digit follows.
        let next = |guess: u8, hidden: u8| {
            let (mut mine, mut theirs) = (Codec::default(), Codec::default());
            let old =
                format!("{{\"messages\":[\"~l}}}}{guess}\"],\"pad\":\"kwzqv\",\"budget\":null}}}}");
            mine.encode(old.as_bytes()).unwrap();
            let other = format!("{}{hidden}25\"}}", "H".repeat(old.len()));
            theirs.encode(other.as_bytes()).unwrap();
            let new =
                format!("{{\"messages\":[\"~l}}}}{guess}\",\"#l}}}}{guess}\"],\"budget\":null}}}}");
            mine.encode(new.as_bytes()).unwrap()
        };
        for guess in 0..10 {
            let first = next(guess, 0);
            assert!((1..10).all(|hidden| next(guess, hidden) == first));
        }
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
