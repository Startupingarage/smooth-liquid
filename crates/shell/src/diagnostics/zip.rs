// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! One small, ASCII-named entry with raw DEFLATE (also used by the installer).
//! Both sizes and the checksum are known up front. No temporary text files.
use smooth_core::date::Date;

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut j = 0;
            while j < 8 {
                c = if c & 1 == 1 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
                j += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    !bytes.iter().fold(u32::MAX, |c, b| TABLE[((c as u8) ^ b) as usize] ^ (c >> 8))
}

pub(super) fn archive(text: &str, now: i64) -> Vec<u8> {
    const FILE: &[u8] = b"diagnostics.txt";
    let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6);
    let date = Date::of(now);
    let time = ((now / 3600 % 24) as u16) << 11 | ((now / 60 % 60) as u16) << 5 | (now % 60 / 2) as u16;
    let day = ((date.y.clamp(1980, 2107) - 1980) as u16) << 9 | (date.m as u16) << 5 | date.d as u16;
    let mut out = Vec::with_capacity(packed.len() + 128);
    let mut header = Vec::with_capacity(26);
    for field in [20u16, 0, 8, time, day] {
        header.extend_from_slice(&field.to_le_bytes());
    }
    for field in [crc32(text.as_bytes()), packed.len() as u32, text.len() as u32] {
        header.extend_from_slice(&field.to_le_bytes());
    }
    header.extend_from_slice(&(FILE.len() as u16).to_le_bytes());
    header.extend_from_slice(&0u16.to_le_bytes());

    out.extend_from_slice(b"PK\x03\x04");
    out.extend_from_slice(&header);
    out.extend_from_slice(FILE);
    out.extend_from_slice(&packed);

    let central = out.len() as u32;
    out.extend_from_slice(b"PK\x01\x02");
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&[0; 14]); // no comment, disk 0, attributes 0, local header at 0
    out.extend_from_slice(FILE);

    let length = out.len() as u32 - central;
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&[1, 0, 1, 0]);
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&central.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
