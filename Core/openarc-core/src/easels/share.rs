//! An Easel's view-only link: the request that publishes it on OpenArc's server (`POST /v1/shares`, kind `easel`),
//! whose page anyone with the link can view. The platform reads the pictures, made small enough to send, and sends
//! the request; the server draws the page with the same `openarc_sync_protocol::easel::page` an export writes.

use serde_json::{Value, json};

use super::*;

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
    openarc_sync_protocol::easel::SHARE_IMAGE_LIMIT as u32
}

/// The type of a picture the shared page shows, from its bytes.
fn picture_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.len() > 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Whether the shared page can show this picture as it is: a PNG, JPEG, GIF or WebP small enough to send.
#[uniffi::export(name = "core_easel_share_image_fits")]
pub fn easel_share_image_fits(data: Bytes) -> bool {
    data.0.len() <= openarc_sync_protocol::easel::SHARE_IMAGE_LIMIT && picture_type(&data.0).is_some()
}

/// A name the server takes: letters, digits, dots, dashes and underscores.
fn share_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '-' })
        .take(100)
        .collect();
    let cleaned = cleaned.trim_start_matches('.');
    if cleaned.is_empty() { "picture".to_owned() } else { cleaned.to_owned() }
}

fn pair(point: &CoreEaselPoint) -> Value {
    json!([point.x, point.y])
}

/// The request that shares the Easel by link, as JSON: its objects back to front, and the pictures among `images`
/// its objects name, in their order, while they fit the server's limits; an object whose picture did not fit keeps
/// its place without it.
#[uniffi::export(name = "core_easel_share_request")]
pub fn easel_share_request(document: CoreEaselDocument, title: String, images: Vec<CoreEaselShareImage>) -> String {
    use openarc_sync_protocol::easel::{SHARE_IMAGE_LIMIT, SHARE_IMAGES_LIMIT};
    let mut sent: Vec<(String, String, Value)> = Vec::new();
    let mut total = 0;
    let mut name_of = |file_name: &str| -> Option<String> {
        if let Some((_, name, _)) = sent.iter().find(|(file, _, _)| file == file_name) {
            return Some(name.clone());
        }
        let image = images.iter().find(|image| image.name == file_name)?;
        let content_type = picture_type(&image.data.0)?;
        if image.data.0.len() > SHARE_IMAGE_LIMIT || total + image.data.0.len() > SHARE_IMAGES_LIMIT || sent.len() >= 60
        {
            return None;
        }
        total += image.data.0.len();
        let base = share_name(file_name);
        let mut name = base.clone();
        let mut next = 1;
        while sent.iter().any(|(_, taken, _)| *taken == name) {
            let prefix = format!("{next}-");
            name = format!("{prefix}{}", &base[..base.len().min(100 - prefix.len())]);
            next += 1;
        }
        let data = format!("data:{content_type};base64,{}", crate::base64::encode(&image.data.0));
        sent.push((file_name.to_owned(), name.clone(), json!({"name": name, "data": data})));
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
    let images: Vec<Value> = sent.into_iter().map(|(_, _, value)| value).collect();
    json!({
        "kind": "easel",
        "sourceID": document.id,
        "title": title.chars().take(300).collect::<String>(),
        "palette": document.palette.raw(),
        "objects": objects,
        "images": images,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_carries_the_objects_and_only_the_pictures_that_fit() {
        let mut document = easel_new("E".into(), "T".into(), Some("Trip".into()), 0., "U".into());
        let picture = |id: &str, file: &str| CoreEaselObject {
            id: id.into(),
            frame: CoreEaselRect { x: 0., y: 200., width: 100., height: 100. },
            content: CoreEaselContent::Image {
                image: CoreEaselImage { file_name: file.into(), alt_text: Some("A barn".into()) },
            },
        };
        document.objects.push(picture("P", "a b.png"));
        document.objects.push(picture("Q", "big.png"));
        document.objects.push(picture("R", "a b.png"));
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
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"rest"].concat();
        let big = [b"\x89PNG\r\n\x1a\n".as_slice(), &vec![0; openarc_sync_protocol::easel::SHARE_IMAGE_LIMIT]].concat();
        let request: Value = serde_json::from_str(&easel_share_request(
            document,
            "Trip".into(),
            vec![
                CoreEaselShareImage { name: "a b.png".into(), data: Bytes(png.clone()) },
                CoreEaselShareImage { name: "big.png".into(), data: Bytes(big) },
                CoreEaselShareImage { name: "local.png".into(), data: Bytes(png.clone()) },
            ],
        ))
        .unwrap();
        assert_eq!(request["kind"], "easel");
        assert_eq!(request["sourceID"], "E");
        let objects = request["objects"].as_array().unwrap();
        assert_eq!(objects.len(), 4, "the local card stays out");
        assert_eq!(objects[0]["type"], "text");
        assert_eq!(objects[1]["image"], "a-b.png");
        assert_eq!(objects[1]["alt"], "A barn");
        assert_eq!(objects[2]["image"], Value::Null);
        assert_eq!(objects[3]["image"], "a-b.png");
        assert_eq!(request["images"].as_array().unwrap().len(), 1);
        assert!(request["images"][0]["data"].as_str().unwrap().starts_with("data:image/png;base64,"));
        assert!(easel_share_image_fits(Bytes(png)));
        assert!(!easel_share_image_fits(Bytes(b"<svg/>".to_vec())));
    }
}
