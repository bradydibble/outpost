//! Monitor settings shared by the native settings panel and direct compositor.
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    pub mode: (u16, u16, u32),
    pub rotation: u16,
    pub zoom: u16,
    pub x: i32,
    pub y: i32,
}

impl Screen {
    pub fn extent(&self) -> (i32, i32) {
        let scaled = |v: u16| (i32::from(v) * 100 / i32::from(self.zoom)).max(1);
        let (w, h, _) = self.mode;
        if self.rotation == 0 || self.rotation == 180 {
            (scaled(w), scaled(h))
        } else {
            (scaled(h), scaled(w))
        }
    }
    pub fn encode(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{}",
            self.name,
            self.mode.0,
            self.mode.1,
            self.mode.2,
            self.rotation,
            self.zoom,
            self.x,
            self.y
        )
    }
    pub fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(',');
        let s = Self {
            name: fields.next()?.to_owned(),
            mode: (
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
            ),
            rotation: fields.next()?.parse().ok()?,
            zoom: fields.next()?.parse().ok()?,
            x: fields.next()?.parse().ok()?,
            y: fields.next()?.parse().ok()?,
        };
        (fields.next().is_none()
            && !s.name.is_empty()
            && s.name.len() <= 64
            && s.name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            && (1..=16384).contains(&s.mode.0)
            && (1..=16384).contains(&s.mode.1)
            && (1..=1000).contains(&s.mode.2)
            && (100..=750).contains(&s.zoom)
            && matches!(s.rotation, 0 | 90 | 180 | 270)
            && (-16384..=16384).contains(&s.x)
            && (-16384..=16384).contains(&s.y))
        .then_some(s)
    }
}

pub fn normalize(screens: &mut [Screen]) -> Result<(i32, i32), &'static str> {
    if screens.is_empty() || screens.len() > 32 {
        return Err("Invalid display count.");
    }
    let mut names = BTreeSet::new();
    let left = screens.iter().map(|s| s.x).min().unwrap();
    let top = screens.iter().map(|s| s.y).min().unwrap();
    let (mut width, mut height) = (0, 0);
    for s in screens.iter_mut() {
        if !names.insert(s.name.clone()) || Screen::parse(&s.encode()).is_none() {
            return Err("Invalid or duplicate display.");
        }
        s.x -= left;
        s.y -= top;
        let (w, h) = s.extent();
        width = width.max(s.x + w);
        height = height.max(s.y + h);
    }
    if width > 16384 || height > 16384 || i64::from(width) * i64::from(height) > 33554432 {
        return Err("Desktop too large. Increase display scale or lower the resolution.");
    }
    let mut edges = vec![Vec::new(); screens.len()];
    for (i, a) in screens.iter().enumerate() {
        let (w, h) = a.extent();
        for (j, b) in screens.iter().enumerate().take(i) {
            let (u, v) = b.extent();
            let dx = (a.x + w).min(b.x + u) - a.x.max(b.x);
            let dy = (a.y + h).min(b.y + v) - a.y.max(b.y);
            if dx > 0 && dy > 0 {
                return Err("Displays overlap. Drag them apart.");
            }
            if (dx == 0 && dy > 0) || (dy == 0 && dx > 0) {
                edges[i].push(j);
                edges[j].push(i);
            }
        }
    }
    let mut pending = vec![0];
    let mut seen = BTreeSet::new();
    while let Some(i) = pending.pop() {
        if seen.insert(i) {
            pending.extend(edges[i].iter().copied());
        }
    }
    if seen.len() != screens.len() {
        return Err("Each display must share an edge so the pointer can reach it.");
    }
    Ok((width, height))
}

