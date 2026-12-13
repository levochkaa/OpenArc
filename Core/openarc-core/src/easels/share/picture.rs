//! Rebuild public picture containers from rendering data. Never fall back to the input on a parse error.
//! Leave the compressed pixels alone, including every frame and progressive scan.

use flate2::Crc;

mod profile;

#[derive(Clone, Copy)]
pub(super) enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Format {
    pub(super) fn read(data: &[u8]) -> Option<Self> {
        match data {
            _ if data.starts_with(b"\x89PNG\r\n\x1a\n") => Some(Self::Png),
            [0xff, 0xd8, 0xff, ..] => Some(Self::Jpeg),
            _ if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") => Some(Self::Gif),
            _ if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") => Some(Self::Webp),
            _ => None,
        }
    }

    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }

    pub(super) fn clean(self, data: &[u8]) -> Option<Vec<u8>> {
        match self {
            Self::Png => png(data),
            Self::Jpeg => jpeg(data),
            Self::Gif => gif(data),
            Self::Webp => webp(data),
        }
    }
}

fn take<'a>(data: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    data.split_off(..length)
}

fn array<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
    take(data, N)?.try_into().ok()
}

// Only orientation affects presentation. Rebuild one TIFF IFD, without copying even the entry's padding.
fn orientation(data: &[u8]) -> Option<[u8; 26]> {
    let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    let (short, long) = match tiff.get(..4)? {
        b"II*\0" => (u16::from_le_bytes as fn(_) -> u16, u32::from_le_bytes as fn(_) -> u32),
        b"MM\0*" => (u16::from_be_bytes as fn(_) -> u16, u32::from_be_bytes as fn(_) -> u32),
        _ => return None,
    };
    let mut entries = tiff.get(long(tiff.get(4..8)?.try_into().ok()?) as usize..)?;
    for _ in 0..short(array(&mut entries)?) {
        let mut entry = take(&mut entries, 12)?;
        if short(array(&mut entry)?) == 0x112 && short(array(&mut entry)?) == 3 && long(array(&mut entry)?) == 1 {
            let value = short(array(&mut entry)?);
            if (2..=8).contains(&value) {
                let mut clean = *b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\0\0\0\0\0\0\0\0";
                clean[18] = value as u8;
                return Some(clean);
            }
        }
    }
    None
}

fn png_crc(tag: &[u8; 4], body: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(tag);
    crc.update(body);
    crc.sum()
}

fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(tag);
    out.extend(body);
    out.extend(png_crc(tag, body).to_be_bytes());
}

fn png(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = take(&mut data, 8)?.to_vec();
    let mut pixels = false;
    let mut has_profile = false;
    let mut animated = false;
    let mut transparency_limit = 0;
    loop {
        let start = data;
        let length = u32::from_be_bytes(array(&mut data)?) as usize;
        let tag = array(&mut data)?;
        let body = take(&mut data, length)?;
        if png_crc(&tag, body) != u32::from_be_bytes(array(&mut data)?) || (out.len() == 8 && &tag != b"IHDR") {
            return None;
        }
        match &tag {
            b"IHDR" if out.len() == 8 && length == 13 && body[..4] != [0; 4] && body[4..8] != [0; 4] => {
                transparency_limit = match body[9] {
                    0 => 2,
                    2 => 6,
                    3 => 256,
                    4 | 6 => 0,
                    _ => return None,
                };
            }
            b"PLTE" if !pixels && (3..=768).contains(&length) && length.is_multiple_of(3) => (),
            b"IDAT" => pixels |= length > 0,
            b"IEND" if pixels && length == 0 => {
                out.extend_from_slice(&start[..start.len() - data.len()]);
                return Some(out);
            }
            b"tRNS" if !pixels && length <= transparency_limit => (),
            b"gAMA" | b"cICP" if length == 4 => (),
            b"cLLI" if length == 8 => (),
            b"cHRM" if length == 32 => (),
            b"sRGB" if length == 1 => (),
            b"mDCV" if length == 24 => (),
            b"acTL" if !pixels && length == 8 => animated = true,
            b"fcTL" if animated && length == 26 => (),
            b"fdAT" if animated && pixels && length >= 4 => (),
            b"eXIf" => {
                if let Some(clean) = orientation(body) {
                    png_chunk(&mut out, &tag, &clean);
                }
                continue;
            }
            b"iCCP" if !has_profile => {
                has_profile = true;
                if let Some(clean) = profile::png(body) {
                    png_chunk(&mut out, &tag, &clean);
                }
                continue;
            }
            _ if tag[0].is_ascii_lowercase() => continue,
            _ => return None,
        }
        out.extend_from_slice(&start[..start.len() - data.len()]);
    }
}

