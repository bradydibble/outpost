//! DRM routing is restricted to devices owned by the compositor's seat.
use super::*;

#[derive(Default)]
pub(super) struct Preferences {
    card: Option<PathBuf>,
    legacy_scale: Option<u16>,
    reverse: std::collections::BTreeSet<String>,
    zoom: std::collections::BTreeMap<String, u16>,
    refresh: std::collections::BTreeMap<String, u32>,
    pub outputs: Vec<(String, bool)>,
}

impl Preferences {
    pub fn load(legacy_scale: Option<u16>) -> io::Result<Self> {
        let mut result = match fs::read_to_string("/etc/outpost/displays.conf") {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }?;
        result.legacy_scale = legacy_scale;
        Ok(result)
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
                ["refresh", name, value] if !settings.refresh.contains_key(*name) => {
                    let hz = value
                        .parse::<u32>()
                        .ok()
                        .filter(|v| (1..=1000).contains(v))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("invalid refresh on displays.conf line {}", index + 1),
                            )
                        })?;
                    settings.refresh.insert(name.to_string(), hz);
                }
                ["zoom", name, value] if !settings.zoom.contains_key(*name) => {
                    let percent = value
                        .parse::<u16>()
                        .ok()
                        .filter(|v| (100..=300).contains(v))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("invalid zoom on displays.conf line {}", index + 1),
                            )
                        })?;
                    settings.zoom.insert(name.to_string(), percent);
                }
                ["output", name, rotation @ ("normal" | "90" | "270")]
                    if !settings.outputs.iter().any(|(n, _)| n == name) =>
                {
                    if *rotation == "270" {
                        settings.reverse.insert(name.to_string());
                    }
                    settings
                        .outputs
                        .push((name.to_string(), *rotation != "normal"))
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

/// The sizes that a monitor gets without and with a saved arrangement.
#[cfg(test)]
pub(super) fn sizes(width: u16, height: u16, zoom: u16) -> [Size<i32, Physical>; 2] {
    let prefs = Preferences::parse(&format!("zoom A {zoom}")).unwrap();
    let saved = format!("A,{width},{height},60,0,{zoom},0,0");
    let saved = [outpost_platform::monitors::Screen::parse(&saved).unwrap()];
    [None, Some(&saved[..])].map(|saved| {
        let modes = [(width, height, false)];
        let (size, tiles) = arrange(&["A"], &modes, &prefs, saved, saved).unwrap();
        assert_eq!(size, tiles[0].area.size);
        size
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rounded_monitor_never_reaches_into_its_neighbor() {
        // 1920x1200 at 175% is 1097.14 x 685.71, 3440x1440 is 1965.71 x 822.86.
        let prefs = Preferences::parse("zoom A 175\nzoom B 175").unwrap();
        for (mode, place, first, second) in [
            ((1920, 1200), (1097, 0), (1097, 686), (1097, 686)),
            ((1920, 1200), (0, 685), (1097, 685), (1097, 686)),
            ((3440, 1440), (1965, 0), (1965, 823), (1966, 823)),
            ((3440, 1440), (0, 822), (1966, 822), (1966, 823)),
        ] {
            let screens = [("A", (0, 0)), ("B", place)].map(|(name, (x, y))| {
                let saved = format!("{name},{},{},60,0,175,{x},{y}", mode.0, mode.1);
                outpost_platform::monitors::Screen::parse(&saved).unwrap()
            });
            let modes = [(mode.0, mode.1, false); 2];
            // Without a saved arrangement the monitors stand in a row.
            for saved in [Some(&screens[..]), None] {
                if saved.is_none() && place.1 > 0 {
                    continue;
                }
                let (_, tiles) = arrange(&["A", "B"], &modes, &prefs, saved, None).unwrap();
                assert_eq!(tiles[0].area.size, first.into());
                assert_eq!(tiles[1].area.size, second.into());
                assert_eq!(tiles[1].area.loc, place.into());
                assert!(!tiles[0].area.overlaps(tiles[1].area));
            }
        }
    }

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
    fn opposite_portrait_and_zoom_preserve_native_scanout() {
        let prefs = Preferences::parse("output DP-3 270\nzoom DP-1 150").unwrap();
        assert!(Preferences::parse("zoom DP-1 0").is_err());
        let (_, mut tiles) = layout(&[(3, 2, true), (3840, 2160, true)]).unwrap();
        tiles[0].configure("DP-3", &prefs, 0);
        tiles[1].configure("DP-1", &prefs, 2);
        assert_eq!(tiles[1].area.size, (1440, 2560).into());
        assert_eq!(tiles[1].extent(), (3840, 2160).into());
        assert_eq!(tiles[0].transform(), Transform::_270);
        let mut dst = [0; 24];
        let src: Vec<_> = (1..=6).flat_map(|n| [n; 4]).collect();
        tiles[0].copy(&src, 8, &mut dst, 12, &[tiles[0].area]);
        assert_eq!(
            dst.chunks(4).map(|c| c[0]).collect::<Vec<_>>(),
            vec![2, 4, 6, 1, 3, 5]
        );
    }
    #[test]
    fn refresh_is_connector_specific_and_validated() {
        let prefs = Preferences::parse("output DP-1 90\nrefresh DP-1 30").unwrap();
        assert_eq!(prefs.refresh.get("DP-1"), Some(&30));
        assert_eq!(prefs.refresh.get("DP-2"), None);
        for bad in [
            "refresh DP-1 0",
            "refresh DP-1 60Hz",
            "refresh DP-1 30\nrefresh DP-1 60",
        ] {
            assert!(Preferences::parse(bad).is_err());
        }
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

type DisplayResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Preserve active routes when possible, but move a flexible connector if
// another monitor needs its only compatible display controller.
fn assign<T: Copy + Eq>(routes: &[Vec<T>], active: impl Fn(usize) -> bool) -> Option<Vec<T>> {
    fn route<T: Copy + Eq>(
        i: usize,
        routes: &[Vec<T>],
        assigned: &mut [Option<T>],
        visited: &mut Vec<T>,
    ) -> bool {
        // A newly connected head should use a spare CRTC before displacing
        // another panel from its active route.
        if let Some(&free) = routes[i]
            .iter()
            .find(|&&c| !visited.contains(&c) && !assigned.contains(&Some(c)))
        {
            assigned[i] = Some(free);
            return true;
        }
        for &candidate in &routes[i] {
            if visited.contains(&candidate) {
                continue;
            }
            visited.push(candidate);
            if let Some(other) = assigned.iter().position(|x| *x == Some(candidate))
                && !route(other, routes, assigned, visited)
            {
                continue;
            }
            assigned[i] = Some(candidate);
            return true;
        }
        false
    }
    // A later augmenting path must not displace a working controller if
    // the new outputs can be routed entirely through spare controllers.
    let mut order: Vec<_> = (0..routes.len()).collect();
    order.sort_by_key(|&i| !active(i));
    let solve = |choices: &[Vec<T>]| {
        let mut assigned = vec![None; choices.len()];
        for &i in &order {
            if !route(i, choices, &mut assigned, &mut Vec::new()) {
                return None;
            }
        }
        assigned.into_iter().collect()
    };
    let pinned: Vec<_> = routes
        .iter()
        .enumerate()
        .map(|(i, options)| {
            if active(i) {
                options.iter().take(1).copied().collect()
            } else {
                options.clone()
            }
        })
        .collect();
    solve(&pinned).or_else(|| solve(routes))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tile {
    pub area: Rectangle<i32, Physical>,
    pub rotated: bool,
    reverse: bool,
    pub(super) zoom: u16,
    width: i32,
    height: i32,
}

// Top-aligned native pixels. Only the final scanout rotates.
pub(super) fn layout(modes: &[(u16, u16, bool)]) -> io::Result<(Size<i32, Physical>, Vec<Tile>)> {
    let height = modes
        .iter()
        .map(|&(w, h, r)| i32::from(if r { w } else { h }))
        .max()
        .unwrap_or(0);
    let mut left = 0;
    let mut tiles = Vec::new();
    if height == 0 {
        return Err(io::Error::other("no connected DRM output"));
    }
    for &(w, h, rotated) in modes {
        let (width, h) = (i32::from(w), i32::from(h));
        let (across, down) = if rotated { (h, width) } else { (width, h) };
        let span = across;
        if down <= 0
            || span <= 0
            || span > 16384 - left
            || (left + span) as i64 * height as i64 > 33554432
        {
            return Err(io::Error::other("unsupported desktop size"));
        }
        tiles.push(Tile {
            area: Rectangle::new((left, 0).into(), (span, down).into()),
            rotated,
            reverse: false,
            zoom: 100,
            width,
            height: h,
        });
        left += span;
    }
    Ok(((left, height).into(), tiles))
}

/// The place and size of each monitor: a saved arrangement of all of them, or a
/// row with the scales that are saved for some.
fn arrange(
    names: &[&str],
    modes: &[(u16, u16, bool)],
    prefs: &Preferences,
    arrangement: Option<&[outpost_platform::monitors::Screen]>,
    saved: Option<&[outpost_platform::monitors::Screen]>,
) -> io::Result<(Size<i32, Physical>, Vec<Tile>)> {
    let mut tiles: Vec<_> = if let Some(screens) = arrangement {
        screens.iter().map(Tile::saved).collect()
    } else {
        let (_, mut tiles) = layout(modes)?;
        let mut left = 0;
        for (tile, &name) in tiles.iter_mut().zip(names) {
            tile.configure(name, prefs, left);
            if let Some(s) = saved.and_then(|screens| screens.iter().find(|s| s.name == *name)) {
                tile.zoom = s.zoom;
                tile.reverse = matches!(s.rotation, 180 | 270);
                let Size { w, h, .. } = tile.native();
                tile.area.size = (
                    (w * 100 / i32::from(tile.zoom)).max(1),
                    (h * 100 / i32::from(tile.zoom)).max(1),
                )
                    .into();
            }
            left += tile.area.size.w;
        }
        tiles
    };
    round_sizes(&mut tiles);
    let mut size: Size<i32, Physical> = (0, 0).into();
    for tile in &tiles {
        size.w = size.w.max(tile.area.loc.x + tile.area.size.w);
        size.h = size.h.max(tile.area.loc.y + tile.area.size.h);
    }
    Ok((size, tiles))
}

/// Programs are told the size of a monitor as xdg-output rounds it. Arrangements
/// use sizes that are cut off, so a monitor only grows where no other one begins.
fn round_sizes(tiles: &mut [Tile]) {
    for i in 0..tiles.len() {
        let tile = tiles[i];
        let rounded = logical_output_size(tile.native(), tile.zoom);
        for size in [
            (rounded.w, tile.area.size.h),
            (tile.area.size.w, rounded.h),
            (rounded.w, rounded.h),
        ] {
            let area = Rectangle::new(tile.area.loc, size.into());
            let taken = |(n, other): (usize, &Tile)| n != i && other.area.overlaps(area);
            if !tiles.iter().enumerate().any(taken) {
                tiles[i].area = area;
            }
        }
    }
}

impl Tile {
    fn saved(s: &outpost_platform::monitors::Screen) -> Self {
        Self {
            area: Rectangle::new((s.x, s.y).into(), s.extent().into()),
            rotated: matches!(s.rotation, 90 | 270),
            reverse: matches!(s.rotation, 180 | 270),
            zoom: s.zoom,
            width: s.mode.0.into(),
            height: s.mode.1.into(),
        }
    }
    /// The pixels of the monitor as it is turned.
    fn native(self) -> Size<i32, Physical> {
        if self.rotated {
            (self.height, self.width).into()
        } else {
            (self.width, self.height).into()
        }
    }
    #[cfg(test)]
    pub fn opposite_portrait(mut self) -> Self {
        assert!(self.rotated);
        self.reverse = !self.reverse;
        self
    }
    pub fn extent(self) -> Size<i32, Physical> {
        (self.width, self.height).into()
    }
    pub fn transform(self) -> Transform {
        if self.reverse && !self.rotated {
            Transform::_180
        } else if self.reverse {
            Transform::_270
        } else if self.rotated {
            Transform::_90
        } else {
            Transform::Normal
        }
    }
    fn configure(&mut self, name: &str, prefs: &Preferences, left: i32) {
        self.reverse = prefs.reverse.contains(name);
        let saved = prefs.zoom.get(name).copied();
        self.zoom = if let Some(legacy) = prefs.legacy_scale {
            ((u32::from(saved.unwrap_or(100)) * u32::from(legacy) + 50) / 100).clamp(100, 750)
                as u16
        } else {
            saved.unwrap_or_else(|| automatic_zoom_for_resolution(self.width, self.height))
        };
        let scaled = |n: i32| (n * 100 / i32::from(self.zoom)).max(1);
        self.area.loc.x = left;
        self.area.size = (scaled(self.area.size.w), scaled(self.area.size.h)).into();
    }

    fn copy(
        self,
        src: &[u8],
        pitch: usize,
        dst: &mut [u8],
        stride: usize,
        damage: &[Rectangle<i32, Physical>],
    ) {
        let area = self.area;
        let (w, h) = (self.width, self.height);
        let (across, down) = if self.rotated { (h, w) } else { (w, h) };
        let ceil = |x: i32, n: i32, d: i32| (x * n + d - 1) / d;
        for rect in damage.iter().filter_map(|r| r.intersection(area)) {
            let x = rect.loc.x - area.loc.x;
            let y = rect.loc.y - area.loc.y;
            let u = ceil(x, across, area.size.w)..ceil(x + rect.size.w, across, area.size.w);
            let v = ceil(y, down, area.size.h)..ceil(y + rect.size.h, down, area.size.h);
            if self.rotated {
                for row in u {
                    let sx = area.loc.x + row * area.size.w / across;
                    for col in w - v.end..w - v.start {
                        let sy = area.loc.y + (w - 1 - col) * area.size.h / down;
                        let a = sy as usize * pitch + sx as usize * 4;
                        let (dx, dy) = if self.reverse {
                            (w - 1 - col, h - 1 - row)
                        } else {
                            (col, row)
                        };
                        let b = dy as usize * stride + dx as usize * 4;
                        dst[b..b + 4].copy_from_slice(&src[a..a + 4]);
                    }
                }
            } else {
                for row in v {
                    let start = (area.loc.y + row * area.size.h / down) as usize * pitch
                        + area.loc.x as usize * 4;
                    let offset = (if self.reverse { h - 1 - row } else { row }) as usize * stride;
                    if across == area.size.w && !self.reverse {
                        let a = u.start as usize * 4;
                        let b = u.end as usize * 4;
                        dst[offset + a..offset + b].copy_from_slice(&src[start + a..start + b]);
                    } else {
                        for col in u.clone() {
                            let a = start + (col * area.size.w / across) as usize * 4;
                            let b = offset
                                + (if self.reverse { w - 1 - col } else { col }) as usize * 4;
                            dst[b..b + 4].copy_from_slice(&src[a..a + 4]);
                        }
                    }
                }
            }
        }
    }
}

pub(super) struct Head {
    pub crtc: crtc::Handle,
    pub connector: connector::Handle,
    pub mode: control::Mode,
    pub scanouts: [ScanoutBuffer; 2],
    link_status: Option<control::property::Handle>,
    link_retry: Option<RejectedLayout<()>>,
    pub tile: Tile,
    pub name: String,
}

fn link_status_property(
    device: &drm::DrmDevice,
    connector: connector::Handle,
) -> Option<control::property::Handle> {
    let props = device.get_properties(connector).ok()?;
    props.as_props_and_values().0.iter().copied().find(|h| {
        device
            .get_property(*h)
            .is_ok_and(|p| p.name().to_bytes() == b"link-status")
    })
}

#[derive(Debug, PartialEq)]
enum LinkAction {
    Idle,
    Drain,
    Retry,
    Revert,
}

fn link_action(
    retry: &mut Option<RejectedLayout<()>>,
    bad: Option<bool>,
    now: Instant,
    testing: bool,
    pending: bool,
) -> LinkAction {
    if testing && bad == Some(true) {
        return LinkAction::Revert;
    }
    // SETCRTC may briefly report GOOD even if training subsequently fails.
    if retry.as_ref().is_some_and(|r| r.waiting(&(), now)) {
        return LinkAction::Idle;
    }
    match bad {
        None => LinkAction::Idle,
        Some(false) => {
            *retry = None;
            LinkAction::Idle
        }
        Some(true) if pending => LinkAction::Drain,
        Some(true) => {
            *retry = Some(RejectedLayout::record(retry.take(), (), now, false));
            LinkAction::Retry
        }
    }
}

impl Head {
    pub(super) fn link_bad(&self, device: &drm::DrmDevice) -> Option<bool> {
        let property = self.link_status?;
        let props = device.get_properties(self.connector).ok()?;
        let (handles, values) = props.as_props_and_values();
        match *values.get(handles.iter().position(|h| *h == property)?)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub fn direct(&self) -> bool {
        !self.tile.rotated && !self.tile.reverse && self.tile.zoom == 100
    }

    pub fn present(
        &self,
        device: &drm::DrmDevice,
        index: usize,
        gpu: Option<control::framebuffer::Handle>,
    ) -> io::Result<()> {
        device.set_crtc(
            self.crtc,
            Some(gpu.unwrap_or(self.scanouts[index].framebuffer)),
            (0, 0),
            &[self.connector],
            Some(self.mode),
        )
    }
    pub fn upload(
        &mut self,
        device: &drm::DrmDevice,
        index: usize,
        src: &[u8],
        pitch: usize,
        damage: &[Rectangle<i32, Physical>],
    ) -> io::Result<()> {
        let scanout = &mut self.scanouts[index];
        let stride = scanout.buffer.pitch() as usize;
        let mut mapping = device.map_dumb_buffer(&mut scanout.buffer)?;
        if !self.tile.rotated
            && !self.tile.reverse
            && self.tile.zoom == 100
            && self.tile.area.loc.y == 0
            && self.tile.area.loc.x == 0
            && self.tile.width == self.tile.area.size.w
            && self.tile.height == self.tile.area.size.h
            && stride == pitch
        {
            copy_scanout_damage(src, mapping.as_mut(), pitch, self.tile.area.size, damage);
        } else {
            self.tile.copy(src, pitch, mapping.as_mut(), stride, damage);
        }
        Ok(())
    }
}

type Route = (String, connector::Handle, control::Mode, crtc::Handle, Tile);
// Keep polling for actual topology changes. A failed modeset can itself
// produce a udev event, which must not immediately restart the same attempt.
pub(super) struct RejectedLayout<T = Vec<Route>> {
    routes: T,
    retry_at: Instant,
    delay: Duration,
}
impl<T: PartialEq> RejectedLayout<T> {
    fn record(previous: Option<Self>, routes: T, now: Instant, recovering: bool) -> Self {
        let delay = if recovering {
            Duration::from_secs(1)
        } else {
            previous
                .filter(|old| old.routes == routes)
                .map_or(Duration::from_secs(4), |old| {
                    (old.delay * 2).clamp(Duration::from_secs(4), Duration::from_secs(60))
                })
        };
        Self {
            routes,
            retry_at: now + delay,
            delay,
        }
    }
    fn waiting(&self, routes: &T, now: Instant) -> bool {
        self.routes == *routes && now < self.retry_at
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    DisableOld(usize),
    Enable(usize),
    DisableNew(usize),
    Restore(usize),
}

// Route pairs are (CRTC, connector). Keep the logical monitor order separate
// from the order of hardware operations. Only undo successful operations.
fn apply_routes<C: Eq, K: Eq>(
    old: &[(C, K)],
    new: &[(C, K)],
    mut change: impl FnMut(Change) -> io::Result<()>,
) -> Result<(), (io::Error, bool)> {
    let mut rollback_failed = false;
    let mut disabled = Vec::new();
    let mut enabled = Vec::new();
    let mut order: Vec<_> = (0..new.len()).collect();
    order.sort_by_key(|&i| old.contains(&new[i]));
    let result = (|| {
        for (i, route) in old.iter().enumerate() {
            if !new.contains(route) {
                change(Change::DisableOld(i))?;
                disabled.push(i);
            }
        }
        for i in order {
            change(Change::Enable(i))?;
            enabled.push(i);
        }
        Ok(())
    })();
    if result.is_err() {
        for &i in enabled.iter().rev() {
            if !old.contains(&new[i])
                && let Err(error) = change(Change::DisableNew(i))
            {
                rollback_failed = true;
                tracing::warn!(%error,"could not release new display during rollback");
            }
        }
        for (i, route) in old.iter().enumerate() {
            if (disabled.contains(&i) || enabled.iter().any(|&j| new[j] == *route))
                && let Err(error) = change(Change::Restore(i))
            {
                rollback_failed = true;
                tracing::warn!(%error,"old output unavailable during rollback");
            }
        }
    }
    result.map_err(|e| (e, rollback_failed))
}

type OutputLayout = (Size<i32, Physical>, Vec<Route>);
fn probe(
    device: &drm::DrmDevice,
    prefs: &Preferences,
    force: bool,
    custom: Option<&[outpost_platform::monitors::Screen]>,
    strict: bool,
) -> DisplayResult<Option<OutputLayout>> {
    let resources = device.resource_handles()?;
    let mut outputs = Vec::new();
    for handle in resources.connectors() {
        let c = device.get_connector(*handle, force)?;
        if c.state() != connector::State::Connected || c.modes().is_empty() {
            continue;
        }
        let name = c.to_string();
        let (order, rotate) = match prefs.outputs.iter().enumerate().find(|(_, p)| p.0 == name) {
            Some((i, p)) => (i, p.1),
            None if prefs.outputs.is_empty() => (usize::MAX, false),
            None => continue,
        };
        let mut routes = Vec::new();
        if let Some(active) = c
            .current_encoder()
            .and_then(|h| device.get_encoder(h).ok())
            .and_then(|e| e.crtc())
        {
            routes.push(active)
        }
        let active = !routes.is_empty();
        for encoder in c.encoders() {
            if let Ok(e) = device.get_encoder(*encoder) {
                for crtc in resources.filter_crtcs(e.possible_crtcs()) {
                    if !routes.contains(&crtc) {
                        routes.push(crtc)
                    }
                }
            }
        }
        if routes.is_empty() {
            continue;
        }
        let mode = *c
            .modes()
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
            .unwrap_or(&c.modes()[0]);
        // Keep the preferred resolution even if a replacement panel no longer
        // advertises the requested timing.
        let mode = prefs
            .refresh
            .get(&name)
            .and_then(|hz| {
                c.modes().iter().find(|candidate| {
                    candidate.size() == mode.size() && candidate.vrefresh() == *hz
                })
            })
            .copied()
            .unwrap_or(mode);
        let selected = custom
            .and_then(|screens| screens.iter().find(|s| s.name == name))
            .and_then(|s| {
                c.modes()
                    .iter()
                    .filter(|m| display_settings::mode_key(m) == s.mode)
                    .min_by_key(|m| {
                        (
                            **m != mode,
                            m.flags().contains(control::ModeFlags::INTERLACE),
                            !m.mode_type().contains(ModeTypeFlags::PREFERRED),
                        )
                    })
            })
            .copied();
        outputs.push((
            order,
            name,
            c.handle(),
            mode,
            rotate,
            routes,
            selected,
            active,
        ));
    }
    let matched = custom
        .filter(|screens| screens.len() == outputs.len() && outputs.iter().all(|o| o.6.is_some()));
    if strict && matched.is_none() {
        return Err(io::Error::other(
            "Display list or available modes changed. Refresh and try again.",
        )
        .into());
    }
    if let Some(screens) = matched {
        for output in &mut outputs {
            output.0 = screens.iter().position(|s| s.name == output.1).unwrap();
            output.3 = output.6.unwrap();
            output.4 = matches!(screens[output.0].rotation, 90 | 270);
        }
    }
    if matched.is_none()
        && let Some(screens) = custom
    {
        // A connector arriving or leaving must not discard the other monitors'
        // saved scales and supported modes. Use a connected row as before.
        for output in &mut outputs {
            if let Some((i, s)) = screens.iter().enumerate().find(|(_, s)| s.name == output.1) {
                output.0 = i;
                output.3 = output.6.unwrap_or(output.3);
                output.4 = matches!(s.rotation, 90 | 270);
            }
        }
    }
    outputs.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let routes: Vec<_> = outputs.iter().map(|o| o.5.clone()).collect();
    let crtcs = assign(&routes, |i| outputs[i].7)
        .ok_or_else(|| io::Error::other("no independent CRTCs for selected outputs"))?;
    let modes: Vec<_> = outputs
        .iter()
        .map(|o| {
            let (w, h) = o.3.size();
            (w, h, o.4)
        })
        .collect();
    if modes.is_empty() {
        return Ok(None);
    }
    let names: Vec<_> = outputs.iter().map(|o| o.1.as_str()).collect();
    let (size, tiles) = arrange(&names, &modes, prefs, matched, custom)?;
    let routes = outputs
        .into_iter()
        .zip(crtcs)
        .zip(tiles)
        .map(|(((_, name, connector, mode, _, _, _, _), crtc), tile)| {
            (name, connector, mode, crtc, tile)
        })
        .collect();
    Ok(Some((size, routes)))
}
pub(super) fn configure(
    device: &drm::DrmDevice,
    prefs: &Preferences,
    screens: Option<&[outpost_platform::monitors::Screen]>,
) -> DisplayResult<(Size<i32, Physical>, Vec<Head>)> {
    let (size, routes) = probe(device, prefs, true, screens, false)?
        .ok_or_else(|| io::Error::other("no connected DRM output"))?;
    Ok((size, allocate(device, routes)?))
}
fn allocate(device: &drm::DrmDevice, routes: Vec<Route>) -> DisplayResult<Vec<Head>> {
    let mut heads = Vec::new();
    for (name, connector, mode, crtc, tile) in routes {
        let (w, h) = mode.size();
        tracing::info!(%name,?crtc,?tile,"routing DRM output");
        let scanouts = [
            create_scanout_buffer(device, w, h)?,
            create_scanout_buffer(device, w, h)?,
        ];
        heads.push(Head {
            link_status: link_status_property(device, connector),
            link_retry: None,
            crtc,
            connector,
            mode,
            scanouts,
            tile,
            name,
        });
    }
    Ok(heads)
}

#[cfg(test)]
mod layout_tests {
    #[test]
    fn failed_link_drains_then_retries_with_backoff_even_after_brief_good_status() {
        use LinkAction::*;
        let now = Instant::now();
        let mut r = None;
        assert_eq!(link_action(&mut r, None, now, false, false), Idle);
        assert_eq!(link_action(&mut r, Some(true), now, false, true), Drain);
        assert_eq!(link_action(&mut r, Some(true), now, false, false), Retry);
        assert_eq!(link_action(&mut r, Some(false), now, false, false), Idle);
        assert_eq!(link_action(&mut r, Some(true), now, false, false), Idle);
        assert_eq!(link_action(&mut r, Some(true), now, true, true), Revert);
        let later = now + Duration::from_secs(4);
        assert_eq!(link_action(&mut r, Some(true), later, false, false), Retry);
        assert_eq!(r.as_ref().unwrap().delay, Duration::from_secs(8));
        assert_eq!(
            link_action(
                &mut r,
                Some(false),
                later + Duration::from_secs(8),
                false,
                false
            ),
            Idle
        );
        assert!(r.is_none());
    }

    use super::*;
    #[test]
    fn reconnection_uses_a_free_controller_before_moving_other_heads() {
        assert_eq!(
            assign(&[vec![2, 1, 3], vec![1, 2, 3], vec![1, 2, 3]], |i| i < 2),
            Some(vec![2, 1, 3])
        );
    }
    #[test]
    fn constrained_routes_reassign_and_never_clone() {
        assert_eq!(
            assign(&[vec![1, 2], vec![1], vec![3]], |i| i == 0),
            Some(vec![2, 1, 3])
        );
        assert_eq!(assign(&[vec![1], vec![1]], |_| false), None);
    }
    #[test]
    fn offset_scanout_reads_only_its_own_rows() {
        for rotated in [false, true] {
            let (_, mut tiles) = layout(&[(2, 2, rotated)]).unwrap();
            let t = &mut tiles[0];
            t.area.loc = (1, 1).into();
            let src: Vec<u8> = (0..9).flat_map(|n| [n; 4]).collect();
            for reverse in [false, true] {
                t.reverse = reverse;
                let mut dst = [0; 16];
                t.copy(&src, 12, &mut dst, 8, &[t.area]);
                let expected = match (rotated, reverse) {
                    (false, false) => [4, 5, 7, 8],
                    (false, true) => [8, 7, 5, 4],
                    (true, false) => [7, 4, 8, 5],
                    (true, true) => [5, 8, 4, 7],
                };
                assert_eq!([dst[0], dst[4], dst[8], dst[12]], expected);
            }
        }
    }
    #[test]
    fn landscape_and_two_portraits() {
        let (size, tiles) =
            layout(&[(3440, 1440, false), (2560, 1440, true), (3840, 2160, true)]).unwrap();
        assert_eq!(size, (7040, 3840).into());
        assert_eq!(tiles[1].area.loc.x, 3440);
        assert_eq!(tiles[2].area.loc.x, 4880);
        assert!(layout(&[]).is_err());
    }
    #[test]
    fn rotated_damage_respects_pitch_and_other_outputs() {
        let (size, tiles) = layout(&[(2, 3, false), (3, 2, true)]).unwrap();
        let src: Vec<_> = (0..15u8).flat_map(|x| [x; 4]).collect();
        let mut dst = [255; 32];
        tiles[1].copy(&src, 20, &mut dst, 16, &[Rectangle::from_size(size)]);
        assert_eq!(
            dst.iter().step_by(4).copied().collect::<Vec<_>>(),
            [12, 7, 2, 255, 13, 8, 3, 255]
        );
        tiles[1].copy(
            &[42; 60],
            20,
            &mut dst,
            16,
            &[Rectangle::new((1, 1).into(), (2, 1).into())],
        );
        assert_eq!(
            dst.iter().step_by(4).copied().collect::<Vec<_>>(),
            [12, 42, 2, 255, 13, 8, 3, 255]
        );
    }
}

#[cfg(test)]
#[test]
fn native_damage_matches_full_draw_for_both_orientations() {
    let (size, tiles) = layout(&[(5, 3, false), (7, 5, true), (9, 7, false)]).unwrap();
    let pitch = size.w as usize * 4;
    let pixels: Vec<_> = (0..pitch * size.h as usize).map(|n| n as u8).collect();
    for tile in tiles {
        let stride = tile.width as usize * 4 + 8;
        let mut full = vec![255; stride * tile.height as usize];
        let mut partial = full.clone();
        tile.copy(
            &pixels,
            pitch,
            &mut full,
            stride,
            &[Rectangle::from_size(size)],
        );
        for y in 0..size.h {
            for x in 0..size.w {
                tile.copy(
                    &pixels,
                    pitch,
                    &mut partial,
                    stride,
                    &[Rectangle::new((x, y).into(), (1, 1).into())],
                );
            }
        }
        assert_eq!(partial, full);
    }
}

pub(super) struct Monitor {
    pub output: Output,
    pub(super) global: smithay::reexports::wayland_server::backend::GlobalId,
    pub(super) bounds: CoreRect,
}

impl DirectOutput {
    pub fn geometry(&self) -> Vec<(String, CoreRect)> {
        if self.device.is_none() {
            return vec![("headless".into(), core_rect(self.size))];
        }
        let zoom = (self.scale * 100.).round() as u16;
        // Round shared boundaries once so adjacent monitors stay contiguous.
        let logical = |n| logical_coordinate(n, zoom);
        self.heads
            .iter()
            .map(|h| {
                let r = h.tile.area;
                let left = logical(r.loc.x);
                (
                    h.name.clone(),
                    CoreRect::new(
                        left,
                        logical(r.loc.y),
                        logical(r.loc.x + r.size.w) - left,
                        logical(r.loc.y + r.size.h) - logical(r.loc.y),
                    ),
                )
            })
            .collect()
    }
    pub fn on_primary(&self, mut rect: CoreRect) -> CoreRect {
        let origin = self.primary_point((0., 0.).into());
        rect.x -= origin.x as i32;
        rect.y -= origin.y as i32;
        rect
    }
    pub fn primary_rect(&self) -> CoreRect {
        self.geometry()[0].1
    }
    pub fn primary_point(&self, p: Point<f64, Logical>) -> Point<f64, Logical> {
        let area = self.primary_area();
        let zoom = (self.scale * 100.).round() as u16;
        (
            p.x - f64::from(logical_coordinate(area.loc.x, zoom)),
            p.y - f64::from(logical_coordinate(area.loc.y, zoom)),
        )
            .into()
    }
    pub fn primary_size(&self) -> Size<i32, Physical> {
        logical_output_size(self.primary_area().size, (self.scale * 100.).round() as u16)
    }
}

pub(super) fn publish(
    monitors: &mut Vec<Monitor>,
    desktop: &DirectOutput,
    display: &DisplayHandle,
) {
    if desktop.device.is_none() {
        headless::publish_output(monitors, desktop, display);
        return;
    }
    let mut previous = std::mem::take(monitors);
    for (head, (name, bounds)) in desktop.heads.iter().zip(desktop.geometry()) {
        let mut m = if let Some(index) = previous.iter().position(|m| m.output.name() == name) {
            previous.remove(index)
        } else {
            let output = Output::new(
                name.clone(),
                PhysicalProperties {
                    size: (0, 0).into(),
                    subpixel: Subpixel::Unknown,
                    make: "DRM".into(),
                    model: name,
                },
            );
            let global = output.create_global::<State>(display);
            Monitor {
                output,
                global,
                bounds,
            }
        };
        m.bounds = bounds;
        let (w, h) = head.mode.size();
        let mode = OutputMode {
            size: (i32::from(w), i32::from(h)).into(),
            refresh: head.mode.vrefresh() as i32 * 1000,
        };
        let previous_mode = m.output.current_mode();
        m.output.change_current_state(
            Some(mode),
            Some(head.tile.transform()),
            Some(OutputScale::Fractional(
                desktop.scale * f64::from(head.tile.zoom) / 100.,
            )),
            Some((bounds.x, bounds.y).into()),
        );
        m.output.set_preferred(mode);
        if let Some(old) = previous_mode
            && old != mode
        {
            m.output.delete_mode(old);
        }
        monitors.push(m);
    }
    for removed in previous {
        display.remove_global::<State>(removed.global);
    }
}

pub(super) fn constrain(p: Point<f64, Logical>, monitors: &[Monitor]) -> Point<f64, Logical> {
    monitors
        .iter()
        .map(|m| {
            let r = m.bounds;
            Point::from((
                p.x.clamp(r.x as f64, r.right() as f64 - 0.001),
                p.y.clamp(r.y as f64, r.bottom() as f64 - 0.001),
            ))
        })
        .min_by(|a, b| {
            let distance = |q: &Point<f64, Logical>| (p.x - q.x).powi(2) + (p.y - q.y).powi(2);
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or(p)
}

fn scale_for_area(area: Option<CoreRect>, outputs: impl Iterator<Item = (CoreRect, f64)>) -> f64 {
    outputs
        .filter_map(|(bounds, scale)| area.is_some_and(|r| r.intersects(bounds)).then_some(scale))
        .fold(1., f64::max)
}

/// Every window once with its place. The general list also holds the windows of
/// the native shell, but does not know their place.
fn window_places<S: Clone + PartialEq>(
    windows: impl Iterator<Item = (S, Option<CoreRect>)>,
    shell: &[(S, CoreRect)],
) -> Vec<(S, Option<CoreRect>)> {
    windows
        .filter(|(window, _)| shell.iter().all(|(own, _)| own != window))
        .chain(shell.iter().map(|(own, place)| (own.clone(), Some(*place))))
        .collect()
}

impl State {
    pub(super) fn sync_membership(&self) {
        let update = |surface: &WlSurface, area: Option<CoreRect>| {
            let scale = scale_for_area(
                area,
                self.monitors
                    .iter()
                    .map(|m| (m.bounds, m.output.current_scale().fractional_scale())),
            );
            with_states(surface, |states| {
                fractional_scale::with_fractional_scale(states, |scale_state| {
                    scale_state.set_preferred_scale(scale);
                })
            });
            for m in &self.monitors {
                if area.is_some_and(|r| r.intersects(m.bounds)) {
                    m.output.enter(surface)
                } else {
                    m.output.leave(surface)
                }
            }
        };
        let windows = self.surfaces.iter().filter_map(|record| {
            let ws = self.workspace_models.get(record.workspace)?;
            let bounds = match record.role {
                SurfaceRole::Client(id) => ws.window_geometry(id),
                SurfaceRole::Rail => Some(ws.rail_geometry()),
                SurfaceRole::Empty => Some(ws.work_area()),
                SurfaceRole::Modal(_) => ws.modal().map(|m| m.1),
                SurfaceRole::Pending => None,
            };
            Some((record.surface.clone(), bounds))
        });
        for (surface, bounds) in window_places(windows, &self.native_shell.surfaces()) {
            update(&surface, bounds);
        }
        for popup in &self.popups {
            update(&popup.surface, Some(popup.geometry))
        }
    }
}

impl State {
    pub(super) fn check_connectors(&mut self) {
        let now = Instant::now();
        self.expire_display_trial(now);
        if self.output.device.is_none()
            || !self.output.active()
            || self.idle_runtime.display_asleep
            || now < self.next_probe
        {
            return;
        }
        // Avoid racing old page-flip events. A disconnected head might never
        // complete its last flip, so allow recovery at the normal deadline.
        if self.draining_flips && self.output.flip_deadline.is_some_and(|d| now < d) {
            return;
        }
        self.draining_flips = false;
        self.next_probe = now + Duration::from_secs(2);
        let result = self.refresh_connectors();
        if self.draining_flips {
            self.next_probe = now;
            return;
        }
        self.finish_display_probe(result.as_ref().err().map(ToString::to_string));
        if let Err(error) = result {
            tracing::warn!(%error,"display refresh deferred");
        }
    }

    // A driver can flag a failed link after a successful modeset without
    // changing the advertised mode list. Reapply only the affected head.
    fn recover_bad_links(&mut self, routes: &[Route]) -> DisplayResult<()> {
        let now = Instant::now();
        let testing = self.trial_active();
        let out = &mut self.output;
        // Expired flips already trigger full scanout recovery in the main loop.
        if self.disconnected || self.routes_uncertain || out.flip_deadline.is_some_and(|d| now >= d)
        {
            return Ok(());
        }
        let pending = out.flip_deadline.is_some();
        for (i, h) in out.heads.iter_mut().enumerate() {
            // While another connector is backing off, skip removed outputs.
            if !routes.iter().any(|route| route.1 == h.connector) {
                continue;
            }
            let bad = h.link_bad(out.device.as_ref().ok_or("physical output unavailable")?);
            match link_action(&mut h.link_retry, bad, now, testing, pending) {
                LinkAction::Idle => continue,
                LinkAction::Drain => {
                    self.draining_flips = true;
                    return Ok(());
                }
                LinkAction::Revert => {
                    return Err(io::Error::other(format!(
                        "{} DRM link-status BAD during display trial",
                        h.name
                    ))
                    .into());
                }
                LinkAction::Retry => {
                    let fb = out.gpu.as_ref().map(|g| g.framebuffer(i, out.front));
                    tracing::warn!(connector=%h.name,mode=?h.mode.size(),hz=h.mode.vrefresh(),"DRM link-status BAD, retrying scanout");
                    if let Err(error) = h.present(
                        out.device.as_ref().ok_or("physical output unavailable")?,
                        out.front,
                        fb,
                    ) {
                        tracing::warn!(connector=%h.name,%error,"DRM link recovery failed");
                    }
                }
            }
        }
        Ok(())
    }

    fn refresh_connectors(&mut self) -> DisplayResult<()> {
        let prefs = Preferences::load(self.display_settings.legacy_scale())?;
        let device = self
            .output
            .device
            .as_ref()
            .ok_or("physical output unavailable")?;
        let force = std::mem::take(&mut self.force_probe);
        let layout = probe(
            device,
            &prefs,
            force,
            self.configured_screens(),
            self.trial_active(),
        )?;
        if let Some((_, routes)) = &layout
            && !self.disconnected
            && !self.routes_uncertain
            && routes.len() == self.output.heads.len()
            && routes
                .iter()
                .zip(&self.output.heads)
                .all(|((_, connector, mode, crtc, tile), h)| {
                    h.connector == *connector
                        && h.mode == *mode
                        && h.crtc == *crtc
                        && h.tile.area == tile.area
                        && h.tile.transform() == tile.transform()
                        && h.tile.zoom == tile.zoom
                })
        {
            self.rejected_layout = None;
            self.display_settings.restoring = false;
            return self.recover_bad_links(routes);
        }

        if self.trial_active() || layout.is_none() {
            self.rejected_layout = None;
        } else if let (Some(failed), Some((_, routes))) = (&self.rejected_layout, &layout)
            && failed.waiting(routes, Instant::now())
        {
            self.next_probe = self.next_probe.min(failed.retry_at);
            return self.recover_bad_links(routes);
        }

        // A mixed-refresh GPU can still have one flip outstanding while
        // accepting new frames on other heads. Stop submissions only for a
        // real modeset, then retry once every head drains or times out.
        if self
            .output
            .flip_deadline
            .is_some_and(|d| Instant::now() < d)
        {
            self.draining_flips = true;
            return Ok(());
        }
        let Some((size, routes)) = layout else {
            if !self.disconnected {
                for h in &self.output.heads {
                    let _ = device.set_crtc(h.crtc, None, (0, 0), &[], None);
                }
                self.disconnected = true;
                self.routes_uncertain = false;
                if let Some(gpu) = self.output.gpu.as_mut() {
                    gpu.reset_pending();
                }
                self.output.waiting.clear();
                self.output.flip_pending = false;
                self.output.flip_deadline = None;
                for monitor in self.monitors.drain(..) {
                    for record in &self.surfaces {
                        monitor.output.leave(&record.surface);
                    }
                    for popup in &self.popups {
                        monitor.output.leave(&popup.surface);
                    }
                    self.display_handle.remove_global::<State>(monitor.global);
                }
                tracing::info!("all displays disconnected; retaining session");
            }
            return Ok(());
        };
        if let Err(error) = self.install_layout(size, &routes) {
            if !self.trial_active() {
                let recovering = self.disconnected
                    || self.routes_uncertain
                    || self.display_settings.restoring
                    || transient_output_access_error(error.as_ref());
                let failed = RejectedLayout::record(
                    self.rejected_layout.take(),
                    routes,
                    Instant::now(),
                    recovering,
                );
                self.next_probe = self.next_probe.min(failed.retry_at);
                tracing::warn!(
                    retry_seconds = failed.delay.as_secs(),
                    "deferring identical display configuration"
                );
                self.rejected_layout = Some(failed);
            }
            return Err(error);
        }
        self.rejected_layout = None;
        self.routes_uncertain = false;
        self.display_settings.restoring = false;
        self.reconfigure_monitors().map_err(io::Error::other)?;
        self.pointer_location = constrain(self.pointer_location, &self.monitors);
        self.sync_membership();
        tracing::info!(
            ?size,
            outputs = self.monitors.len(),
            "display topology updated"
        );
        Ok(())
    }

    // Only errors before publishing the new output are eligible for retry.
    fn install_layout(&mut self, size: Size<i32, Physical>, routes: &[Route]) -> DisplayResult<()> {
        let device = self
            .output
            .device
            .as_ref()
            .ok_or("physical output unavailable")?;
        // Allocate all size-dependent resources before changing any CRTC.
        let heads = allocate(device, routes.to_vec())?;
        let workspace_buffers = (0..self.workspace_models.len())
            .map(|index| {
                create_workspace_buffers(
                    size,
                    index,
                    self.preferences
                        .workspace_backgrounds
                        .get(index)
                        .map(String::as_str)
                        .unwrap_or("default"),
                    self.greeter_mode,
                )
            })
            .collect::<DisplayResult<Vec<_>>>()?;
        let wallpaper = create_overview_wallpaper(size, &self.preferences.overview_background)?;
        let transition = create_session_transition_overlay(size)?;
        let logical = logical_output_size(size, 100);
        let chrome = create_overview_chrome(
            size,
            logical_output_size(heads[0].tile.area.size, 100),
            self.output.scale,
            &wallpaper,
            heads[0].tile.area.loc,
            self.output.overview_chrome_state.clone(),
        )?;
        let gpu = DesktopGpu::new(device, size, &heads)
            .map_err(|e| tracing::info!(%e,"CPU fallback after hotplug"))
            .ok();
        let canvas = std::array::from_fn(|_| vec![0; size.w as usize * size.h as usize * 4]);
        let old = &self.output;
        let routes_of = |heads: &[Head]| {
            heads
                .iter()
                .map(|h| (h.crtc, h.connector))
                .collect::<Vec<_>>()
        };
        let previous = if self.disconnected {
            Vec::new()
        } else {
            routes_of(&old.heads)
        };
        let result = apply_routes(&previous, &routes_of(&heads), |change| match change {
            Change::DisableOld(i) => device.set_crtc(old.heads[i].crtc, None, (0, 0), &[], None),
            Change::DisableNew(i) => device.set_crtc(heads[i].crtc, None, (0, 0), &[], None),
            Change::Enable(i) => {
                let head = &heads[i];
                head.present(device, 0, None).inspect_err(|error| {
                    tracing::warn!(
                        %error, connector = %head.name, crtc = ?head.crtc,
                        mode = ?head.mode.size(), hz = head.mode.vrefresh(),
                        "DRM modeset rejected"
                    );
                })
            }
            Change::Restore(i) => {
                let fb = old.gpu.as_ref().map(|g| g.framebuffer(i, old.front));
                old.heads[i].present(device, old.front, fb)
            }
        });
        if let Err((error, rollback_failed)) = result {
            if rollback_failed {
                // A partial rollback invalidates the cached route comparison.
                // Restore the retained scanout immediately, even if the failed
                // external output remains connected.
                self.routes_uncertain = true;
                self.output.flip_pending = true;
                self.output.flip_deadline = Some(Instant::now());
                self.recover_stalled_output();
            }
            return Err(error.into());
        }
        for m in &self.monitors {
            if !heads.iter().any(|head| m.output.name() == head.name) {
                for surface in &self.surfaces {
                    m.output.leave(&surface.surface);
                }
                for popup in &self.popups {
                    m.output.leave(&popup.surface);
                }
            }
        }
        let out = &mut self.output;
        out.cursor = None;
        if heads.len() == 1 && heads[0].direct() {
            out.cursor = hardware_cursor::HardwareCursor::new(
                out.device.as_ref().ok_or("physical output unavailable")?,
                heads[0].crtc,
            )
            .ok();
        }
        self.workspace_buffers = workspace_buffers;
        out.gpu = gpu;
        out.heads = heads;
        out.canvas = canvas;
        out.physical_size = size;
        out.size = logical;
        out.overview_wallpaper = wallpaper;
        out.overview_chrome = chrome;
        out.session_transition_overlays = vec![transition];
        out.overview_hover_overlay = None;
        out.overview_menu_state = None;
        out.workspace_close_confirmation_state = None;
        out.overview_hover_state = (Vec::new(), None);
        out.overview_menu_buffer = None;
        out.workspace_close_confirmation_buffer = None;
        out.zoom_notice = None;
        out.notification_toasts = None;
        out.front = 0;
        out.waiting.clear();
        out.flip_pending = false;
        out.flip_deadline = None;
        out.pending_damage = std::array::from_fn(|_| vec![Rectangle::from_size(size)]);
        self.disconnected = false;
        self.cursor_damage.clear();
        self.view_transition = None;
        self.workspace_title_edit = None;
        self.overview_context_menu = None;
        self.overview_hovered = None;
        self.overview_hover_animation = None;
        self.output_dirty = true;
        self.full_output_damage = true;
        for p in &self.popups {
            if let Some(popup) = self.popup_manager.find_popup(&p.surface)
                && let Ok(root) = find_popup_root_surface(&popup)
            {
                let _ = PopupManager::dismiss_popup(&root, &popup);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod modeset_tests {
    use super::*;
    use Change::*;

    #[test]
    fn external_first_does_not_steal_the_internal_panels_controller() {
        let routes = [vec![1, 2], vec![1, 2]];
        assert_eq!(assign(&routes, |i| i == 1), Some(vec![2, 1]));
        assert_eq!(assign(&routes, |i| i == 0), Some(vec![1, 2]));
    }

    #[test]
    fn reserve_active_route_across_augmenting_paths() {
        let routes = [vec![1, 3], vec![2, 3], vec![1, 2]];
        assert_eq!(assign(&routes, |i| i == 0), Some(vec![1, 3, 2]));
    }

    #[test]
    fn replacement_rejection_reports_failed_rollback_without_touching_other_heads() {
        let mut ops = vec![];
        let (_, uncertain) = apply_routes(&[(1, 10), (2, 20)], &[(1, 10), (2, 30)], |op| {
            ops.push(op);
            match op {
                Enable(1) => Err(io::Error::from_raw_os_error(libc::EINVAL)),
                Restore(1) => Err(io::Error::from_raw_os_error(libc::EBUSY)),
                _ => Ok(()),
            }
        })
        .unwrap_err();
        assert!(uncertain);
        assert_eq!(ops, [DisableOld(1), Enable(1), Restore(1)]);
    }

    #[test]
    fn successful_scanout_recovery_resumes_normal_backoff() {
        let mut uncertain = true;
        let mut visited = Vec::new();
        let result = restore_scanouts(&[1, 2], &mut uncertain, |_, &head| {
            visited.push(head);
            if head == 1 { Err("unplugged") } else { Ok(()) }
        });
        assert!(result.is_err() && uncertain);
        assert_eq!(visited, [1, 2]);
        let now = Instant::now();
        let retry = RejectedLayout::record(None, 5120, now, uncertain);
        assert_eq!(retry.delay, Duration::from_secs(1));
        restore_scanouts(&[1, 2], &mut uncertain, |_, _| Ok::<_, ()>(())).unwrap();
        assert!(!uncertain);
        let normal = RejectedLayout::record(Some(retry), 5120, now, uncertain);
        assert_eq!(normal.delay, Duration::from_secs(4));
    }

    #[test]
    fn recovery_shortens_a_previous_backoff_without_spinning() {
        let now = Instant::now();
        let failed = RejectedLayout::record(None, 5120, now, false);
        let retry = RejectedLayout::record(Some(failed), 5120, now, true);
        assert!(retry.waiting(&5120, now));
        assert!(!retry.waiting(&5120, now + Duration::from_secs(1)));
    }

    #[test]
    fn rejected_external_mode_never_resets_the_working_panel() {
        for (next, external) in [([(1, 10), (2, 20)], 1), ([(2, 20), (1, 10)], 0)] {
            let mut ops = vec![];
            let result = apply_routes(&[(1, 10)], &next, |op| {
                ops.push(op);
                Err(io::Error::from_raw_os_error(libc::EINVAL))
            });
            assert_eq!(result.unwrap_err().0.raw_os_error(), Some(libc::EINVAL));
            assert_eq!(ops, [Enable(external)]);
        }
    }

    #[test]
    fn rollback_releases_moved_connectors_before_restoring_old_routes() {
        let mut ops = vec![];
        let result = apply_routes(&[(1, 10), (2, 20)], &[(1, 20), (2, 10)], |op| {
            ops.push(op);
            if op == Enable(1) {
                Err(io::Error::other("rejected"))
            } else {
                Ok(())
            }
        });
        assert!(result.is_err());
        assert_eq!(
            ops,
            [
                DisableOld(0),
                DisableOld(1),
                Enable(0),
                Enable(1),
                DisableNew(0),
                Restore(0),
                Restore(1)
            ]
        );
    }

    #[test]
    fn unchanged_rejections_back_off_but_new_modes_are_tried_immediately() {
        let now = Instant::now();
        let mut failed = RejectedLayout::record(None, 5120, now, false);
        assert!(failed.waiting(&5120, now + Duration::from_secs(2)));
        assert!(!failed.waiting(&3840, now));
        for delay in [8, 16, 32, 60, 60] {
            let retry = failed.retry_at;
            assert!(!failed.waiting(&5120, retry));
            failed = RejectedLayout::record(Some(failed), 5120, retry, false);
            assert_eq!(failed.delay, Duration::from_secs(delay));
        }
    }
}

#[test]
fn display_scale_is_per_monitor_and_legacy_defaults_are_folded_once() {
    let (_, mut tiles) = layout(&[(3840, 2160, false), (1920, 1080, false)]).unwrap();
    let mut prefs = Preferences::default();
    tiles[0].configure("A", &prefs, 0);
    let left = tiles[0].area.size.w;
    tiles[1].configure("B", &prefs, left);
    assert_eq!((tiles[0].zoom, tiles[1].zoom), (175, 100));
    prefs.legacy_scale = Some(150);
    prefs.zoom.insert("A".into(), 125);
    let (_, mut tiles) = layout(&[(3840, 2160, false)]).unwrap();
    tiles[0].configure("A", &prefs, 0);
    assert_eq!(tiles[0].zoom, 188);
}
#[test]
fn preferred_fractional_scale_follows_the_monitors_under_the_window() {
    let outputs = [
        (CoreRect::new(0, 0, 1000, 800), 1.),
        (CoreRect::new(1000, 0, 1000, 800), 1.75),
    ];
    assert_eq!(
        scale_for_area(Some(CoreRect::new(100, 100, 300, 200)), outputs.into_iter()),
        1.
    );
    assert_eq!(
        scale_for_area(
            Some(CoreRect::new(1200, 100, 300, 200)),
            outputs.into_iter()
        ),
        1.75
    );
    assert_eq!(
        scale_for_area(Some(CoreRect::new(900, 100, 300, 200)), outputs.into_iter()),
        1.75
    );
    assert_eq!(scale_for_area(None, outputs.into_iter()), 1.);
}

// Two places in turn mean two scales in turn, and the window draws without end.
#[test]
fn windows_of_the_native_shell_have_one_place() {
    let (editor, footer) = (
        CoreRect::new(0, 0, 900, 600),
        CoreRect::new(300, 700, 500, 60),
    );
    let windows = [("editor", Some(editor)), ("footer", None), ("new", None)];
    assert_eq!(
        window_places(windows.into_iter(), &[("footer", footer)]),
        [
            ("editor", Some(editor)),
            ("new", None),
            ("footer", Some(footer))
        ]
    );
}

#[test]
fn readable_defaults_never_override_explicit_monitor_scale() {
    let mut prefs = Preferences::default();
    for (mode, expected) in [
        ((1920, 1080, false), 100),
        ((2560, 1440, false), 125),
        ((3840, 2160, false), 175),
        ((3840, 2160, true), 175),
    ] {
        let (_, mut tiles) = layout(&[mode]).unwrap();
        tiles[0].configure("panel", &prefs, 0);
        assert_eq!(tiles[0].zoom, expected);
    }
    prefs.zoom.insert("panel".into(), 200);
    let (_, mut tiles) = layout(&[(3840, 2160, false)]).unwrap();
    tiles[0].configure("panel", &prefs, 0);
    assert_eq!(tiles[0].zoom, 200);
}
