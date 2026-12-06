//! Nintendo 3DS GARC (v4 / v6) archive reader and in-place entry mutator.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GarcEntry {
    pub start: usize,
    pub len: usize,
}

pub struct GarcIndex {
    entries: Vec<GarcEntry>,
}

fn read_u16(data: &[u8], off: usize) -> Result<u16, String> {
    let bytes = data
        .get(off..off + 2)
        .ok_or_else(|| format!("GARC truncated reading u16 at 0x{off:X}"))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, String> {
    let bytes = data
        .get(off..off + 4)
        .ok_or_else(|| format!("GARC truncated reading u32 at 0x{off:X}"))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

impl GarcIndex {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        if data.get(0..4) != Some(b"CRAG") {
            return Err("not a GARC archive (missing CRAG magic)".to_owned());
        }
        let header_size = read_u32(data, 0x04)? as usize;
        let version = read_u16(data, 0x0A)?;
        let chunk_count = read_u32(data, 0x0C)?;
        let data_offset = read_u32(data, 0x10)? as usize;
        let file_size = read_u32(data, 0x14)? as usize;

        if version != 0x0400 && version != 0x0600 {
            return Err(format!("unsupported GARC version 0x{version:04X}"));
        }
        if chunk_count != 4 || file_size > data.len() {
            return Err("invalid GARC header chunk count or size".to_owned());
        }

        let otaf = header_size.max(if version == 0x0400 { 0x1C } else { 0x24 });
        if data.get(otaf..otaf + 4) != Some(b"OTAF") {
            return Err("missing OTAF chunk in GARC".to_owned());
        }
        let otaf_size = read_u32(data, otaf + 0x04)? as usize;
        let entry_count = read_u16(data, otaf + 0x08)? as usize;

        let btaf = otaf + otaf_size;
        if data.get(btaf..btaf + 4) != Some(b"BTAF") {
            return Err("missing BTAF chunk in GARC".to_owned());
        }

        let mut cursor = btaf + 0x0C;
        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            let mut vec_bits = read_u32(data, cursor)?;
            cursor += 4;
            let mut first: Option<GarcEntry> = None;
            for _bit in 0..32 {
                let exists = (vec_bits & 1) != 0;
                vec_bits >>= 1;
                if !exists {
                    continue;
                }
                let start_rel = read_u32(data, cursor)? as usize;
                let _end_rel = read_u32(data, cursor + 4)?;
                let length = read_u32(data, cursor + 8)? as usize;
                cursor += 12;

                let abs_start = data_offset
                    .checked_add(start_rel)
                    .ok_or_else(|| "GARC offset overflow".to_owned())?;
                let abs_end = abs_start
                    .checked_add(length)
                    .ok_or_else(|| "GARC end overflow".to_owned())?;
                if abs_end > data.len() {
                    return Err("GARC subentry exceeds buffer length".to_owned());
                }
                if first.is_none() {
                    first = Some(GarcEntry {
                        start: abs_start,
                        len: length,
                    });
                }
            }
            entries.push(first.unwrap_or(GarcEntry { start: 0, len: 0 }));
        }

        let bmif = btaf + read_u32(data, btaf + 0x04)? as usize;
        if data.get(bmif..bmif + 4) != Some(b"BMIF") {
            return Err("missing BMIF chunk in GARC".to_owned());
        }

        Ok(Self { entries })
    }

    pub fn entries(&self) -> &[GarcEntry] {
        &self.entries
    }

    pub fn entry_slice<'a>(&self, data: &'a [u8], idx: usize) -> Option<&'a [u8]> {
        let e = self.entries.get(idx)?;
        (e.len > 0).then(|| &data[e.start..e.start + e.len])
    }

    pub fn entry_slice_mut<'a>(&self, data: &'a mut [u8], idx: usize) -> Option<&'a mut [u8]> {
        let e = self.entries.get(idx)?;
        (e.len > 0).then(|| &mut data[e.start..e.start + e.len])
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn build_test_garc(files: &[&[u8]]) -> Vec<u8> {
        let header_size = 0x1Cu32;
        let otaf_size = 0x0Cu32 + (files.len() as u32) * 4;
        let btaf_size = 0x0Cu32 + (files.len() as u32) * 16;
        let bmif_size = 0x0Cu32;
        let data_offset = header_size + otaf_size + btaf_size + bmif_size;

        let mut payload = Vec::new();
        let mut btaf = Vec::new();
        btaf.extend_from_slice(b"BTAF");
        btaf.extend_from_slice(&btaf_size.to_le_bytes());
        btaf.extend_from_slice(&(files.len() as u32).to_le_bytes());

        let mut otaf = Vec::new();
        otaf.extend_from_slice(b"OTAF");
        otaf.extend_from_slice(&otaf_size.to_le_bytes());
        otaf.extend_from_slice(&(files.len() as u16).to_le_bytes());
        otaf.extend_from_slice(&0xFFFFu16.to_le_bytes());

        let mut largest = 0u32;
        for (i, file) in files.iter().enumerate() {
            let off_rel = payload.len() as u32;
            let len = file.len() as u32;
            largest = largest.max(len);
            payload.extend_from_slice(file);
            while payload.len() % 4 != 0 {
                payload.push(0xFF);
            }
            let end_rel = payload.len() as u32;

            otaf.extend_from_slice(&((i as u32) * 16).to_le_bytes());
            btaf.extend_from_slice(&1u32.to_le_bytes());
            btaf.extend_from_slice(&off_rel.to_le_bytes());
            btaf.extend_from_slice(&end_rel.to_le_bytes());
            btaf.extend_from_slice(&len.to_le_bytes());
        }

        let total_size = data_offset + payload.len() as u32;
        let mut out = Vec::with_capacity(total_size as usize);
        out.extend_from_slice(b"CRAG");
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&0xFEFFu16.to_le_bytes());
        out.extend_from_slice(&0x0400u16.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&data_offset.to_le_bytes());
        out.extend_from_slice(&total_size.to_le_bytes());
        out.extend_from_slice(&largest.to_le_bytes());
        out.extend_from_slice(&otaf);
        out.extend_from_slice(&btaf);
        out.extend_from_slice(b"BMIF");
        out.extend_from_slice(&bmif_size.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn parses_and_mutates_entries_in_place() {
        let mut raw = build_test_garc(&[b"hello", b"world123"]);
        let idx = GarcIndex::parse(&raw).unwrap();
        assert_eq!(idx.entries().len(), 2);
        assert_eq!(idx.entry_slice(&raw, 0), Some(&b"hello"[..]));
        assert_eq!(idx.entry_slice(&raw, 1), Some(&b"world123"[..]));
        idx.entry_slice_mut(&mut raw, 1).unwrap()[0] = b'W';
        assert_eq!(idx.entry_slice(&raw, 1), Some(&b"World123"[..]));
    }
}
