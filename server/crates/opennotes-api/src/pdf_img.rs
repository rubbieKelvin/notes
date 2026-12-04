//! Minimal JPEG and PNG decoders for embedding images as PDF XObjects without external crates.

#[derive(Clone)]
pub struct PdfImage {
    pub width: u32,
    pub height: u32,
    pub color_space: &'static str,
    pub bits: u8,
    pub filter: Option<&'static str>,
    pub decode_parms: Option<String>,
    pub data: Vec<u8>,
}

/// Parses raw JPEG or PNG bytes into a PDF-ready image XObject.
pub fn decode_image(bytes: &[u8]) -> Option<PdfImage> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        decode_jpeg(bytes)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        decode_png(bytes)
    } else {
        None
    }
}

fn decode_jpeg(bytes: &[u8]) -> Option<PdfImage> {
    let mut i = 2;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if (0xD0..=0xD8).contains(&marker) || marker == 0x01 {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if len < 2 || i + len > bytes.len() {
            break;
        }
        // SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) && len >= 8 {
            let bits = bytes[i + 2];
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let comps = bytes[i + 7];
            let color_space = match comps {
                1 => "/DeviceGray",
                3 => "/DeviceRGB",
                4 => "/DeviceCMYK",
                _ => return None,
            };
            if width == 0 || height == 0 {
                return None;
            }
            return Some(PdfImage {
                width,
                height,
                color_space,
                bits,
                filter: Some("/DCTDecode"),
                decode_parms: None,
                data: bytes.to_vec(),
            });
        }
        i += len;
    }
    None
}

fn decode_png(bytes: &[u8]) -> Option<PdfImage> {
    let mut pos = 8;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut idat = Vec::new();
    let mut palette: Option<Vec<u8>> = None;

    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end + 4 > bytes.len() {
            break;
        }
        let chunk = &bytes[data_start..data_end];
        match kind {
            b"IHDR" if chunk.len() >= 13 => {
                width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                bit_depth = chunk[8];
                color_type = chunk[9];
                interlace = chunk[12];
            }
            b"PLTE" => palette = Some(chunk.to_vec()),
            b"IDAT" => idat.extend_from_slice(chunk),
            b"IEND" => break,
            _ => {}
        }
        pos = data_end + 4;
    }

    if width == 0 || height == 0 || idat.is_empty() || interlace != 0 || bit_depth != 8 {
        return None;
    }

    // Non-alpha RGB (2) and Grayscale (0) can pass their zlib IDAT stream directly to PDF with Predictor 15.
    if color_type == 0 || color_type == 2 {
        let colors = if color_type == 2 { 3 } else { 1 };
        let color_space = if color_type == 2 { "/DeviceRGB" } else { "/DeviceGray" };
        return Some(PdfImage {
            width,
            height,
            color_space,
            bits: 8,
            filter: Some("/FlateDecode"),
            decode_parms: Some(format!(
                "<< /Predictor 15 /Colors {colors} /BitsPerComponent 8 /Columns {width} >>"
            )),
            data: idat,
        });
    }

    // RGBA (6), Gray+Alpha (4), or Indexed (3): inflate zlib and composite onto white RGB.
    let raw = inflate_zlib(&idat)?;
    let bpp: usize = match color_type {
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let stride = (width as usize) * bpp;
    if raw.len() < (height as usize) * (stride + 1) {
        return None;
    }
    let unfiltered = unfilter_png(&raw, width as usize, height as usize, bpp)?;
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    match color_type {
        6 => {
            for px in unfiltered.chunks_exact(4) {
                let a = px[3] as u16;
                let inv = 255 - a;
                rgb.push(((px[0] as u16 * a + 255 * inv) / 255) as u8);
                rgb.push(((px[1] as u16 * a + 255 * inv) / 255) as u8);
                rgb.push(((px[2] as u16 * a + 255 * inv) / 255) as u8);
            }
        }
        4 => {
            for px in unfiltered.chunks_exact(2) {
                let a = px[1] as u16;
                let inv = 255 - a;
                let v = ((px[0] as u16 * a + 255 * inv) / 255) as u8;
                rgb.extend_from_slice(&[v, v, v]);
            }
        }
        3 => {
            let pal = palette?;
            for &idx in &unfiltered {
                let off = (idx as usize) * 3;
                if off + 2 < pal.len() {
                    rgb.extend_from_slice(&pal[off..off + 3]);
                } else {
                    rgb.extend_from_slice(&[255, 255, 255]);
                }
            }
        }
        _ => return None,
    }

    Some(PdfImage {
        width,
        height,
        color_space: "/DeviceRGB",
        bits: 8,
        filter: None,
        decode_parms: None,
        data: rgb,
    })
}

