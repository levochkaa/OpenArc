//! An Easel's view-only link: the request that publishes it on OpenArc's server (`POST /v1/shares`, kind `easel`),
//! whose page anyone with the link can view. The platform reads the pictures, made small enough to send, and sends
//! the request; the server draws the page with the same `openarc_sync_protocol::easel::page` an export writes.

use std::collections::{HashMap, hash_map::Entry};

use openarc_sync_protocol::easel::{SHARE_IMAGE_LIMIT, SHARE_IMAGES_LIMIT};
use serde_json::{Value, json};

use super::*;

pub mod picture;

/// One picture of a shared Easel, at most [`easel_share_image_limit`] bytes, of a type the page shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselShareImage {
    /// The picture's file name in the Easel, as its objects name it.
    pub name: String,
    pub data: Bytes,
}

/// Each picture of a shared Easel is at most this large; the platform makes larger ones smaller first.
#[uniffi::export(name = "core_easel_share_image_limit")]
pub fn easel_share_image_limit() -> u32 {
    SHARE_IMAGE_LIMIT as u32
}

/// Whether the platform can skip resizing. The request still checks and cleans the container.
#[uniffi::export(name = "core_easel_share_image_fits")]
pub fn easel_share_image_fits(data: Bytes) -> bool {
    data.0.len() <= SHARE_IMAGE_LIMIT && picture::Format::read(&data.0).is_some()
}

fn fits(size: usize, total: usize) -> bool {
    size <= SHARE_IMAGE_LIMIT && total + size <= SHARE_IMAGES_LIMIT
}

fn pair(point: &CoreEaselPoint) -> Value {
    json!([point.x, point.y])
}