fn jpeg_segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend([0xff, marker]);
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
}

// A progressive JPEG can have metadata between scans. Stuffed bytes and restart markers stay in the scan.
fn scan<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let mut end = 0;
    loop {
        end += data[end..].iter().position(|byte| *byte == 0xff)?;
        match data.get(end + 1)? {
            0x00 | 0xd0..=0xd7 => end += 2,
            0xff => end += 1,
            _ => return take(data, end),
        }
    }
}

fn jpeg(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = take(&mut data, 2)?.to_vec();
    let mut frame = false;
    let mut pixels = false;
    let mut icc = Vec::new();
    loop {
        data = data.strip_prefix(&[0xff])?;
        while let Some(rest) = data.strip_prefix(&[0xff]) {
            data = rest;
        }
        let [marker] = array(&mut data)?;
        if marker == 0xd9 {
            out.extend([0xff, marker]);
            return pixels.then_some(out);
        }
        let length = u16::from_be_bytes(array(&mut data)?).checked_sub(2)?;
        let body = take(&mut data, length.into())?;
        match marker {
            // JFIF/Adobe distinguish color transforms. Drop densities, thumbnails and other APP data.
            0xe0 if body.starts_with(b"JFIF\0") => jpeg_segment(&mut out, marker, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"),
            0xee if body.starts_with(b"Adobe") && body.len() == 12 && body[11] <= 2 => {
                let mut adobe = *b"Adobe\0d\0\0\0\0\0";
                adobe[11] = body[11];
                jpeg_segment(&mut out, marker, &adobe);
            }
            0xe1 if body.starts_with(b"Exif\0\0") => {
                if let Some(clean) = orientation(body) {
                    jpeg_segment(&mut out, marker, &[b"Exif\0\0".as_slice(), &clean].concat());
                }
            }
            0xe2 if body.starts_with(b"ICC_PROFILE\0") && body.len() >= 14 && !frame => {
                icc.extend_from_slice(&body[14..]);
                if body[12] == body[13] {
                    if let Some(clean) = profile::matrix(&icc) {
                        for (i, chunk) in clean.chunks(65519).enumerate() {
                            let index = [i as u8 + 1, clean.len().div_ceil(65519) as u8];
                            jpeg_segment(&mut out, marker, &[b"ICC_PROFILE\0".as_slice(), &index, chunk].concat());
                        }
                    }
                    icc.clear();
                }
            }
            0xe0..=0xef | 0xfe => (),
            0xc0..=0xc2 if !frame && body.len() >= 9 && body.len() == 6 + 3 * usize::from(body[5]) => {
                frame = true;
                jpeg_segment(&mut out, marker, body);
            }
            0xc4 | 0xdb | 0xdd => jpeg_segment(&mut out, marker, body),
            0xda if frame && body.len() >= 6 && body.len() == 4 + 2 * usize::from(body[0]) => {
                jpeg_segment(&mut out, marker, body);
                let bytes = scan(&mut data)?;
                pixels |= !bytes.is_empty();
                out.extend(bytes);
            }
            _ => return None,
        }
    }
}

fn gif_table(data: &mut &[u8], out: &mut Vec<u8>, flags: u8) -> Option<()> {
    if flags & 0x80 != 0 {
        out.extend(take(data, 6 << (flags & 7))?);
    }
    Some(())
}

fn gif_blocks<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let start = *data;
    loop {
        let [length] = array(data)?;
        if length == 0 {
            return Some(&start[..start.len() - data.len()]);
        }
        take(data, length.into())?;
    }
}

