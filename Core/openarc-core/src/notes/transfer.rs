//! Reading exported notes without a platform HTML reader or archive utility.
use std::{fs, io, path::Path};

use super::{CoreImportedNoteText, CoreNoteBlock, CoreNoteParagraph, CoreNoteRun, html_title, import_html, markdown};
use crate::agent::html_read::{HtmlNode, fragment};

/// Unpack note documents and their attachments in a fresh, temporary directory. Never follow archive links.
pub fn unzip(file: &Path, folder: &Path, documents: &[&str], images: &[&str]) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(fs::File::open(file)?)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if !entry.is_file() {
            continue;
        }
        let relative = entry.enclosed_name().ok_or(io::ErrorKind::InvalidData)?;
        let Some(extension) = relative.extension().and_then(|ext| ext.to_str()) else { continue };
        if relative.components().any(|part| !matches!(part, std::path::Component::Normal(_)))
            || relative.starts_with("__MACOSX")
            || !documents.iter().chain(images).any(|ext| extension.eq_ignore_ascii_case(ext))
        {
            continue;
        }
        let path = folder.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        io::copy(&mut entry, &mut fs::File::create_new(path)?)?;
    }
    Ok(())
}

/// Reads a static document. Only the importer can resolve a picture, from the export itself.
pub fn html(data: &[u8], fallback: &str, mut image: impl FnMut(&str) -> Option<String>) -> CoreImportedNoteText {
    let nodes = fragment(&String::from_utf8_lossy(data));
    let mut writer =
        Writer { paragraphs: vec![], runs: vec![], block: CoreNoteBlock::Paragraph, lists: vec![], image: &mut image };
    writer.visit(&nodes, &CoreNoteRun::default());
    writer.flush();
    import_html(html_title(data).as_deref(), &markdown::markdown(&writer.paragraphs, false), fallback)
}

struct Writer<'a> {
    paragraphs: Vec<CoreNoteParagraph>,
    runs: Vec<CoreNoteRun>,
    block: CoreNoteBlock,
    lists: Vec<bool>,
    image: &'a mut dyn FnMut(&str) -> Option<String>,
}

impl Writer<'_> {
    fn flush(&mut self) {
        if let Some(last) = self.runs.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        if !self.runs.is_empty() {
            self.paragraphs.push(CoreNoteParagraph { block: self.block, runs: std::mem::take(&mut self.runs) });
        }
        self.block = CoreNoteBlock::Paragraph;
    }

    fn visit(&mut self, children: &[HtmlNode], style: &CoreNoteRun) {
        for node in children {
            match node {
                HtmlNode::Text(text) => {
                    let mut run = style.clone();
                    for c in text.chars() {
                        if c.is_whitespace() {
                            if !run.text.is_empty() && !run.text.ends_with(' ')
                                || run.text.is_empty() && self.runs.last().is_some_and(|last| !last.text.ends_with(' '))
                            {
                                run.text.push(' ');
                            }
                        } else {
                            run.text.push(c);
                        }
                    }
                    if !run.text.is_empty() {
                        self.runs.push(run);
                    }
                }
                HtmlNode::Element { tag, children, .. } => {
                    if node.is_hidden() {
                        continue;
                    }
                    let mut run = style.clone();
                    let tag = tag.as_str();
                    let block = match tag {
                        "head" | "title" | "script" | "style" | "noscript" | "template" | "iframe" => continue,
                        "h1" => Some(CoreNoteBlock::Heading { level: 1 }),
                        "h2" => Some(CoreNoteBlock::Heading { level: 2 }),
                        "h3" | "h4" | "h5" | "h6" => Some(CoreNoteBlock::Heading { level: 3 }),
                        "li" => {
                            let level = self.lists.len().saturating_sub(1) as u32;
                            Some(if self.lists.last() == Some(&true) {
                                CoreNoteBlock::Numbered { level }
                            } else {
                                CoreNoteBlock::Bulleted { level }
                            })
                        }
                        "ol" | "ul" => {
                            self.lists.push(tag == "ol");
                            Some(CoreNoteBlock::Paragraph)
                        }
                        "p" | "div" if self.runs.is_empty() && !self.lists.is_empty() => None,
                        "p" | "div" | "section" | "article" | "br" | "tr" | "blockquote" => {
                            Some(CoreNoteBlock::Paragraph)
                        }
                        _ => None,
                    };
                    match tag {
                        "strong" | "b" => run.bold = true,
                        "em" | "i" => run.italic = true,
                        "u" => run.underline = true,
                        "del" | "s" | "strike" => run.strike = true,
                        "a" => run.link = node.attr("href").map(str::to_owned),
                        "img" => {
                            run.image_id = node.attr("src").and_then(&mut self.image);
                            run.text =
                                if run.image_id.is_some() { "\u{fffc}" } else { node.attr("alt").unwrap_or_default() }
                                    .to_owned();
                            if !run.text.is_empty() {
                                self.runs.push(run);
                            }
                            continue;
                        }
                        _ => {}
                    }
                    if let Some(block) = block {
                        self.flush();
                        self.block = block;
                    }
                    self.visit(children, &run);
                    if block.is_some() {
                        self.flush();
                    }
                    if matches!(tag, "ul" | "ol") {
                        self.lists.pop();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_html_notes_with_formatting_lists_links_and_pictures() {
        let note = html(
            br#"<head><title>A &amp; B</title></head><body>
            <h1>A &amp; B</h1><script>hidden</script><p>Read <b>this</b> <a href="https://example.org/">page</a></p>
            <ul><li><p>One</p></li><li><i>Two</i></li></ul><img src="attachments/photo.png"></body>"#,
            "Title",
            |path| (path == "attachments/photo.png").then(|| "pic".into()),
        );
        assert_eq!(note.title, "A & B");
        assert_eq!(note.markdown, "Read **this** [page](https://example.org/)\n- One\n- *Two*\n![](note-image:pic)");
    }

    #[test]
    fn extracts_only_documents_and_attachments_inside_the_archive() {
        let root = std::env::temp_dir().join(format!("oa-notes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = root.join("unpacked");
        fs::create_dir_all(&folder).unwrap();
        let path = root.join("notes.zip");
        let mut archive = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for name in ["Notes/A.md", "Notes/attachments/photo.PNG", "other.bin", "../outside.md"] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(b"data").unwrap();
        }
        drop(archive.finish().unwrap());
        assert!(unzip(&path, &folder, &["md"], &["png"]).is_err());
        assert_eq!(fs::read(folder.join("Notes/A.md")).unwrap(), b"data");
        assert!(folder.join("Notes/attachments/photo.PNG").exists());
        assert!(!folder.join("other.bin").exists());
        assert!(!root.join("outside.md").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