/// The request that shares the Easel by link, as JSON: its objects back to front, and the pictures among `images`
/// its objects name, in their order, while they fit the server's limits; an object whose picture did not fit keeps
/// its place without it.
#[uniffi::export(name = "core_easel_share_request")]
pub fn easel_share_request(document: CoreEaselDocument, title: String, images: Vec<CoreEaselShareImage>) -> String {
    let mut sent = Vec::new();
    let mut total = 0;
    // Cache failures too: many objects can reference the same malformed file.
    let mut names: HashMap<&str, Option<String>> = HashMap::new();
    let mut name_of = |file_name: &str| -> Option<String> {
        let image = images.iter().find(|image| image.name == file_name)?;
        let name_slot = match names.entry(&image.name) {
            Entry::Occupied(entry) => return entry.get().clone(),
            Entry::Vacant(entry) => entry.insert(None),
        };
        let bytes = &image.data.0;
        if sent.len() >= 60 || !plain_file_name(file_name) || !fits(bytes.len(), total) {
            return None;
        }
        let format = picture::Format::read(bytes)?;
        let clean = format.clean(bytes)?;
        if !fits(clean.len(), total) {
            return None;
        }
        total += clean.len();
        let extension = format.extension();
        let name = format!("image-{}.{extension}", sent.len() + 1);
        let data = format!("data:image/{extension};base64,{}", crate::base64::encode(&clean));
        sent.push(json!({"name": name, "data": data}));
        *name_slot = Some(name.clone());
        Some(name)
    };
    let objects: Vec<Value> = document
        .objects
        .iter()
        // Exclude local cards before selecting their pictures for upload.
        .filter(|object| match &object.content {
            CoreEaselContent::Capture { capture } => crate::share::is_web_address(&capture.url_string),
            CoreEaselContent::Link { link } => crate::share::is_web_address(&link.url_string),
            _ => true,
        })
        .take(2000)
        .map(|object| {
            let frame =
                json!([object.frame.x, object.frame.y, object.frame.width.max(0.), object.frame.height.max(0.)]);
            match &object.content {
                CoreEaselContent::Text { text } => json!({
                    "type": "text",
                    "frame": frame,
                    "string": text.string.chars().take(20_000).collect::<String>(),
                    "style": text.style.raw(),
                    "font": text.font.raw(),
                    "formats": text.formats.iter().take(2000).map(|format| json!({
                        "location": format.location,
                        "length": format.length,
                        "bold": format.bold,
                        "italic": format.italic,
                        "underline": format.underline,
                        "strikethrough": format.strikethrough,
                        "link": format.link.as_deref().filter(|link| link.len() <= 4096).and_then(openarc_sync_protocol::easel::page::safe_href),
                    })).collect::<Vec<_>>(),
                }),
                CoreEaselContent::Shape { shape } => json!({
                    "type": "shape",
                    "frame": frame,
                    "kind": shape.kind.raw(),
                    "color": shape.color.raw(),
                    "points": shape.points.iter().take(10_000).map(pair).collect::<Vec<_>>(),
                    "arrowStart": pair(&shape.arrow_start),
                    "arrowEnd": pair(&shape.arrow_end),
                }),
                CoreEaselContent::Image { image } => json!({
                    "type": "image",
                    "frame": frame,
                    "image": name_of(&image.file_name),
                    "alt": image.alt_text.as_deref().map(|alt| alt.chars().take(1000).collect::<String>()),
                }),
                CoreEaselContent::Capture { capture } => json!({
                    "type": "capture",
                    "frame": frame,
                    "image": name_of(&capture.file_name),
                    "url": capture.url_string,
                    "title": capture.title.chars().take(300).collect::<String>(),
                }),
                CoreEaselContent::Link { link } => json!({
                    "type": "link",
                    "frame": frame,
                    "image": link.file_name.as_deref().and_then(&mut name_of),
                    "url": link.url_string,
                    "title": link.title.chars().take(300).collect::<String>(),
                    "summary": link.summary.as_deref().map(|summary| summary.chars().take(1000).collect::<String>()),
                }),
            }
        })
        .collect();
    json!({
        "kind": "easel",
        "sourceID": document.id,
        "title": title.chars().take(300).collect::<String>(),
        "palette": document.palette.raw(),
        "objects": objects,
        "images": sent,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // A black pixel with "synthetic-private-marker" in a tEXt comment.
    const WITH_COMMENT: &str = concat!(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAAIHRFWHRDb21tZW50AHN5bnRoZXRpYy1w",
        "cml2YXRlLW1hcmtlcmDk97UAAAAMSURBVHicY2BgYAAAAAQAAfYXOFUAAAAASUVORK5CYII="
    );
    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC";

    fn picture(file: &str) -> CoreEaselObject {
        CoreEaselObject {
            id: file.into(),
            frame: TITLE_FRAME,
            content: CoreEaselContent::Image {
                image: CoreEaselImage { file_name: file.into(), alt_text: Some("A barn".into()) },
            },
        }
    }

    #[test]
    fn only_public_pictures_are_named_and_cleaned_once() {
        let mut document = easel_new("E".into(), "T".into(), Some("Trip".into()), 0., "U".into());
        for file in ["private-camera.jpg", "big.png", "private-camera.jpg", "../outside.png", "broken.png"] {
            document.objects.push(picture(file));
        }
        document.objects.push(CoreEaselObject {
            id: "L".into(),
            frame: CoreEaselRect { x: 0., y: 400., width: 300., height: 300. },
            content: CoreEaselContent::Link {
                link: CoreEaselLink {
                    url_string: "file:///etc/hosts".into(),
                    title: "Local".into(),
                    summary: None,
                    file_name: Some("local.png".into()),
                    video_url_string: None,
                    is_live: false,
                },
            },
        });
        let png = crate::base64::decode(WITH_COMMENT).unwrap();
        let mut big = png.clone();
        big.resize(SHARE_IMAGE_LIMIT + 1, 0);
        let mut images: Vec<_> = ["private-camera.jpg", "local.png", "unused.png", "../outside.png"]
            .map(|name| CoreEaselShareImage { name: name.into(), data: Bytes(png.clone()) })
            .into();
        images.push(CoreEaselShareImage { name: "big.png".into(), data: Bytes(big) });
        images.push(CoreEaselShareImage { name: "broken.png".into(), data: Bytes(png[..60].to_vec()) });
        let request = easel_share_request(document, "Trip".into(), images);
        for private in ["private-camera", "local.png", "unused.png", "outside.png", "file://", "big.png", "broken.png"]
        {
            assert!(!request.contains(private));
        }
        let request: Value = serde_json::from_str(&request).unwrap();
        assert_eq!(request["kind"], "easel");
        assert_eq!(request["sourceID"], "E");
        let objects = request["objects"].as_array().unwrap();
        assert_eq!(objects.len(), 6, "the local card stays out");
        assert_eq!(objects[0]["type"], "text");
        assert_eq!(objects[1]["image"], "image-1.png");
        assert_eq!(objects[1]["alt"], "A barn");
        assert_eq!(objects[2]["image"], Value::Null);
        assert_eq!(objects[3]["image"], "image-1.png");
        assert_eq!(request["images"].as_array().unwrap().len(), 1);
        assert_eq!(objects[4]["image"], Value::Null);
        assert_eq!(objects[5]["image"], Value::Null);
        assert_eq!(request["images"][0]["name"], objects[1]["image"]);
        assert_eq!(request["images"][0]["data"], format!("data:image/png;base64,{PIXEL}"));
        assert!(easel_share_image_fits(Bytes(png)));
        assert!(!easel_share_image_fits(Bytes(b"<svg/>".to_vec())));
    }

    #[test]
    fn a_capture_and_link_card_share_one_name_but_an_internal_capture_stays_local() {
        let mut document = easel_new("E".into(), "T".into(), None, 0., "U".into());
        for (file, url) in [("public.png", "https://example.org"), ("local.png", "openarc://settings")] {
            document.objects.push(CoreEaselObject {
                id: file.into(),
                frame: TITLE_FRAME,
                content: CoreEaselContent::Capture {
                    capture: CoreEaselCapture {
                        file_name: file.into(),
                        url_string: url.into(),
                        title: "Page".into(),
                        region: TITLE_FRAME,
                        is_live: false,
                        captured_at: 0.,
                    },
                },
            });
        }
        document.objects.push(CoreEaselObject {
            id: "link".into(),
            frame: TITLE_FRAME,
            content: CoreEaselContent::Link {
                link: CoreEaselLink {
                    url_string: "https://example.org".into(),
                    title: "Page".into(),
                    summary: None,
                    file_name: Some("public.png".into()),
                    video_url_string: None,
                    is_live: false,
                },
            },
        });
        let images = ["local.png", "public.png"]
            .map(|name| CoreEaselShareImage { name: name.into(), data: Bytes(crate::base64::decode(PIXEL).unwrap()) });
        let request = easel_share_request(document, "T".into(), images.into());
        assert!(!request.contains("public.png") && !request.contains("local.png") && !request.contains("openarc://"));
        let request: Value = serde_json::from_str(&request).unwrap();
        assert_eq!(request["images"].as_array().unwrap().len(), 1);
        assert_eq!(request["objects"].as_array().unwrap().len(), 3);
        assert_eq!(request["objects"][1]["image"], "image-1.png");
        assert_eq!(request["objects"][2]["image"], "image-1.png");
    }

    #[test]
    fn byte_and_count_limits_still_allow_references_to_the_first_picture() {
        assert!(fits(SHARE_IMAGE_LIMIT, SHARE_IMAGES_LIMIT - SHARE_IMAGE_LIMIT));
        assert!(!fits(SHARE_IMAGE_LIMIT + 1, 0));
        assert!(!fits(SHARE_IMAGE_LIMIT, SHARE_IMAGES_LIMIT - SHARE_IMAGE_LIMIT + 1));
        let mut document = easel_new("E".into(), "T".into(), None, 0., "U".into());
        let mut images = Vec::new();
        for i in 0..61 {
            let name = format!("local-{i}");
            document.objects.push(picture(&name));
            images.push(CoreEaselShareImage { name, data: Bytes(crate::base64::decode(PIXEL).unwrap()) });
        }
        document.objects.push(picture("local-0"));
        let request: Value = serde_json::from_str(&easel_share_request(document, "T".into(), images)).unwrap();
        assert_eq!(request["images"].as_array().unwrap().len(), 60);
        assert_eq!(request["objects"][60]["image"], "image-60.png");
        assert_eq!(request["objects"][61]["image"], Value::Null);
        assert_eq!(request["objects"][62]["image"], "image-1.png");
    }
}
