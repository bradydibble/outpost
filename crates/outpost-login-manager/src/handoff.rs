//! Bounded, branding-only frame transfer between separately owned login sessions.
use std::{
    fs::{self, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

pub const IMAGE: &str = "/run/outpost/login-handoff.png";
pub const SOURCE_NAME: &str = "outpost-login-brand.png";
pub const READY_NAME: &str = "outpost-login-ready";
pub const TOKEN_ENV: &str = "OUTPOST_LOGIN_HANDOFF";
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// The initial frame keeps the original path for static-logo compatibility.
pub fn frame_path(base: &Path, index: usize) -> std::path::PathBuf {
    if index == 0 {
        base.to_path_buf()
    } else {
        base.with_extension(format!("{index}.png"))
    }
}

/// Crossfade consecutive branding frames continuously while startup is pending.
pub fn animation_frame(seconds: f64, count: usize) -> (usize, usize, f32) {
    if count <= 1 {
        return (0, 0, 0.0);
    }
    let phase = seconds.max(0.0) / 0.5;
    let current = phase.floor() as usize % count;
    let mix = phase.fract() as f32;
    (
        current,
        (current + 1) % count,
        mix * mix * (3.0 - 2.0 * mix),
    )
}

pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 33
        || bytes.len() as u64 > MAX_BYTES
        || &bytes[..8] != b"\x89PNG\r\n\x1a\n"
        || &bytes[12..16] != b"IHDR"
    {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (w > 0 && h > 0 && w <= 8192 && h <= 8192 && u64::from(w) * u64::from(h) <= 33_554_432)
        .then_some((w, h))
}

pub fn read_image(path: &Path, owner: u32) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != owner || meta.len() > MAX_BYTES {
        return Err(io::Error::other(
            "invalid branding frame owner, type or length",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    dimensions(&bytes).ok_or_else(|| io::Error::other("invalid branding frame dimensions"))?;
    Ok(bytes)
}

pub fn is_ready(path: &Path, token: &str) -> bool {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()
        .filter(|file| file.metadata().is_ok_and(|m| m.is_file()))
        .and_then(|file| {
            let mut value = String::new();
            file.take(128).read_to_string(&mut value).ok()?;
            Some(value)
        })
        .is_some_and(|value| !token.is_empty() && value == token)
}

pub fn publish_frame(bytes: &[u8], index: usize) -> io::Result<()> {
    let destination = frame_path(Path::new(IMAGE), index);
    let temporary = destination.with_extension("new");
    fs::write(&temporary, bytes)?;
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o644))?;
    fs::rename(temporary, destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branding_animation_wraps_without_a_deadline() {
        for seconds in [0.0, 2.0, 20.0, 200.0] {
            assert_eq!(animation_frame(seconds, 4), (0, 1, 0.0));
            assert_eq!(animation_frame(seconds + 0.25, 4), (0, 1, 0.5));
            assert_eq!(animation_frame(seconds + 1.75, 4), (3, 0, 0.5));
        }
        assert_eq!(animation_frame(100.0, 1), (0, 0, 0.0));
    }

    #[test]
    fn bounded_frame_dimensions() {
        let mut bytes = vec![0; 33];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes[12..16].copy_from_slice(b"IHDR");
        for (w, h, valid) in [
            (3840u32, 2160u32, true),
            (7680, 4320, true),
            (8192, 8192, false),
            (0, 1, false),
            (9000, 1, false),
        ] {
            bytes[16..20].copy_from_slice(&w.to_be_bytes());
            bytes[20..24].copy_from_slice(&h.to_be_bytes());
            assert_eq!(dimensions(&bytes).is_some(), valid);
        }
        assert_eq!(dimensions(b"bad"), None);
    }
    #[test]
    fn frame_rejects_symlinks_wrong_owner_and_oversized_files() {
        let path = std::env::temp_dir().join(format!("outpost-brand-{}", std::process::id()));
        let mut bytes = vec![0; 33];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&800u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&600u32.to_be_bytes());
        fs::write(&path, &bytes).unwrap();
        let owner = fs::metadata(&path).unwrap().uid();
        assert_eq!(read_image(&path, owner).unwrap(), bytes);
        assert!(read_image(&path, owner.wrapping_add(1)).is_err());
        let link = path.with_extension("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(read_image(&link, owner).is_err());
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(read_image(&path, owner).is_err());
        fs::remove_file(link).unwrap();
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn readiness_requires_current_token_and_regular_file() {
        let path = std::env::temp_dir().join(format!("outpost-ready-{}", std::process::id()));
        fs::write(&path, "previous").unwrap();
        assert!(!is_ready(&path, "current"));
        fs::write(&path, "current").unwrap();
        assert!(is_ready(&path, "current"));
        let link = path.with_extension("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(!is_ready(&link, "current"));
        fs::remove_file(link).unwrap();
        fs::remove_file(path).unwrap();
    }
}
