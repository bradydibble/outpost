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

type DisplayResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Preserve active routes when possible, but move a flexible connector if
// another monitor needs its only compatible display controller.
fn assign<T: Copy + Eq>(routes: &[Vec<T>]) -> Option<Vec<T>> {
    fn route<T: Copy + Eq>(
        i: usize,
        routes: &[Vec<T>],
        assigned: &mut [Option<T>],
        visited: &mut Vec<T>,
    ) -> bool {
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
    let mut assigned = vec![None; routes.len()];
    for i in 0..routes.len() {
        if !route(i, routes, &mut assigned, &mut Vec::new()) {
            return None;
        }
    }
    assigned.into_iter().collect()
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Tile {
    area: Rectangle<i32, Physical>,
    rotated: bool,
    width: i32,
    height: i32,
}

// One rectangular workspace: match logical heights to avoid invisible regions
// below short displays. Keep each monitor's physical mode and aspect ratio.
fn layout(modes: &[(u16, u16, bool)]) -> io::Result<(Size<i32, Physical>, Vec<Tile>)> {
    let height = modes
        .iter()
        .map(|&(w, h, r)| i32::from(if r { w } else { h }))
        .min()
        .unwrap_or(0);
    let mut left = 0;
    let mut tiles = Vec::new();
    if height == 0 {
        return Err(io::Error::other("no connected DRM output"));
    }
    for &(w, h, rotated) in modes {
        let (width, h) = (i32::from(w), i32::from(h));
        let (across, down) = if rotated { (h, width) } else { (width, h) };
        let span = ((i64::from(across) * i64::from(height) + i64::from(down) / 2) / i64::from(down))
            as i32;
        if span <= 0 || span > 16384 - left || (left + span) as i64 * height as i64 > 33554432 {
            return Err(io::Error::other("unsupported desktop size"));
        }
        tiles.push(Tile {
            area: Rectangle::new((left, 0).into(), (span, height).into()),
            rotated,
            width,
            height: h,
        });
        left += span;
    }
    Ok(((left, height).into(), tiles))
}

impl Tile {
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
            let y = rect.loc.y;
            let u = ceil(x, across, area.size.w)..ceil(x + rect.size.w, across, area.size.w);
            let v = ceil(y, down, area.size.h)..ceil(y + rect.size.h, down, area.size.h);
            if self.rotated {
                for row in u {
                    let sx = area.loc.x + row * area.size.w / across;
                    for col in w - v.end..w - v.start {
                        let sy = (w - 1 - col) * area.size.h / down;
                        let a = sy as usize * pitch + sx as usize * 4;
                        let b = row as usize * stride + col as usize * 4;
                        dst[b..b + 4].copy_from_slice(&src[a..a + 4]);
                    }
                }
            } else {
                for row in v {
                    let start =
                        (row * area.size.h / down) as usize * pitch + area.loc.x as usize * 4;
                    let offset = row as usize * stride;
                    if across == area.size.w {
                        let a = u.start as usize * 4;
                        let b = u.end as usize * 4;
                        dst[offset + a..offset + b].copy_from_slice(&src[start + a..start + b]);
                    } else {
                        for col in u.clone() {
                            let a = start + (col * area.size.w / across) as usize * 4;
                            let b = offset + col as usize * 4;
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
    tile: Tile,
}
impl Head {
    pub fn direct(&self) -> bool {
        !self.tile.rotated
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

pub(super) fn configure(
    device: &drm::DrmDevice,
    prefs: &Preferences,
) -> DisplayResult<(Size<i32, Physical>, Vec<Head>)> {
    let resources = device.resource_handles()?;
    let mut outputs = Vec::new();
    for handle in resources.connectors() {
        let Ok(c) = device.get_connector(*handle, true) else {
            continue;
        };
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
        outputs.push((order, name, c.handle(), mode, rotate, routes));
    }
    outputs.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let routes: Vec<_> = outputs.iter().map(|o| o.5.clone()).collect();
    let crtcs = assign(&routes)
        .ok_or_else(|| io::Error::other("no independent CRTCs for selected outputs"))?;
    let modes: Vec<_> = outputs
        .iter()
        .map(|o| {
            let (w, h) = o.3.size();
            (w, h, o.4)
        })
        .collect();
    let (size, tiles) = layout(&modes)?;
    let mut heads = Vec::new();
    for (((_, name, connector, mode, _, _), crtc), tile) in
        outputs.into_iter().zip(crtcs).zip(tiles)
    {
        let (w, h) = mode.size();
        tracing::info!(%name,?crtc,?tile,"routing DRM output");
        let scanouts = [
            create_scanout_buffer(device, w, h)?,
            create_scanout_buffer(device, w, h)?,
        ];
        heads.push(Head {
            crtc,
            connector,
            mode,
            scanouts,
            tile,
        });
    }
    Ok((size, heads))
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn constrained_routes_reassign_and_never_clone() {
        assert_eq!(assign(&[vec![1, 2], vec![1], vec![3]]), Some(vec![2, 1, 3]));
        assert_eq!(assign(&[vec![1], vec![1]]), None);
    }
    #[test]
    fn landscape_and_two_portraits() {
        let (size, tiles) =
            layout(&[(3440, 1440, false), (2560, 1440, true), (3840, 2160, true)]).unwrap();
        assert_eq!(size, (5060, 1440).into());
        assert_eq!(tiles[1].area.loc.x, 3440);
        assert_eq!(tiles[2].area.loc.x, 4250);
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
fn stretched_damage_matches_full_draw_for_both_orientations() {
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
