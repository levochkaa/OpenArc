use super::*;

// Big-endian TIFF with orientation 6, a GPS pointer and private bytes in the padding and trailer.
const EXIF: &[u8] = b"MM\0*\0\0\0\x08\0\x02\x01\x12\0\x03\0\0\0\x01\0\x06XX\
    \x88\x25\0\x04\0\0\0\x01\0\0\0\x26\0\0\0\0private";
const ROTATE: &[u8] = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";

fn check(input: &[u8], expected: &[u8]) {
    let format = Format::read(input).unwrap();
    assert_eq!(format.clean(input).as_deref(), Some(expected));
    assert_eq!(format.clean(expected).as_deref(), Some(expected));
    // A truncated block must never fall back to the private input.
    for end in 0..expected.len() {
        assert!(format.clean(&expected[..end]).is_none(), "accepted prefix of {end} bytes");
    }
}

#[test]
fn png_keeps_color_and_frames_without_text_or_location() {
    let mut input = b"\x89PNG\r\n\x1a\n".to_vec();
    png_chunk(&mut input, b"IHDR", b"\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0");
    png_chunk(&mut input, b"sRGB", &[0]);
    let mut expected = input.clone();
    for tag in [b"iTXt", b"zTXt", b"tEXt", b"vpAg"] {
        png_chunk(&mut input, tag, b"private");
    }
    png_chunk(&mut input, b"eXIf", EXIF);
    png_chunk(&mut expected, b"eXIf", ROTATE);
    for bytes in [&mut input, &mut expected] {
        png_chunk(bytes, b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]);
        png_chunk(bytes, b"fcTL", &[0; 26]);
        png_chunk(bytes, b"IDAT", &[1, 2, 3]);
        png_chunk(bytes, b"fcTL", &[1; 26]);
        png_chunk(bytes, b"fdAT", &[0, 0, 0, 2, 4, 5]);
        png_chunk(bytes, b"IEND", &[]);
    }
    input.extend(b"private");
    check(&input, &expected);
    input[30] ^= 1;
    assert!(png(&input).is_none());
}

#[test]
fn jpeg_strips_app_data_and_comments_between_scans() {
    let mut input = vec![0xff, 0xd8];
    let mut expected = input.clone();
    jpeg_segment(&mut input, 0xe1, &[b"Exif\0\0".as_slice(), EXIF].concat());
    jpeg_segment(&mut expected, 0xe1, &[b"Exif\0\0".as_slice(), ROTATE].concat());
    for marker in [0xe1, 0xe2, 0xed, 0xfe] {
        jpeg_segment(&mut input, marker, b"private");
    }
    for bytes in [&mut input, &mut expected] {
        jpeg_segment(bytes, 0xee, b"Adobe\0d\0\0\0\0\x01");
        jpeg_segment(bytes, 0xc2, &[8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
        jpeg_segment(bytes, 0xda, &[1, 1, 0, 0, 0, 0]);
        bytes.extend([1, 0xff, 0, 0xe1, 0xff, 0xd2, 2]);
    }
    jpeg_segment(&mut input, 0xfe, b"private");
    for bytes in [&mut input, &mut expected] {
        jpeg_segment(bytes, 0xda, &[1, 1, 0, 1, 63, 0]);
        bytes.extend([3, 0xff, 0xd9]);
    }
    input.extend(b"private");
    check(&input, &expected);
}

#[test]
fn gif_keeps_the_loop_and_frame_delays_only() {
    let mut input = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xff\x0bNETSCAPE2.0\x03\x01\x02\0\0".to_vec();
    let mut expected = input.clone();
    for delay in [5, 20] {
        input.extend(b"!\xfe\x03pri\x04vate\0!\xff\x0bXMP DataXMP\x07private\0");
        for bytes in [&mut input, &mut expected] {
            bytes.extend([0x21, 0xf9, 4, 0, delay, 0, 0, 0]);
            bytes.extend(b",\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0");
        }
    }
    input.extend(b";private");
    expected.push(b';');
    check(&input, &expected);
}

#[test]
fn webp_recomputes_lengths_flags_and_padding_including_inside_frames() {
    fn animation(private: bool) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
        let flags = if private { 0x2e } else { 0x0a };
        webp_chunk(&mut bytes, b"VP8X", &[flags, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        if private {
            webp_chunk(&mut bytes, b"ICCP", b"private");
            webp_chunk(&mut bytes, b"XMP ", b"private");
        }
        webp_chunk(&mut bytes, b"ANIM", &[0; 6]);
        for delay in [5, 20] {
            let mut frame = vec![0; 16];
            frame[12] = delay;
            webp_chunk(&mut frame, b"VP8L", b"\x2f\0\0\0\0");
            if private {
                *frame.last_mut().unwrap() = 42;
                webp_chunk(&mut frame, b"XMP ", b"private");
            }
            webp_chunk(&mut bytes, b"ANMF", &frame);
        }
        webp_chunk(&mut bytes, b"EXIF", if private { EXIF } else { ROTATE });
        let length = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&length.to_le_bytes());
        bytes
    }
    check(&animation(true), &animation(false));
}

#[test]
fn malformed_offsets_and_lengths_cannot_escape_the_container() {
    assert!(orientation(b"II*\0\xff\xff\xff\xff").is_none());
    assert!(jpeg(b"\xff\xd8\xff\xe0\0\x01").is_none());
    assert!(png(b"\x89PNG\r\n\x1a\n\xff\xff\xff\xffIHDR").is_none());
    assert!(webp(b"RIFF\x0c\0\0\0WEBPVP8L\xff\xff\xff\xff").is_none());
    assert!(gif(b"GIF89a\x01\0\x01\0\0\0\0!\xfe\xff").is_none());
}

#[test]
fn icc_keeps_the_transfer_curve_and_white_point_without_device_or_author() {
    use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
    use std::io::{Read, Write};

    let mut icc = vec![0; 212];
    icc[..4].copy_from_slice(&212u32.to_be_bytes());
    icc[16..24].copy_from_slice(b"GRAYXYZ ");
    icc[36..40].copy_from_slice(b"acsp");
    icc[48..56].copy_from_slice(b"device42");
    icc[128..132].copy_from_slice(&3u32.to_be_bytes());
    icc[132..144].copy_from_slice(b"kTRC\0\0\0\xa8\0\0\0\x0c");
    icc[144..156].copy_from_slice(b"wtpt\0\0\0\xb4\0\0\0\x14");
    icc[156..168].copy_from_slice(b"cprt\0\0\0\xc8\0\0\0\x0c");
    icc[168..172].copy_from_slice(b"curv");
    icc[180..184].copy_from_slice(b"XYZ ");
    icc[200..212].copy_from_slice(b"text\0\0\0\0name");
    let mut encoder = ZlibEncoder::new(b"private\0\0".to_vec(), Compression::fast());
    encoder.write_all(&icc).unwrap();
    let png_profile = profile::png(&encoder.finish().unwrap()).unwrap();
    let mut clean = Vec::new();
    ZlibDecoder::new(png_profile.strip_prefix(b"ICC\0\0").unwrap()).read_to_end(&mut clean).unwrap();
    assert_eq!(&clean[48..56], &[0; 8]);
    assert_eq!(&clean[128..132], &2u32.to_be_bytes());
    assert_eq!(&clean[156..], &icc[168..200]);
    assert_eq!(profile::matrix(&clean).unwrap(), clean);
    icc[136..140].fill(0xff);
    assert!(profile::matrix(&icc).is_none());
}