/// Fold the retired session multiplier into absolute monitor scales. Reconnect
/// shared edges after rounding so fractional percentages cannot create gaps.
pub fn merge_legacy_scale(screens: &[Screen], percent: u16) -> Result<Vec<Screen>, &'static str> {
    if !(100..=250).contains(&percent) {
        return Err("Invalid legacy desktop scale.");
    }
    let mut original = screens.to_vec();
    normalize(&mut original)?;
    let scaled = |n: i32| (f64::from(n) * 100. / f64::from(percent)).round() as i32;
    let mut result = original.clone();
    for s in &mut result {
        s.zoom = ((u32::from(s.zoom) * u32::from(percent) + 50) / 100).clamp(100, 750) as u16;
        s.x = scaled(s.x);
        s.y = scaled(s.y);
    }
    let mut placed = BTreeSet::from([0]);
    while placed.len() < result.len() {
        let mut progress = false;
        for i in placed.clone() {
            let a = &original[i];
            let (aw, ah) = a.extent();
            for j in 0..result.len() {
                if placed.contains(&j) {
                    continue;
                }
                let b = &original[j];
                let (bw, bh) = b.extent();
                let overlap_x = a.x.max(b.x) < (a.x + aw).min(b.x + bw);
                let overlap_y = a.y.max(b.y) < (a.y + ah).min(b.y + bh);
                let (w, h) = result[j].extent();
                let parent = &result[i];
                let (pw, ph) = parent.extent();
                let horizontal = overlap_y && (a.x + aw == b.x || b.x + bw == a.x);
                let vertical = overlap_x && (a.y + ah == b.y || b.y + bh == a.y);
                if !horizontal && !vertical {
                    continue;
                }
                let x = if horizontal {
                    if a.x + aw == b.x {
                        parent.x + pw
                    } else {
                        parent.x - w
                    }
                } else {
                    scaled(b.x)
                };
                let y = if vertical {
                    if a.y + ah == b.y {
                        parent.y + ph
                    } else {
                        parent.y - h
                    }
                } else {
                    scaled(b.y)
                };
                let mut position = None;
                // Only rounding corrections are needed; preserve the arrangement.
                for delta in (0..=64).flat_map(|n| [n, -n]) {
                    let (x, y) = if horizontal {
                        (x, y + delta)
                    } else {
                        (x + delta, y)
                    };
                    let touches = if horizontal {
                        y.max(parent.y) < (y + h).min(parent.y + ph)
                    } else {
                        x.max(parent.x) < (x + w).min(parent.x + pw)
                    };
                    if touches
                        && placed.iter().all(|&k| {
                            let other = &result[k];
                            let (ow, oh) = other.extent();
                            x >= other.x + ow
                                || x + w <= other.x
                                || y >= other.y + oh
                                || y + h <= other.y
                        })
                    {
                        position = Some((x, y));
                        break;
                    }
                }
                if let Some((x, y)) = position {
                    result[j].x = x;
                    result[j].y = y;
                    placed.insert(j);
                    progress = true;
                }
            }
        }
        if !progress {
            return Err("Saved display arrangement could not be rescaled safely.");
        }
    }
    normalize(&mut result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stacked_and_offset_layouts_must_be_reachable_and_bounded() {
        let a = Screen::parse("DP-1,3840,2160,30,270,150,0,0").unwrap();
        assert_eq!(a.extent(), (1440, 2560));
        assert_eq!(Screen::parse(&a.encode()).unwrap(), a);
        let mut screens = vec![
            a,
            Screen::parse("DP-2,1920,1080,60,0,100,-300,-1080").unwrap(),
        ];
        assert_eq!(normalize(&mut screens), Ok((1920, 3640)));
        assert_eq!((screens[0].x, screens[0].y), (300, 1080));
        for y in [1079, 1081] {
            screens[0].y = y;
            assert!(normalize(&mut screens).is_err());
        }
        screens[0].y = 1080;
        screens[0].x = 1920;
        assert!(normalize(&mut screens).is_err());
        assert!(Screen::parse("DP-1,3840,2160,30,90,0,0,0").is_none());
        assert!(normalize(&mut [Screen::parse("DP-1,8192,8192,60,0,100,0,0").unwrap()]).is_err());
    }
}

#[test]
fn legacy_zoom_becomes_one_absolute_scale_with_connected_edges() {
    for layout in [
        vec!["A,1920,1080,60,0,125,0,0", "B,1920,1080,60,0,125,1536,0"],
        vec!["A,1920,1080,60,0,125,0,0", "B,1920,1080,60,0,125,0,864"],
        vec!["A,1920,1080,60,0,100,0,0", "B,2560,1440,60,0,125,1920,200"],
    ] {
        let old: Vec<_> = layout
            .into_iter()
            .map(|s| Screen::parse(s).unwrap())
            .collect();
        let mut new = merge_legacy_scale(&old, 125).unwrap();
        assert_eq!(
            new[0].zoom,
            (u32::from(old[0].zoom) * 125 + 50) as u16 / 100
        );
        assert!(normalize(&mut new).is_ok());
        assert_eq!(
            new.iter().map(|s| &s.name).collect::<Vec<_>>(),
            old.iter().map(|s| &s.name).collect::<Vec<_>>()
        );
        assert_eq!(merge_legacy_scale(&old, 100).unwrap(), old);
    }
    let old = [Screen::parse("A,1920,1080,60,0,300,0,0").unwrap()];
    assert_eq!(merge_legacy_scale(&old, 250).unwrap()[0].zoom, 750);
    assert!(merge_legacy_scale(&old, 0).is_err());
    assert!(merge_legacy_scale(&old, 251).is_err());
}
