use libflatpak::{gio, prelude::*};
use quick_xml::{Reader, events::Event};
use std::path::Path;
#[derive(Default)]
pub struct Entry {
    pub reference: String,
    pub name: String,
    pub summary: String,
    pub categories: Vec<String>,
    pub icon: String,
    pub description: String,
    pub screenshots: Vec<String>,
}
pub fn read(path: &Path, cancel: &gio::Cancellable) -> super::Result<Vec<Entry>> {
    let input = gio::File::for_path(path).read(Some(cancel))?;
    let decoder = gio::ZlibDecompressor::new(gio::ZlibCompressorFormat::Gzip);
    let input = gio::ConverterInputStream::new(&input, &decoder);
    let mut bytes = Vec::new();
    loop {
        let part = input.read_bytes(65536, Some(cancel))?;
        if part.is_empty() {
            break;
        }
        if bytes.len() + part.len() > 64 * 1024 * 1024 {
            return Err("Catalog exceeds supported size".into());
        }
        bytes.extend_from_slice(&part);
    }
    parse(&bytes)
}
fn parse(bytes: &[u8]) -> super::Result<Vec<Entry>> {
    let mut reader = Reader::from_reader(bytes);
    let mut entries = Vec::new();
    let mut entry = None;
    let mut field = String::new();
    let mut stack = Vec::<Vec<u8>>::new();
    let mut fields = Vec::new();
    let mut localized = Vec::new();
    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                fields.push(field.clone());
                let translated = localized.last().copied().unwrap_or(false)
                    || e.attributes()
                        .flatten()
                        .any(|a| a.key.as_ref() == b"xml:lang");
                localized.push(translated);
                if field != "description" {
                    field.clear();
                }
                if e.name().as_ref() == b"component" {
                    entry = Some(Entry::default());
                } else if entry.is_some()
                    && stack.last().is_some_and(|p| p == b"component")
                    && !e
                        .attributes()
                        .flatten()
                        .any(|a| a.key.as_ref() == b"xml:lang")
                {
                    match e.name().as_ref() {
                        b"name" => field = "name".into(),
                        b"summary" => field = "summary".into(),
                        b"bundle"
                            if e.attributes().flatten().any(|a| {
                                a.key.as_ref() == b"type" && a.value.as_ref() == b"flatpak"
                            }) =>
                        {
                            field = "bundle".into()
                        }
                        _ => {}
                    }
                }
                if entry.is_some()
                    && e.name().as_ref() == b"category"
                    && stack.last().is_some_and(|p| p == b"categories")
                {
                    field = "category".into();
                }
                if entry.is_some()
                    && e.name().as_ref() == b"icon"
                    && stack.last().is_some_and(|p| p == b"component")
                    && e.attributes()
                        .flatten()
                        .any(|a| a.key.as_ref() == b"type" && a.value.as_ref() == b"cached")
                {
                    field = "icon".into();
                }
                if entry.is_some()
                    && e.name().as_ref() == b"image"
                    && stack.last().is_some_and(|p| p == b"screenshot")
                    && e.attributes()
                        .flatten()
                        .any(|a| a.key.as_ref() == b"type" && a.value.as_ref() == b"source")
                {
                    field = "screenshot".into();
                }
                if entry.is_some()
                    && e.name().as_ref() == b"p"
                    && stack.last().is_some_and(|p| p == b"description")
                {
                    field = "description".into();
                }
                if translated {
                    field.clear();
                }
                stack.push(e.name().as_ref().to_vec());
            }
            Event::Text(t) => {
                if let Some(e) = entry.as_mut() {
                    append(e, &field, &t.decode()?);
                }
            }
            Event::GeneralRef(r) => {
                if let Some(e) = entry.as_mut() {
                    let encoded = format!("&{};", r.decode()?);
                    append(e, &field, &quick_xml::escape::unescape(&encoded)?);
                }
            }
            Event::End(e) => {
                stack.pop();
                localized.pop();
                if e.name().as_ref() == b"p"
                    && let Some(entry) = entry.as_mut()
                {
                    bounded(&mut entry.description, "\n", 8000);
                }
                field = fields.pop().unwrap_or_default();
                if e.name().as_ref() == b"component"
                    && let Some(mut e) = entry.take()
                    && !e.reference.is_empty()
                {
                    e.name = e.name.trim().into();
                    e.summary = e.summary.trim().into();
                    e.reference = e.reference.trim().into();
                    entries.push(e);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(entries)
}
fn bounded(target: &mut String, text: &str, limit: usize) {
    let mut n = text.len().min(limit.saturating_sub(target.len()));
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    target.push_str(&text[..n]);
}
fn append(entry: &mut Entry, field: &str, text: &str) {
    match field {
        "name" => bounded(&mut entry.name, text, 256),
        "summary" => bounded(&mut entry.summary, text, 1000),
        "description" => bounded(&mut entry.description, text, 8000),
        "screenshot"
            if text.trim().starts_with("https://")
                && text.len() <= 2048
                && entry.screenshots.len() < 8 =>
        {
            entry.screenshots.push(text.trim().into())
        }
        "bundle" => bounded(&mut entry.reference, text, 512),
        "category" if text.len() < 128 && entry.categories.len() < 32 => {
            entry.categories.push(text.trim().into())
        }
        "icon" if entry.icon.is_empty() && text.len() <= 256 => entry.icon = text.trim().into(),
        _ => {}
    }
}
/// Only catalog-owned local cached icon filenames are resolved. No remote fetches.
pub fn icon_path(directory: &Path, name: &str) -> String {
    if name.is_empty()
        || Path::new(name).components().count() != 1
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
    {
        return String::new();
    }
    for size in ["128x128", "64x64"] {
        let path = directory.join("icons").join(size).join(name);
        if path.is_file() {
            return path.to_string_lossy().into_owned();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storefront_metadata_is_bounded_and_not_translated() {
        let entries = parse(br#"<components><component><name>Paint</name><bundle type="flatpak">app/org.example.Paint/aarch64/stable</bundle><categories><category>Graphics</category></categories><icon type="cached">paint.png</icon><description><p>Make <em>great</em> art.</p><p xml:lang="fr">Ignore</p></description><screenshots><screenshot><image type="source">https://example.test/image.png</image><image type="source">file:///secret</image></screenshot></screenshots></component></components>"#).unwrap();
        let e = &entries[0];
        assert_eq!(e.categories, ["Graphics"]);
        assert_eq!(e.icon, "paint.png");
        assert!(e.description.contains("Make great art."));
        assert!(!e.description.contains("Ignore"));
        assert_eq!(e.screenshots, ["https://example.test/image.png"]);
        let mut e = Entry::default();
        append(&mut e, "description", &"☃".repeat(9000));
        assert!(e.description.len() <= 8000);
        assert_eq!(icon_path(Path::new("/tmp"), "../secret"), "");
    }
    #[test]
    fn catalog_is_not_limited_to_one_hundred_apps() {
        let xml = format!("<components>{}</components>", "<component><bundle type=\"flatpak\">app/org.example.App/aarch64/stable</bundle></component>".repeat(150));
        assert_eq!(parse(xml.as_bytes()).unwrap().len(), 150);
    }
    #[test]
    fn reads_flatpak_not_other_bundles_or_translations() {
        let entries=parse(br#"<components><component><id>org.example.App</id><name>Editor &amp; Notes</name><developer><name>Wrong Name</name></developer><name xml:lang="fr">Editeur</name><summary>Write notes</summary><bundle type="flatpak">app/org.example.App/aarch64/stable</bundle></component><component><bundle type="package">bad</bundle></component></components>"#).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Editor & Notes");
        assert_eq!(entries[0].summary, "Write notes");
    }
    #[test]
    fn invalid_xml_is_error() {
        assert!(parse(b"<components><component></broken>").is_err());
    }
}
