//! Binary bundle decoder for compressed Win-Lite release payloads (`WLBN` format).

pub const BUNDLE_MAGIC: &[u8; 4] = b"WLBN";
pub const BUNDLE_VERSION: u32 = 1;

pub const SUITE_BINARIES: &[&str] = &[
    "quicksearch.exe",
    "rust-explorer.exe",
    "rust-taskbar.exe",
    "win-lite-settings.exe",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledFile {
    pub name: String,
    pub data: Vec<u8>,
    pub crc32: u32,
}

fn read_u16_le(buf: &[u8], pos: &mut usize) -> Result<u16, String> {
    if *pos + 2 > buf.len() {
        return Err("unexpected end of bundle while reading u16".to_string());
    }
    let val = u16::from_le_bytes([buf[*pos], buf[*pos + 1]]);
    *pos += 2;
    Ok(val)
}

fn read_u32_le(buf: &[u8], pos: &mut usize) -> Result<u32, String> {
    if *pos + 4 > buf.len() {
        return Err("unexpected end of bundle while reading u32".to_string());
    }
    let val = u32::from_le_bytes([buf[*pos], buf[*pos + 1], buf[*pos + 2], buf[*pos + 3]]);
    *pos += 4;
    Ok(val)
}

fn read_slice<'a>(buf: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8], String> {
    let end = pos
        .checked_add(len)
        .ok_or_else(|| "bundle length overflow".to_string())?;
    if end > buf.len() {
        return Err("unexpected end of bundle while reading payload bytes".to_string());
    }
    let slice = &buf[*pos..end];
    *pos = end;
    Ok(slice)
}

/// Validates, decompresses, and CRC32-verifies a `WLBN` payload blob.
pub fn unpack_bundle(blob: &[u8]) -> Result<Vec<BundledFile>, String> {
    if blob.len() < 12 {
        return Err("bundle header truncated".to_string());
    }
    if &blob[0..4] != BUNDLE_MAGIC {
        return Err("invalid bundle magic".to_string());
    }
    let mut pos = 4;
    let version = read_u32_le(blob, &mut pos)?;
    if version != BUNDLE_VERSION {
        return Err(format!("unsupported bundle version: {version}"));
    }
    let count = read_u32_le(blob, &mut pos)? as usize;
    if count > 64 {
        return Err(format!("suspicious bundle entry count: {count}"));
    }

    let mut files = Vec::with_capacity(count);
    for _ in 0..count {
        let name_len = read_u16_le(blob, &mut pos)? as usize;
        let name_bytes = read_slice(blob, &mut pos, name_len)?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| "bundle entry filename is not valid UTF-8".to_string())?
            .to_string();
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
            return Err(format!("invalid bundle entry filename: {name}"));
        }

        let raw_len = read_u32_le(blob, &mut pos)? as usize;
        let expected_crc = read_u32_le(blob, &mut pos)?;
        let comp_len = read_u32_le(blob, &mut pos)? as usize;
        let comp = read_slice(blob, &mut pos, comp_len)?;

        let data = miniz_oxide::inflate::decompress_to_vec(comp)
            .map_err(|e| format!("failed decompressing {name}: {e:?}"))?;
        if data.len() != raw_len {
            return Err(format!(
                "size mismatch for {name}: expected {raw_len}, got {}",
                data.len()
            ));
        }
        let actual_crc = crc32fast::hash(&data);
        if actual_crc != expected_crc {
            return Err(format!(
                "CRC32 mismatch for {name}: expected {expected_crc:#010x}, got {actual_crc:#010x}"
            ));
        }

        files.push(BundledFile {
            name,
            data,
            crc32: actual_crc,
        });
    }

    if pos != blob.len() {
        return Err(format!(
            "bundle contains {} unexpected trailing bytes",
            blob.len() - pos
        ));
    }

    Ok(files)
}

#[cfg(test)]
fn pack_bundle_for_test(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(BUNDLE_MAGIC);
    out.extend_from_slice(&BUNDLE_VERSION.to_le_bytes());
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for &(name, raw) in files {
        let nb = name.as_bytes();
        let crc = crc32fast::hash(raw);
        let comp = miniz_oxide::deflate::compress_to_vec(raw, 6);
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&comp);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_roundtrip_multiple_files() {
        let a = b"MZ-quicksearch-payload-0123456789abcdef".repeat(32);
        let b = b"MZ-rust-explorer-payload-fedcba9876543210".repeat(16);
        let blob = pack_bundle_for_test(&[("quicksearch.exe", &a), ("rust-explorer.exe", &b)]);
        let unpacked = unpack_bundle(&blob).expect("unpack succeeds");
        assert_eq!(unpacked.len(), 2);
        assert_eq!(unpacked[0].name, "quicksearch.exe");
        assert_eq!(unpacked[0].data, a);
        assert_eq!(unpacked[0].crc32, crc32fast::hash(&a));
        assert_eq!(unpacked[1].name, "rust-explorer.exe");
        assert_eq!(unpacked[1].data, b);
    }

    #[test]
    fn bundle_rejects_bad_magic_and_truncated() {
        assert!(unpack_bundle(b"").is_err());
        assert!(unpack_bundle(b"XXXX\x01\x00\x00\x00\x00\x00\x00\x00").is_err());
        let valid = pack_bundle_for_test(&[("a.exe", b"hello")]);
        assert!(unpack_bundle(&valid[..valid.len() - 1]).is_err());
    }

    #[test]
    fn bundle_rejects_corrupted_crc() {
        let mut blob = pack_bundle_for_test(&[("a.exe", b"hello world")]);
        // Flip a bit in the CRC field: header (12) + name_len (2) + "a.exe" (5) + raw_len (4) = 23
        blob[23] ^= 0xFF;
        let err = unpack_bundle(&blob).expect_err("must reject corrupted CRC");
        assert!(err.contains("CRC32 mismatch"), "unexpected error: {err}");
    }
}
