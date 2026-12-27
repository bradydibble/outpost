//! DRM routing is restricted to devices owned by the compositor's seat.
use super::*;

#[derive(Default)]
pub(super) struct Preferences {
    card: Option<PathBuf>,
    pub outputs: Vec<(String, bool)>,
}

impl Preferences {
    pub fn load() -> io::Result<Self> {
        match fs::read_to_string("/etc/outpost/displays.conf") {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    fn parse(text: &str) -> io::Result<Self> {
        let mut settings = Self::default();
        for (index, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default();
            let fields: Vec<_> = line.split_whitespace().collect();
            match fields.as_slice() {
                [] => (),
                ["card", path]
                    if settings.card.is_none() && Path::new(path).starts_with("/dev/dri") =>
                {
                    settings.card = Some(path.into())
                }
                ["output", name, rotation @ ("normal" | "90")]
                    if !settings.outputs.iter().any(|(n, _)| n == name) =>
                {
                    settings.outputs.push((name.to_string(), *rotation == "90"))
                }
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("invalid displays.conf line {}", index + 1),
                    ));
                }
            }
        }
        Ok(settings)
    }
}

fn rank(cards: &mut [PathBuf], primary: Option<&Path>, root: &Path) {
    // Prefer physically connected displays over firmware boot order. Sysfs is
    // only a hint: the DRM probe below remains authoritative.
    let entries: Vec<_> = fs::read_dir(root).into_iter().flatten().flatten().collect();
    cards.sort_by_cached_key(|path| {
        let prefix = format!(
            "{}-",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        let connected = entries.iter().any(|entry| {
            entry.file_name().to_string_lossy().starts_with(&prefix)
                && fs::read_to_string(entry.path().join("status"))
                    .is_ok_and(|s| s.trim() == "connected")
        });
        (!connected, Some(path.as_path()) != primary, path.clone())
    });
}

pub(super) fn candidates(
    session: &LibSeatSession,
    prefs: &Preferences,
) -> io::Result<Vec<PathBuf>> {
    let mut cards = smithay::backend::udev::all_gpus(session.seat())?;
    if let Some(path) = &prefs.card {
        let pinned = fs::canonicalize(path)?;
        cards.retain(|p| *p == pinned);
        if cards.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "configured card is not on this seat",
            ));
        }
    } else {
        rank(
            &mut cards,
            primary_gpu(session.seat()).ok().flatten().as_deref(),
            Path::new("/sys/class/drm"),
        );
    }
    Ok(cards)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connected_gpu_beats_boot_and_card_numbers() {
        let dir = env::temp_dir().join(format!("outpost-rank-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let connected = dir.join("card10-DP-1");
        fs::create_dir(&connected).unwrap();
        fs::write(connected.join("status"), "connected\n").unwrap();
        let mut cards = ["card1".into(), "card10".into(), "card0".into()];
        rank(&mut cards, Some(Path::new("card1")), &dir);
        assert_eq!(
            cards.map(|c| c.into_os_string()),
            ["card10", "card1", "card0"]
        );
        fs::remove_file(connected.join("status")).unwrap();
        fs::remove_dir(connected).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn ordered_outputs_and_unambiguous_pinning() {
        let prefs=Preferences::parse("card /dev/dri/by-path/pci-0000:84:00.0-card\noutput HDMI-A-3 normal\noutput DP-3 90 # portrait").unwrap();
        assert_eq!(
            prefs.outputs,
            vec![("HDMI-A-3".into(), false), ("DP-3".into(), true)]
        );
        for bad in [
            "card /etc/passwd",
            "output DP-1 sideways",
            "output DP-1 normal\noutput DP-1 90",
            "card /dev/dri/card1\ncard /dev/dri/card2",
        ] {
            assert!(Preferences::parse(bad).is_err());
        }
    }
}
