//! The smallest PNG writer that will do: 32-bit pixels in stored (uncompressed) deflate blocks.
//!
//! App icons reach the UI as encoded images, and the shell hands them over as raw pixels. They
//! are small and live only in memory, so there is nothing to gain from compressing them.

fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for byte in chunks.iter().flat_map(|chunk| chunk.iter()) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }

    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for byte in chunk {
            a += u32::from(*byte);
            b += a;
        }

        a %= 65521;
        b %= 65521;
    }

    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
}

/// Encodes top-down, premultiplied BGRA pixels as a straight-alpha RGBA PNG.
pub fn encode_bgra_premultiplied(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let stride = width as usize * 4;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in pixels.chunks_exact(stride).take(height as usize) {
        raw.push(0); // filter: none
        for pixel in row.chunks_exact(4) {
            let alpha = u32::from(pixel[3]);
            let straight = |channel: u8| if alpha == 0 { 0 } else { (u32::from(channel) * 255 / alpha).min(255) as u8 };
            raw.extend_from_slice(&[straight(pixel[2]), straight(pixel[1]), straight(pixel[0]), pixel[3]]);
        }
    }

    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        let length = block.len() as u16;
        zlib.push(u8::from(blocks.peek().is_none()));
        zlib.extend_from_slice(&length.to_le_bytes());
        zlib.extend_from_slice(&(!length).to_le_bytes());
        zlib.extend_from_slice(block);
    }

    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bits per channel, RGBA

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_their_published_test_vectors() {
        assert_eq!(0xCBF4_3926, crc32(&[b"1234", b"56789"]));
        assert_eq!(0x11E6_0398, adler32(b"Wikipedia"));
    }

    #[test]
    fn writes_a_well_formed_file_with_straight_alpha() {
        // One half-transparent premultiplied red pixel, one opaque blue.
        let png = encode_bgra_premultiplied(2, 1, &[0, 0, 128, 128, 255, 0, 0, 255]);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");

        // zlib header (2) + block header (5) + filter byte (1), then the pixels.
        let data = png.windows(4).position(|window| window == b"IDAT").unwrap() + 4 + 8;
        assert_eq!(&png[data..data + 8], &[255, 0, 0, 128, 0, 0, 255, 255]);
    }
}
