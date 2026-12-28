//! Bounded worker wire format. Pipes are inherited directly; no public socket.
use std::io::{self, BufRead};
pub const MAX_LINE: usize = 65536;

pub fn valid_name(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value.len() <= 255
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
pub fn valid_ref(value: &str) -> bool {
    let parts: Vec<_> = value.split('/').collect();
    parts.len() == 4
        && parts[0] == "app"
        && parts[1..].iter().all(|s| valid_name(s))
        && parts[1].split('.').count() >= 3
}
/// Match words across names, IDs and summaries rather than requiring an exact phrase.
pub fn matches_query(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

pub fn valid_scope(value: &str) -> bool {
    matches!(value, "user" | "system")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    App {
        scope: String,
        reference: String,
        origin: String,
        name: String,
        summary: String,
        installed: bool,
        categories: String,
        icon: String,
        description: String,
        screenshots: String,
    },
    Source {
        scope: String,
        name: String,
        url: String,
    },
    Progress {
        percent: u8,
        message: String,
    },
    Consent(String),
    Error(String),
    Done,
}
impl Event {
    pub fn encode(&self) -> String {
        let fields: Vec<String> = match self {
            Self::App {
                scope,
                reference,
                origin,
                name,
                summary,
                installed,
                categories,
                icon,
                description,
                screenshots,
            } => vec![
                "app".into(),
                scope.clone(),
                reference.clone(),
                origin.clone(),
                name.clone(),
                summary.clone(),
                installed.to_string(),
                categories.clone(),
                icon.clone(),
                description.clone(),
                screenshots.clone(),
            ],
            Self::Source { scope, name, url } => {
                vec!["source".into(), scope.clone(), name.clone(), url.clone()]
            }
            Self::Progress { percent, message } => {
                vec!["progress".into(), percent.to_string(), message.clone()]
            }
            Self::Consent(s) => vec!["consent".into(), s.clone()],
            Self::Error(s) => vec!["error".into(), s.clone()],
            Self::Done => vec!["done".into()],
        };
        format!(
            "v1\t{}\n",
            fields
                .iter()
                .map(|s| hex(s.as_bytes()))
                .collect::<Vec<_>>()
                .join("\t")
        )
    }
    pub fn decode(line: &str) -> Option<Self> {
        if line.len() > MAX_LINE {
            return None;
        }
        let mut fields = line.trim_end_matches('\n').split('\t');
        if fields.next()? != "v1" {
            return None;
        }
        let f: Vec<String> = fields.map(unhex).collect::<Option<_>>()?;
        match f.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            [
                "app",
                scope,
                reference,
                origin,
                name,
                summary,
                installed,
                categories,
                icon,
                description,
                screenshots,
            ] if valid_scope(scope)
                && valid_ref(reference)
                && matches!(*installed, "true" | "false") =>
            {
                Some(Self::App {
                    scope: scope.to_string(),
                    reference: reference.to_string(),
                    origin: origin.to_string(),
                    name: name.to_string(),
                    summary: summary.to_string(),
                    installed: *installed == "true",
                    categories: categories.to_string(),
                    icon: icon.to_string(),
                    description: description.to_string(),
                    screenshots: screenshots.to_string(),
                })
            }
            ["source", scope, name, url] if valid_scope(scope) && valid_name(name) => {
                Some(Self::Source {
                    scope: scope.to_string(),
                    name: name.to_string(),
                    url: url.to_string(),
                })
            }
            ["progress", percent, message] => Some(Self::Progress {
                percent: percent.parse::<u8>().ok()?.min(100),
                message: message.to_string(),
            }),
            ["consent", s] => Some(Self::Consent(s.to_string())),
            ["error", s] => Some(Self::Error(s.to_string())),
            ["done"] => Some(Self::Done),
            _ => None,
        }
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = s
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| Some((p[0] as char).to_digit(16)? as u8 * 16 + (p[1] as char).to_digit(16)? as u8))
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}
pub fn read_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::other("truncated worker message"))
            };
        }
        let n = buf
            .iter()
            .position(|b| *b == b'\n')
            .map_or(buf.len(), |n| n + 1);
        if line.len() + n > MAX_LINE {
            return Err(io::Error::other("worker message too large"));
        }
        let done = buf[n - 1] == b'\n';
        line.extend_from_slice(&buf[..n]);
        reader.consume(n);
        if done {
            return String::from_utf8(line).map(Some).map_err(io::Error::other);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_matches_words_across_name_and_identity() {
        assert!(matches_query(
            "Text Editor org.gnome.TextEditor",
            "GNOME Text Editor"
        ));
        assert!(!matches_query(
            "Text Editor org.gnome.TextEditor",
            "video editor"
        ));
    }
    #[test]
    fn catalog_details_roundtrip() {
        let e = Event::App {
            scope: "user".into(),
            reference: "app/org.example.Editor/aarch64/stable".into(),
            origin: "flathub".into(),
            name: "Editor".into(),
            summary: "Notes".into(),
            installed: false,
            categories: "Utility\nTextEditor".into(),
            icon: "/tmp/editor.png".into(),
            description: "Write ☃\nnotes".into(),
            screenshots: "https://example.test/a.png".into(),
        };
        assert_eq!(Event::decode(&e.encode()), Some(e));
    }
    #[test]
    fn hostile_identity_rejected() {
        for s in [
            "app/x/a/b",
            "app/org.example.App/a/../x",
            "app/org.example.App/a/-bad",
            "app/org.example.App/a/b\n",
        ] {
            assert!(!valid_ref(s));
        }
        assert!(valid_ref("app/org.gnome.TextEditor/aarch64/stable"));
    }
    #[test]
    fn messages_roundtrip() {
        for e in [
            Event::Consent("Origin\nwith tabs\tand ☃".into()),
            Event::Done,
            Event::Progress {
                percent: 50,
                message: "Downloading".into(),
            },
        ] {
            assert_eq!(Event::decode(&e.encode()), Some(e));
        }
    }
    #[test]
    fn bounded_and_complete() {
        assert!(read_line(&mut &b"v1"[..]).is_err());
        assert!(read_line(&mut vec![b'a'; MAX_LINE + 1].as_slice()).is_err());
        assert_eq!(read_line(&mut &b"v1\n"[..]).unwrap(), Some("v1\n".into()));
        assert!(Event::decode("v2\t646f6e65\n").is_none());
    }
}
