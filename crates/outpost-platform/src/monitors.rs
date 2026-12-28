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
            && (100..=300).contains(&s.zoom)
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
        return Err("Desktop too large. Increase display zoom or lower the resolution.");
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