fn unfilter_png(raw: &[u8], width: usize, height: usize, bpp: usize) -> Option<Vec<u8>> {
    let stride = width * bpp;
    let mut out = vec![0u8; height * stride];
    for row in 0..height {
        let src_row = &raw[row * (stride + 1)..(row + 1) * (stride + 1)];
        let filter = src_row[0];
        let src = &src_row[1..];
        let dst_start = row * stride;
        for col in 0..stride {
            let x = src[col];
            let a = if col >= bpp { out[dst_start + col - bpp] } else { 0 };
            let b = if row > 0 { out[(row - 1) * stride + col] } else { 0 };
            let c = if row > 0 && col >= bpp { out[(row - 1) * stride + col - bpp] } else { 0 };
            let val = match filter {
                0 => x,
                1 => x.wrapping_add(a),
                2 => x.wrapping_add(b),
                3 => x.wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => x.wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
            out[dst_start + col] = val;
        }
    }
    Some(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (a as i32, b as i32, c as i32);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

/// Minimal RFC 1950 + RFC 1951 (zlib / deflate) decompressor for PNG IDAT streams.
fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 6 {
        return None;
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || (((cmf as u16) << 8 | flg as u16) % 31) != 0 {
        return None;
    }
    let mut start = 2;
    if (flg & 0x20) != 0 {
        start += 4;
    }
    let mut r = BitReader::new(data.get(start..)?);
    let mut out = Vec::new();
    loop {
        let bfinal = r.read_bits(1)?;
        let btype = r.read_bits(2)?;
        match btype {
            0 => {
                r.align_byte();
                let len = r.read_u16_le()? as usize;
                let nlen = r.read_u16_le()? as usize;
                if len ^ 0xFFFF != nlen {
                    return None;
                }
                out.extend_from_slice(r.read_bytes(len)?);
            }
            1 => {
                let (lit_tree, dist_tree) = fixed_trees();
                decode_block(&mut r, &lit_tree, &dist_tree, &mut out)?;
            }
            2 => {
                let (lit_tree, dist_tree) = dynamic_trees(&mut r)?;
                decode_block(&mut r, &lit_tree, &dist_tree, &mut out)?;
            }
            _ => return None,
        }
        if bfinal == 1 {
            break;
        }
    }
    Some(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_count: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, byte_pos: 0, bit_buf: 0, bit_count: 0 }
    }

    fn ensure(&mut self, n: u8) -> Option<()> {
        while self.bit_count < n {
            let b = *self.data.get(self.byte_pos)?;
            self.byte_pos += 1;
            self.bit_buf |= (b as u32) << self.bit_count;
            self.bit_count += 8;
        }
        Some(())
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        self.ensure(n)?;
        let val = self.bit_buf & ((1u32 << n) - 1);
        self.bit_buf >>= n;
        self.bit_count -= n;
        Some(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_count % 8;
        self.bit_buf >>= drop;
        self.bit_count -= drop;
    }

    fn read_u16_le(&mut self) -> Option<u16> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Some(lo | (hi << 8))
    }

    fn read_bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        while self.bit_count >= 8 {
            self.bit_count -= 8;
            self.byte_pos -= 1;
        }
        self.bit_buf = 0;
        self.bit_count = 0;
        let slice = self.data.get(self.byte_pos..self.byte_pos + n)?;
        self.byte_pos += n;
        Some(slice)
    }
}

struct HuffTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTree {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 0 {
                *counts.get_mut(l as usize)? += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            offsets[bits] = total;
            total += counts[bits];
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize] as usize;
                offsets[len as usize] += 1;
                symbols[idx] = sym as u16;
            }
        }
        Some(Self { counts, symbols })
    }

    fn decode(&self, r: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=15 {
            code |= r.read_bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

fn fixed_trees() -> (HuffTree, HuffTree) {
    let mut lit = [0u8; 288];
    lit[0..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    (HuffTree::from_lengths(&lit).unwrap(), HuffTree::from_lengths(&dist).unwrap())
}

fn dynamic_trees(r: &mut BitReader<'_>) -> Option<(HuffTree, HuffTree)> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let hlit = r.read_bits(5)? as usize + 257;
    let hdist = r.read_bits(5)? as usize + 1;
    let hclen = r.read_bits(4)? as usize + 4;
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[ORDER[i]] = r.read_bits(3)? as u8;
    }
    let cl_tree = HuffTree::from_lengths(&cl_lens)?;
    let mut lengths = Vec::with_capacity(hlit + hdist);
    while lengths.len() < hlit + hdist {
        let sym = cl_tree.decode(r)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths.last()?;
                let rep = r.read_bits(2)? as usize + 3;
                lengths.resize(lengths.len() + rep, prev);
            }
            17 => {
                let rep = r.read_bits(3)? as usize + 3;
                lengths.resize(lengths.len() + rep, 0);
            }
            18 => {
                let rep = r.read_bits(7)? as usize + 11;
                lengths.resize(lengths.len() + rep, 0);
            }
            _ => return None,
        }
    }
    Some((
        HuffTree::from_lengths(&lengths[..hlit])?,
        HuffTree::from_lengths(&lengths[hlit..hlit + hdist])?,
    ))
}

fn decode_block(r: &mut BitReader<'_>, lit: &HuffTree, dist: &HuffTree, out: &mut Vec<u8>) -> Option<()> {
    const LEN_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
    const DIST_BASE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

    loop {
        let sym = lit.decode(r)?;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Some(());
        } else {
            let lidx = (sym - 257) as usize;
            let length = *LEN_BASE.get(lidx)? + r.read_bits(*LEN_EXTRA.get(lidx)?)? as usize;
            let dsym = dist.decode(r)? as usize;
            let distance = *DIST_BASE.get(dsym)? + r.read_bits(*DIST_EXTRA.get(dsym)?)? as usize;
            if distance == 0 || distance > out.len() {
                return None;
            }
            for _ in 0..length {
                let b = out[out.len() - distance];
                out.push(b);
            }
        }
    }
}
