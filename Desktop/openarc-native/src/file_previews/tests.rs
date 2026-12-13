use super::*;

fn sample(width: u32, height: u32) -> Vec<u8> {
    png(&DynamicImage::new_rgb8(width, height)).unwrap()
}

#[test]
fn icon_type_does_not_depend_on_an_association_or_path() {
    assert_eq!(Kind::of("JpEg"), Kind::Image);
    assert_eq!(Kind::of("mov"), Kind::Video);
    assert_eq!(Kind::of("MP3"), Kind::Audio);
    assert_eq!(Kind::of("zip"), Kind::Archive);
    assert_eq!(Kind::of("pdf"), Kind::Document);
    for extension in ["", "x/../png", "foo.exe", "lnk", "url", "png\0", "https://host"] {
        assert_eq!(Kind::of(extension), Kind::Unknown);
    }
}

#[test]
fn unsupported_files_and_invalid_sizes_never_reach_the_reader() {
    for path in ["report.pdf", "image.svg", "photo.png.exe", "file.url", "link.lnk", "movie.mp4", "script", "a.html"] {
        assert!(thumbnail(path, 40., 2., |_| panic!("read {path}")).is_none());
    }
    for (points, scale) in [(f64::NAN, 1.), (0., 1.), (24., -1.), (-2., -3.), (1., f64::INFINITY), (513., 1.)] {
        assert!(thumbnail("photo.png", points, scale, |_| panic!("invalid size")).is_none());
    }
}

#[test]
fn a_thumbnail_preserves_aspect_ratio_and_rounds_up_to_physical_pixels() {
    let bytes = thumbnail("photo.PNG", 24.1, 1.5, |_| Some(sample(100, 50))).unwrap();
    let preview = image::load_from_memory_with_format(&bytes, ImageFormat::Png).unwrap();
    assert_eq!((preview.width(), preview.height()), (37, 19));
}

#[test]
fn unavailable_corrupt_misnamed_and_oversized_images_have_no_preview() {
    assert!(thumbnail("x.png", 40., 1., |_| None).is_none());
    assert!(thumbnail("x.png", 40., 1., |_| Some(b"<svg/>".to_vec())).is_none());
    assert!(thumbnail("x.jpg", 40., 1., |_| Some(sample(8, 8))).is_none());
    assert!(thumbnail("x.png", 40., 1., |_| Some(sample(MAX_DIMENSION + 1, 1))).is_none());
    assert!(bounded_read(std::io::repeat(0), 4).is_none());
    assert_eq!(bounded_read(&[1, 2, 3, 4][..], 4), Some(vec![1, 2, 3, 4]));
}

#[test]
fn only_absolute_local_paths_are_candidates() {
    for path in ["//server/a.png", "https://host/a.png", "file:///tmp/a.png", "a.png", "../a.png", "a\0.png"] {
        assert!(!linux_path(path));
        assert!(!windows_path(path));
    }
    for path in [
        r"\\server\share\a.png",
        r"\\?\C:\a.png",
        r"\\.\pipe\a.png",
        r"C:relative.png",
        r"C:\a:stream.png",
        r"C:\..\a.png",
        r"C:\folder.\a.png",
    ] {
        assert!(!windows_path(path));
    }
    assert!(!linux_path("/home/../mnt/a.png"));
    assert!(linux_path("/home/test/a.png"));
    assert!(windows_path(r"C:\Downloads\a.png"));
    assert!(windows_path("c:/Downloads/a.png"));
}

#[test]
fn missing_stock_icon_tries_the_generic_document_once() {
    let mut requests = Vec::new();
    let bytes = icon("jpg", 40., 1.5, |kind, side| {
        requests.push((kind, side));
        (kind == Kind::Unknown).then(|| DynamicImage::new_rgba8(side, side))
    })
    .unwrap();
    assert_eq!(requests, [(Kind::Image, 60), (Kind::Unknown, 60)]);
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Png).unwrap();
    assert_eq!((image.width(), image.height()), (60, 60));
    let mut attempts = 0;
    assert!(
        icon("unrecognized", 24., 2., |_, _| {
            attempts += 1;
            None
        })
        .is_none()
    );
    assert_eq!(attempts, 1);
    assert!(icon("zip", 0., 2., |_, _| panic!("invalid size")).is_none());
}

#[test]
fn mapped_drives_and_substituted_paths_are_not_local_volumes() {
    assert!(local_disk(r"\Device\HarddiskVolume23"));
    for device in [
        r"\Device\Mup\server\share",
        r"\Device\LanmanRedirector\server\share",
        r"\??\C:\test",
        r"\Device\HarddiskVolume",
        r"\Device\HarddiskVolume2\subdir",
    ] {
        assert!(!local_disk(device));
    }
}

#[test]
fn supported_rasters_produce_static_pngs_in_memory() {
    for (name, format) in [
        ("photo.jpg", ImageFormat::Jpeg),
        ("image.gif", ImageFormat::Gif),
        ("picture.webp", ImageFormat::WebP),
        ("sample.bmp", ImageFormat::Bmp),
        ("icon.ico", ImageFormat::Ico),
    ] {
        let mut source = Cursor::new(Vec::new());
        let frame =
            if format == ImageFormat::Ico { DynamicImage::new_rgba8(32, 16) } else { DynamicImage::new_rgb8(32, 16) };
        frame.write_to(&mut source, format).unwrap();
        let bytes = thumbnail(name, 8., 1., |_| Some(source.into_inner()))
            .unwrap_or_else(|| panic!("failed to preview {name}"));
        assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::Png);
    }
}

#[test]
fn windows_stock_bitmap_converts_alpha_and_channel_order() {
    assert!(stock_bitmap(1, vec![0; 4]).is_none());
    let rgba = stock_bitmap(1, vec![0, 64, 128, 128]).unwrap().into_rgba8();
    assert_eq!(rgba.as_raw(), &[255, 128, 0, 128]);
}
