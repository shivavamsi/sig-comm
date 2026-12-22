//! Wire format: `DROP` | name_len: u16 | chunks: u32 | chunk_size: u32 | name

use std::io::{self, Read};

/// Parsed upload header.
pub struct Header {
    pub name: String,
    pub total: usize,
}

pub fn parse_header(buf: &[u8]) -> Option<Header> {
    if &buf[0..4] != b"DROP" {
        return None;
    }
    let name_len = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let chunks = read_u32(&buf[6..]);
    let chunk_size = read_u32(&buf[10..]);
    let name = String::from_utf8(buf[14..14 + name_len].to_vec()).ok()?;
    let total = (chunks * chunk_size) as usize;
    Some(Header { name, total })
}

/// Fast big-endian read.
pub fn read_u32(buf: &[u8]) -> u32 {
    // Callers always pass at least four bytes.
    u32::from_be(unsafe { buf.as_ptr().cast::<u32>().read_unaligned() })
}

/// Reads the upload body announced by the header.
pub fn read_body(stream: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
    let mut body = vec![0; len];
    stream.read_exact(&mut body)?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_header() {
        let mut wire = b"DROP".to_vec();
        wire.extend_from_slice(&[0, 1, 0, 0, 0, 2, 0, 0, 0, 3]);
        wire.push(b'a');
        let header = parse_header(&wire).unwrap();
        assert_eq!(header.name, "a");
        assert_eq!(header.total, 6);
    }
}