fn gif(mut data: &[u8]) -> Option<Vec<u8>> {
    let header = take(&mut data, 13)?;
    let mut out = header.to_vec();
    gif_table(&mut data, &mut out, header[10])?;
    let mut pixels = false;
    loop {
        match array(&mut data)? {
            [0x2c] => {
                let descriptor = take(&mut data, 9)?;
                out.push(0x2c);
                out.extend(descriptor);
                gif_table(&mut data, &mut out, descriptor[8])?;
                let [size @ 2..=8] = array(&mut data)? else { return None };
                out.push(size);
                let blocks = gif_blocks(&mut data)?;
                if blocks.len() <= 1 {
                    return None;
                }
                out.extend(blocks);
                pixels = true;
            }
            [0x21] => {
                let [label] = array(&mut data)?;
                let blocks = gif_blocks(&mut data)?;
                // Retain only frame control and the exact animation loop block.
                let control = label == 0xf9 && matches!(blocks, [4, _, _, _, _, 0]);
                let looping = label == 0xff
                    && blocks.len() == 17
                    && matches!(&blocks[..12], b"\x0bNETSCAPE2.0" | b"\x0bANIMEXTS1.0")
                    && blocks[12..14] == [3, 1];
                if control || looping {
                    out.extend([0x21, label]);
                    out.extend(blocks);
                }
            }
            [0x3b] if pixels => {
                out.push(0x3b);
                return Some(out);
            }
            _ => return None,
        }
    }
}

fn webp_chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend(tag);
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
}

// ANMF has a frame header followed by its own RIFF chunks. Never copy an entire frame verbatim.
fn webp_chunks(mut data: &[u8], frame: bool) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut pixels = false;
    let mut animated = false;
    let mut extended = false;
    let mut flags = 0;
    while !data.is_empty() {
        let tag = array(&mut data)?;
        let length = u32::from_le_bytes(array(&mut data)?) as usize;
        let body = take(&mut data, length)?;
        take(&mut data, length % 2)?;
        match &tag {
            b"VP8X" if !frame && out.is_empty() && length == 10 => {
                extended = true;
                flags = body[0] & 0x10; // Alpha. Recompute animation, profile and EXIF flags below.
                webp_chunk(&mut out, &tag, body);
                out[9..12].fill(0);
            }
            b"ICCP" if extended && flags & 0x20 == 0 => {
                if let Some(clean) = profile::matrix(body) {
                    webp_chunk(&mut out, &tag, &clean);
                    flags |= 0x20;
                }
            }
            b"EXIF" if extended && flags & 8 == 0 => {
                if let Some(clean) = orientation(body) {
                    webp_chunk(&mut out, &tag, &clean);
                    flags |= 8;
                }
            }
            b"ANIM" if extended && !animated && !pixels && length == 6 => {
                webp_chunk(&mut out, &tag, body);
                animated = true;
                flags |= 2;
            }
            b"ANMF" if animated => {
                let mut clean = body.get(..16)?.to_vec();
                clean.extend(webp_chunks(&body[16..], true)?);
                webp_chunk(&mut out, &tag, &clean);
                pixels = true;
            }
            b"ALPH" if !animated && !pixels && length > 0 => webp_chunk(&mut out, &tag, body),
            b"VP8 " | b"VP8L" if !animated && !pixels => {
                let valid = match &tag {
                    b"VP8 " => length >= 10 && body[3..6] == [0x9d, 1, 0x2a],
                    _ => length >= 5 && body[0] == 0x2f,
                };
                if !valid {
                    return None;
                }
                webp_chunk(&mut out, &tag, body);
                pixels = true;
            }
            b"VP8X" | b"ANIM" | b"ANMF" | b"ALPH" | b"VP8 " | b"VP8L" => return None,
            _ => (),
        }
    }
    if extended {
        out[8] = flags;
    }
    pixels.then_some(out)
}

fn webp(mut data: &[u8]) -> Option<Vec<u8>> {
    data = data.strip_prefix(b"RIFF")?;
    let size = u32::from_le_bytes(array(&mut data)?) as usize;
    let chunks = webp_chunks(take(&mut data, size)?.strip_prefix(b"WEBP")?, false)?;
    let mut out = b"RIFF".to_vec();
    out.extend(((chunks.len() + 4) as u32).to_le_bytes());
    out.extend(b"WEBP");
    out.extend(chunks);
    Some(out)
}

#[cfg(test)]
mod tests;
