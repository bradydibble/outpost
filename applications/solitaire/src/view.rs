mod victory;
use crate::game::*;
use cairo::{Context, FontSlant, FontWeight, ImageSurface};
use std::f64::consts::{PI, TAU};
pub use victory::WIN_TIME;
pub struct Art {
    atlas: ImageSurface,
    stargazer: ImageSurface,
    stationary: std::cell::RefCell<Option<Layer>>,
    felt: ImageSurface,
    faces: [std::cell::OnceCell<ImageSurface>; 54],
}
struct Layer {
    layout: Layout,
    board: Board,
    theme: Theme,
    skip: Option<Pick>,
    image: ImageSurface,
}
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Layout {
    pub w: f64,
    pub h: f64,
    edge: f64,
    pitch: f64,
    height: f64,
    canvas_height: f64,
}
fn placement(Pick(p, i): Pick) -> (f64, f64, f64) {
    let mut rng = fastrand::Rng::with_seed((p * 64 + i) as u64);
    let mut vary = || rng.f64() * 2. - 1.;
    if p < 7 {
        (vary() * 0.016, vary() * 0.005, vary() * 0.014)
    } else {
        (vary() * 0.022, vary() * 0.016, vary() * 0.022)
    }
}

// Determine the exposed pile first, then select its visible cards.
// A lifted top card must not consume the only visible slot in Draw 1.
fn visible(b: &Board, p: usize, n: usize) -> std::ops::Range<usize> {
    let depth = if p < 7 {
        n
    } else if p == WASTE && b.mode.three {
        return b.waste_start(n.saturating_sub(1))..n;
    } else {
        4
    };
    n.saturating_sub(depth)..n
}

// Keep the first and last strips wide and share the rest across the middle.
fn stack_offset(index: usize, count: usize, room: f64, edge_limit: f64) -> f64 {
    if count == 0 {
        return 0.;
    }
    let first = edge_limit.min(room * if count > 1 { 0.55 } else { 1. });
    let last = if count == 2 {
        room - first
    } else if count > 1 {
        (edge_limit * 0.7).min((room - first) * 0.6)
    } else {
        0.
    };
    let inner = ((room - first - last) / count.saturating_sub(2).max(1) as f64).max(0.);
    match index.min(count) {
        0 => 0.,
        i if i == count => room,
        i => first + inner * (i - 1) as f64,
    }
}

impl Layout {
    pub fn with_actions(width: f64, canvas_height: f64, actions: f64) -> Self {
        Self {
            canvas_height,
            ..Self::new(width, canvas_height - actions)
        }
    }
    pub fn new(width: f64, height: f64) -> Self {
        let w = (width / 8.65).min(height / 4.95);
        let pitch = (width / 7.).min(w * 1.45);
        Self {
            w,
            h: w * 1.4,
            edge: (width - 6. * pitch - w) / 2.,
            pitch,
            height,
            canvas_height: height,
        }
    }
    // Anchor the empty slots to the grid. Offsets belong to a pile position,
    // independent of frame timing and the identity of any hidden card.
    pub fn pos(&self, b: &Board, s @ Pick(p, _): Pick) -> (f64, f64) {
        let (x, y) = self.anchor(b, s);
        if b.piles[p].is_empty() {
            return (x, y);
        }
        let (dx, dy, _) = placement(s);
        (x + self.w * dx, y + self.w * dy)
    }
    fn anchor(&self, b: &Board, Pick(p, i): Pick) -> (f64, f64) {
        let x = |col: usize| self.edge + self.pitch * col as f64;
        let y = self.w * 0.14;
        match p {
            STOCK => (x(0), y),
            WASTE => {
                let slot = if b.mode.three {
                    i - b.waste_start(i)
                } else {
                    0
                };
                (x(1) + slot as f64 * self.w * 0.275, y)
            }
            7..11 => (x(p - 4), y),
            _ => {
                let top = y + self.h + self.w * 0.23;
                let down = b.hidden[p];
                let up = b.piles[p].len().saturating_sub(down + 1);
                let space = self.height - top - self.h - y;
                // Keep the last back visible even beneath a long face-up run.
                let reveal = if down > 0 { self.w * 0.10 } else { 0. };
                let backs = down.saturating_sub(1);
                let back_gap = ((space - reveal - self.w * 0.44 * up as f64) / backs.max(1) as f64)
                    .clamp(self.w * 0.045, self.w * 0.10);
                let room =
                    (space - reveal - back_gap * backs as f64).min(self.w * 0.44 * up as f64);
                (
                    x(p),
                    top + back_gap * i.min(backs) as f64
                        + if i >= down { reveal } else { 0. }
                        + stack_offset(i.saturating_sub(down), up, room, self.w * 0.44),
                )
            }
        }
    }
    // Measure the leading card, even when dragging a long run by its corner.
    pub fn target(&self, b: &Board, from: Pick, dx: f64, dy: f64) -> Option<usize> {
        let (x, y) = self.pos(b, from);
        let mut best = None;
        let mut most = 0.16 * self.w * self.h;
        for d in 0..WASTE {
            if !b.legal(Action::Move(from, d)) {
                continue;
            }
            let (u, v) = self.pos(b, b.top(d).unwrap_or(Pick(d, 0)));
            let overlap =
                (self.w - (x + dx - u).abs()).max(0.) * (self.h - (y + dy - v).abs()).max(0.);
            if overlap > most {
                most = overlap;
                best = Some(d)
            }
        }
        best
    }
    pub fn hit(&self, b: &Board, x: f64, y: f64) -> Option<Pick> {
        for p in 0..13 {
            let n = b.piles[p].len();
            for i in visible(b, p, n.max(1)).rev() {
                let (u, v) = self.pos(b, Pick(p, i));
                let (sin, cos) = if n == 0 {
                    (0., 1.)
                } else {
                    placement(Pick(p, i)).2.sin_cos()
                };
                let dx = x - u - self.w / 2.;
                let dy = y - v - self.h / 2.;
                if (dx * cos + dy * sin).abs() <= self.w / 2.
                    && (dy * cos - dx * sin).abs() <= self.h / 2.
                {
                    return Some(Pick(p, i));
                }
            }
        }
        None
    }
}
pub fn color(c: &Context, rgb: u32, a: f64) {
    c.set_source_rgba(
        (rgb >> 16) as f64 / 255.,
        ((rgb >> 8) & 255) as f64 / 255.,
        (rgb & 255) as f64 / 255.,
        a,
    )
}
fn rect(c: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    c.new_sub_path();
    for (i, (a, b)) in [
        (x + w - r, y + r),
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
    ]
    .iter()
    .enumerate()
    {
        c.arc(*a, *b, r, (i as f64 - 1.) * PI / 2., i as f64 * PI / 2.)
    }
    c.close_path()
}
fn fill(c: &Context) {
    c.fill().unwrap()
}
fn line(c: &Context, w: f64) {
    c.set_line_width(w);
    c.stroke().unwrap()
}
fn text(c: &Context, s: &str, x: f64, y: f64, size: f64) {
    c.select_font_face("DejaVu Sans", FontSlant::Normal, FontWeight::Bold);
    c.set_font_size(size);
    let e = c.text_extents(s).unwrap();
    c.move_to(
        x - e.width() / 2. - e.x_bearing(),
        y - e.height() / 2. - e.y_bearing(),
    );
    c.show_text(s).unwrap()
}
fn recycle_arrow(c: &Context, x: f64, y: f64, width: f64) {
    c.save().unwrap();
    c.translate(x, y);
    c.scale(width / 100., width / 100.);

    // A single continuous silhouette keeps the tip clean at small card sizes.
    let gold = cairo::LinearGradient::new(0., -20., 0., 20.);
    gold.add_color_stop_rgba(0., 1., 0.86, 0.55, 0.96);
    gold.add_color_stop_rgba(1., 1., 0.69, 0.23, 0.68);
    c.set_source(&gold).unwrap();
    c.move_to(18., 5.);
    c.curve_to(15., 25., -17., 23., -19., 2.);
    c.curve_to(-21., -17., 2., -27., 15., -13.);
    c.line_to(19., -17.);
    c.line_to(19., -4.);
    c.line_to(6., -4.);
    c.line_to(12., -10.);
    c.curve_to(1., -22., -18., -13., -16., 2.);
    c.curve_to(-14., 20., 11., 23., 18., 5.);
    fill(c);

    c.move_to(0., -5.);
    c.line_to(3.5, 0.);
    c.line_to(0., 5.);
    c.line_to(-3.5, 0.);
    fill(c);
    c.restore().unwrap();
}
fn rank_label(r: u8) -> &'static str {
    [
        "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
    ][(r - 1) as usize]
}
fn pip(c: &Context, s: usize, x: f64, y: f64, size: f64) {
    c.save().unwrap();
    c.translate(x, y);
    c.scale(size / 100., size / 100.);
    match s {
        3 => {
            c.move_to(0., -53.);
            c.line_to(40., 0.);
            c.line_to(0., 53.);
            c.line_to(-40., 0.);
            fill(c)
        }
        2 => {
            for (a, b) in [(0., -22.), (-23., 12.), (23., 12.)] {
                c.arc(a, b, 25., 0., TAU);
                fill(c)
            }
        }
        _ => {
            if s == 0 {
                c.scale(1., -0.87);
                c.translate(0., 9.)
            }
            c.move_to(0., 48.);
            c.curve_to(-100., -25., -21., -79., 0., -28.);
            c.curve_to(21., -79., 100., -25., 0., 48.);
            fill(c)
        }
    }
    c.restore().unwrap();
    if s == 0 || s == 2 {
        c.move_to(x, y);
        c.line_to(x - size * 0.145, y + size * 0.49);
        c.line_to(x + size * 0.145, y + size * 0.49);
        fill(c)
    }
}
fn sprite(c: &Context, s: &ImageSurface, source: [f64; 4], dest: [f64; 4]) {
    let [u, v, a, b] = source;
    let [x, y, w, h] = dest;
    c.save().unwrap();
    c.rectangle(x, y, w, h);
    c.clip();
    c.translate(x, y);
    c.scale(w / a, h / b);
    c.set_source_surface(s, -u, -v).unwrap();
    c.source().set_filter(cairo::Filter::Best);
    c.paint().unwrap();
    c.restore().unwrap()
}
impl Art {
    pub fn new() -> Self {
        let atlas =
            ImageSurface::create_from_png(&mut &include_bytes!("../data/deck.png")[..]).unwrap();
        let mut felt = ImageSurface::create(cairo::Format::Rgb24, 256, 256).unwrap();
        let mut rng = fastrand::Rng::with_seed(35);
        for px in felt.data().unwrap().as_chunks_mut::<4>().0 {
            let v = rng.u8(0..16);
            px.copy_from_slice(&[38 + v, 57 + v, v / 2, 255])
        }
        Self {
            atlas,
            stargazer: ImageSurface::create_from_png(
                &mut &include_bytes!("../data/golden-stargazer.png")[..],
            )
            .unwrap(),
            stationary: Default::default(),
            felt,
            faces: std::array::from_fn(|_| Default::default()),
        }
    }
    fn card(&self, c: &Context, card: Option<u8>, alt: bool) {
        color(c, 0x000909, 0.32);
        rect(c, -0.4, 1.8, 101., 141., 7.);
        fill(c);
        color(c, 0xfcf5e6, 1.);
        rect(c, 0., 0., 100., 140., 7.);
        fill(c);
        color(c, 0x312312, 0.5);
        rect(c, 0., 0., 100., 140., 7.);
        line(c, 0.8);
        let Some(n) = card else {
            c.save().unwrap();
            rect(c, 3., 3., 94., 134., 5.);
            c.clip();
            if alt {
                color(c, 0x722220, 1.);
                c.paint().unwrap();
                color(c, 0xffcf70, 1.);
                for k in 0..2 {
                    let m = 6. + k as f64 * 3.;
                    rect(c, m, m, 100. - 2. * m, 140. - 2. * m, 3.);
                    line(c, 0.75)
                }
                for j in 0..12 {
                    for i in 0..7 {
                        pip(c, 3, 14. + 12. * i as f64, 15. + 10. * j as f64, 5.)
                    }
                }
            } else {
                // Use the printed panel inside the supplied card's ivory margin.
                sprite(
                    c,
                    &self.stargazer,
                    [11., 4., 287., 498.],
                    [3., 3., 94., 134.],
                )
            }
            c.restore().unwrap();
            return;
        };
        let r = rank(n);
        let s = suit(n);
        let ink = if red(n) { 0xbc211b } else { 0x171613 };
        if r > 10 {
            let (u, v) = match r {
                13 => (628., 1.),
                12 => (1., 628.),
                _ => (628., 628.),
            };
            for _ in 0..2 {
                sprite(c, &self.atlas, [u, v, 624., 624.], [22., 4., 72., 66.]);
                c.translate(100., 140.);
                c.rotate(PI)
            }
        }
        color(c, ink, 1.);
        for _ in 0..2 {
            let label = rank_label(r);
            let (x, size) = if r == 10 { (16.5, 20.) } else { (12.5, 22.) };
            text(c, label, x, 14., size);
            pip(c, s, x, 33., 16.);
            c.translate(100., 140.);
            c.rotate(PI)
        }
        let mark = |x: f64, y: f64| {
            c.save().unwrap();
            c.translate(x, y);
            if y > 70. {
                c.rotate(PI)
            }
            pip(
                c,
                s,
                0.,
                0.,
                if r == 1 {
                    42.
                } else if r >= 8 {
                    17.
                } else {
                    19.
                },
            );
            c.restore().unwrap()
        };
        match r {
            1 => mark(50., 70.),
            2 | 3 => {
                mark(50., 26.);
                mark(50., 114.);
                if r == 3 {
                    mark(50., 70.)
                }
            }
            4..=10 => {
                let inset = if r == 10 { 38. } else { 33. };
                for x in [inset, 100. - inset] {
                    for &y in if r < 6 {
                        &[25., 115.][..]
                    } else if r < 9 {
                        &[25., 70., 115.][..]
                    } else {
                        &[22., 54., 86., 118.][..]
                    } {
                        mark(x, y)
                    }
                }
                if r == 5 || r == 9 {
                    mark(50., 70.)
                }
                if matches!(r, 7 | 8 | 10) {
                    mark(50., if r == 10 { 38. } else { 47. })
                }
                if r == 8 || r == 10 {
                    mark(50., if r == 10 { 102. } else { 93. })
                }
            }
            _ => {}
        }
    }
}
pub const DEAL_TIME: f64 = 28. * crate::audio::DEAL_INTERVAL + 0.20;

// Reconstruct the exact legal sequence once, including intermediate waste and
// foundation piles. Undo runs the same frames in reverse. Input may interrupt.
pub struct Flight {
    states: Vec<Board>,
    start: std::time::Instant,
    step: f64,
    drag: Option<(f64, f64)>,
}
impl Flight {
    pub fn pause_for(&mut self, duration: std::time::Duration) {
        self.start += duration;
    }
    pub fn new(g: &Game, reverse: bool, drag: Option<(f64, f64)>) -> Option<Self> {
        let (before, steps) = g.last_turn()?;
        let mut states = vec![before.clone()];
        for &a in steps {
            let mut next = states.last()?.clone();
            next.apply_recorded(a);
            states.push(next)
        }
        if reverse {
            states.reverse()
        }
        let count = states[0].piles[STOCK]
            .len()
            .abs_diff(states[1].piles[STOCK].len());
        let step = if steps.len() > 1 {
            (1.8 / steps.len() as f64).clamp(0.034, 0.135)
        } else if drag.is_some() {
            0.105
        } else {
            0.19 + count.clamp(1, 3).saturating_sub(1) as f64 * crate::audio::DRAW_INTERVAL
        };
        Some(Self {
            states,
            start: std::time::Instant::now(),
            step,
            drag,
        })
    }
    pub fn duration(&self) -> f64 {
        self.step * (self.states.len() - 1) as f64
    }
    pub fn done(&self) -> bool {
        self.start.elapsed().as_secs_f64() >= self.duration()
    }
    pub fn cue(&self) -> crate::audio::Cue {
        use crate::audio::Cue;
        if self.states.len() > 2 {
            return Cue::Home;
        }
        let a = &self.states[0];
        let b = &self.states[1];
        let n = b.piles[STOCK].len().abs_diff(a.piles[STOCK].len());
        if a.pass != b.pass {
            Cue::Recycle
        } else if n > 0 {
            Cue::Draw(n)
        } else if a.hidden != b.hidden {
            Cue::Flip
        } else if a.home() != b.home() {
            Cue::Home
        } else {
            Cue::Place
        }
    }
    fn frame(&self) -> Option<Frame<'_>> {
        let t = self.start.elapsed().as_secs_f64() / self.step;
        let i = t as usize;
        let from = self.states.get(i)?;
        let to = self.states.get(i + 1)?;
        let dest = (0..13).find(|&p| to.piles[p].len() > from.piles[p].len())?;
        let src = (0..13).find(|&p| to.piles[p].len() < from.piles[p].len())?;
        Some(Frame {
            from,
            to,
            dest,
            src,
            progress: t.fract(),
            offset: self.drag.unwrap_or_default(),
        })
    }
}
struct Frame<'a> {
    from: &'a Board,
    to: &'a Board,
    dest: usize,
    src: usize,
    progress: f64,
    offset: (f64, f64),
}
fn face_down(b: &Board, Pick(p, i): Pick) -> bool {
    p == STOCK || p < 7 && i < b.hidden[p]
}
fn deal_order(p: usize, i: usize) -> usize {
    (0..i).map(|row| 7 - row).sum::<usize>() + p - i
}

#[derive(Default)]
pub struct Focus {
    pub hover: Option<Pick>,
    pub bounce: Option<std::time::Instant>,
    pub flight: Option<Flight>,
    pub selected: Option<Pick>,
    pub drag: Option<(f64, f64)>,
    pub hint: Option<Action>,
}
impl Art {
    pub fn paint(&self, c: &Context, g: &Game, l: Layout, f: &Focus, t: f64) {
        let width = l.edge * 2. + 6. * l.pitch + l.w;
        if width <= 0.
            || l.canvas_height <= 0.
            || !width.is_finite()
            || !l.canvas_height.is_finite()
        {
            return;
        }
        if g.board.won() {
            // Keep the animated transforms and glows off GTK's recording target.
            // Each published frame owns its pixels; GTK may retain older frames.
            let (sx, sy) = c.target().device_scale();
            let image = ImageSurface::create(
                cairo::Format::ARgb32,
                (width * sx).ceil() as i32,
                (l.canvas_height * sy).ceil() as i32,
            )
            .unwrap();
            image.set_device_scale(sx, sy);
            {
                let frame = Context::new(&image).unwrap();
                self.paint_frame(&frame, g, l, f, t);
            }
            c.save().unwrap();
            c.rectangle(0., 0., width, l.canvas_height);
            c.clip();
            c.set_source_surface(&image, 0., 0.).unwrap();
            c.paint().unwrap();
            c.restore().unwrap();
        } else {
            self.paint_frame(c, g, l, f, t);
        }
    }
    fn paint_frame(&self, c: &Context, g: &Game, l: Layout, f: &Focus, t: f64) {
        let frame = f.flight.as_ref().and_then(Flight::frame);
        let b = frame.as_ref().map_or(&g.board, |m| m.to);
        let width = l.edge * 2. + 6. * l.pitch + l.w;
        let skip = if f.drag.is_some() { f.selected } else { None };
        let dealing =
            frame.is_none() && f.selected.is_none() && t < DEAL_TIME && !b.won() && g.moves() == 0;
        let draw = |c: &Context, p: usize, i: usize, x: f64, y: f64, side: Option<bool>| {
            c.save().unwrap();
            c.translate(x + l.w / 2., y + l.h / 2.);
            c.rotate(placement(Pick(p, i)).2);
            c.scale(l.w / 100., l.w / 100.);
            c.translate(-50., -70.);
            let back = side.unwrap_or_else(|| face_down(b, Pick(p, i)));
            // Rasterize each design once at double resolution, including its shadow.
            let card = (!back).then_some(b.piles[p][i]);
            let index = card.map_or(52 + (g.theme == Theme::Midnight) as usize, usize::from);
            let face = self.faces[index].get_or_init(|| {
                let image = ImageSurface::create(cairo::Format::ARgb32, 208, 292).unwrap();
                let brush = Context::new(&image).unwrap();
                brush.scale(2., 2.);
                brush.translate(2., 2.);
                self.card(&brush, card, g.theme == Theme::Midnight);
                image
            });
            c.scale(0.5, 0.5);
            c.set_source_surface(face, -4., -4.).unwrap();
            // Avoid expensive resampling of rotated high-resolution faces in motion.
            if (f.drag.is_some() && skip.is_some_and(|s| s.0 == p && i >= s.1))
                || frame.is_some()
                || dealing
            {
                c.source().set_filter(cairo::Filter::Bilinear);
            }
            c.paint().unwrap();
            c.restore().unwrap()
        };

        let base = |c: &Context| {
            if g.theme == Theme::Charcoal {
                color(c, 0x132728, 1.);
            } else {
                let pattern = cairo::SurfacePattern::create(&self.felt);
                pattern.set_extend(cairo::Extend::Repeat);
                c.set_source(&pattern).unwrap();
                c.paint().unwrap();
                if g.theme == Theme::Midnight {
                    color(c, 0x172848, 0.72);
                    c.paint().unwrap();
                }
                let shade =
                    cairo::RadialGradient::new(width / 2., 0., 0., width / 2., 0., width * 0.8);
                shade.add_color_stop_rgba(0., 0., 0.6, 0.4, 0.12);
                shade.add_color_stop_rgba(1., 0., 0.04, 0.04, 0.48);
                c.set_source(&shade).unwrap();
            }
            c.paint().unwrap();
            for p in 0..13 {
                let (x, y) = l.anchor(b, Pick(p, 0));
                if p != WASTE {
                    color(c, 0x001613, 0.34);
                    rect(c, x, y, l.w, l.h, 8.);
                    fill(c);
                    color(c, 0x9ee9c1, 0.32);
                    rect(c, x, y, l.w, l.h, 8.);
                    line(c, 2.);
                    if HOME.contains(&p) {
                        pip(c, p - 7, x + l.w / 2., y + l.h / 2., l.w * 0.37)
                    }
                    if p == STOCK && b.piles[STOCK].is_empty() {
                        let (cx, cy) = (x + l.w / 2., y + l.h / 2.);
                        if b.legal(Action::Draw) {
                            recycle_arrow(c, cx, cy, l.w);
                        } else {
                            color(c, 0xb5e1ce, 0.9);
                            text(c, "End", cx, cy, l.w * 0.20);
                        }
                    }
                }
                let n = if let Some(m) = &frame
                    && p == m.dest
                {
                    m.from.piles[p].len()
                } else {
                    b.piles[p].len()
                };
                let exposed = match skip {
                    Some(Pick(q, i)) if q == p => i,
                    _ => n,
                };
                for i in visible(b, p, exposed) {
                    let (x, y) = l.pos(b, Pick(p, i));
                    if dealing && p < 7 {
                        continue;
                    }
                    if let Some(m) = &frame
                        && p < 7
                        && (i < m.from.hidden[p]) != (i < m.to.hidden[p])
                    {
                        let k = ((m.progress - 0.3) / 0.7).clamp(0., 1.);
                        c.save().unwrap();
                        c.translate(x + l.w / 2., y);
                        c.scale((k * PI).cos().abs().max(0.015), 1.);
                        draw(
                            c,
                            p,
                            i,
                            -l.w / 2.,
                            0.,
                            Some(if k < 0.5 {
                                i < m.from.hidden[p]
                            } else {
                                i < m.to.hidden[p]
                            }),
                        );
                        c.restore().unwrap()
                    } else {
                        draw(c, p, i, x, y, None);
                    }
                }
            }
        };
        // GTK can request a complete repaint. Reuse all stationary pixels until
        // the deal, layout, finish or lifted run changes.
        if frame.is_some() || dealing {
            base(c)
        } else {
            let mut cache = self.stationary.borrow_mut();
            if !cache.as_ref().is_some_and(|v| {
                v.layout == l && v.theme == g.theme && v.skip == skip && &v.board == b
            }) {
                let image = ImageSurface::create(
                    cairo::Format::Rgb24,
                    width.ceil() as i32,
                    l.canvas_height.ceil() as i32,
                )
                .unwrap();
                base(&Context::new(&image).unwrap());
                *cache = Some(Layer {
                    layout: l,
                    board: b.clone(),
                    theme: g.theme,
                    skip,
                    image,
                })
            }
            c.set_source_surface(&cache.as_ref().unwrap().image, 0., 0.)
                .unwrap();
            c.paint().unwrap()
        }
        let fly = |src: (f64, f64), dst: Pick, progress: f64, back: bool| {
            let (x, y) = l.pos(b, dst);
            let k = progress.clamp(0., 1.);
            let smooth = k * k * (3. - 2. * k);
            let lift = (PI * k).sin();
            let (u, v) = (
                src.0 + (x - src.0) * smooth,
                src.1 + (y - src.1) * smooth - l.w * 0.14 * lift,
            );
            let flip = back != face_down(b, dst);
            c.save().unwrap();
            c.translate(u + l.w / 2., v + l.h / 2.);
            c.rotate(0.045 * lift);
            if flip {
                c.scale((PI * k).cos().abs().max(0.01), 1.)
            }
            draw(
                c,
                dst.0,
                dst.1,
                -l.w / 2.,
                -l.h / 2.,
                if k < 0.5 { Some(back) } else { None },
            );
            c.restore().unwrap()
        };
        if dealing {
            for i in 0..7 {
                for p in i..7 {
                    let k = (t - deal_order(p, i) as f64 * crate::audio::DEAL_INTERVAL) / 0.20;
                    if k >= 0. && i < b.piles[p].len() {
                        fly(l.pos(b, Pick(STOCK, 0)), Pick(p, i), k, true)
                    }
                }
            }
        }
        if let Some(m) = &frame {
            let p = m.dest;
            let first = m.from.piles[p].len();
            let count = b.piles[p].len() - first;
            for i in first..b.piles[p].len() {
                let n = b.piles[p][i];
                let Some(j) = m.from.piles[m.src].iter().position(|&card| card == n) else {
                    continue;
                };
                let src = Pick(m.src, j);
                let (x, y) = l.pos(m.from, src);
                let delay = if p >= WASTE && count > 1 {
                    0.42 * (i - first) as f64 / (count - 1) as f64
                } else {
                    0.
                };
                let k = if p >= WASTE && count > 1 {
                    (m.progress - delay) / 0.58
                } else {
                    m.progress
                };
                fly(
                    (x + m.offset.0, y + m.offset.1),
                    Pick(p, i),
                    k,
                    face_down(m.from, src),
                )
            }
            return;
        }
        // A tableau pick carries every card beneath it. Destinations and
        // non-tableau picks still highlight just one card or empty slot.
        let bounds = |s @ Pick(p, i): Pick| {
            let (x, y) = l.pos(b, s);
            let (mut left, mut right, mut bottom) = (x, x, y);
            if p < 7 {
                for j in i + 1..b.piles[p].len() {
                    let (u, v) = l.pos(b, Pick(p, j));
                    left = left.min(u);
                    right = right.max(u);
                    bottom = bottom.max(v);
                }
            }
            (left, y, right - left + l.w, bottom - y + l.h)
        };
        let glow = |s| {
            let (x, y, w, h) = bounds(s);
            color(c, 0xffb82c, 1.);
            rect(c, x - 2., y - 2., w + 4., h + 4., 9.);
            line(c, 3.)
        };
        let destination = |p| glow(b.top(p).unwrap_or(Pick(p, 0)));
        if f.drag.is_none() {
            if let Some(s) = f.hover
                && b.selectable(s)
            {
                let (x, y, w, h) = bounds(s);
                color(c, 0xffdb80, 0.15);
                rect(c, x, y, w, h, 8.);
                fill(c)
            }
            if let Some(s) = f.selected {
                glow(s)
            }
        }
        match f.hint {
            Some(Action::Move(s, d)) => {
                glow(s);
                destination(d);
            }
            Some(Action::Draw) => glow(Pick(STOCK, 0)),
            None => {}
        }

        if let (Some(s @ Pick(p, j)), Some((dx, dy))) = (f.selected, f.drag) {
            let a = f.bounce.map_or(1., |start| {
                (1. - start.elapsed().as_secs_f64() / 0.15).max(0.).powi(3)
            });
            let (x, y) = l.pos(b, s);
            let (_, bottom) = l.pos(b, b.top(p).unwrap());
            if let Some(d) = l.target(b, s, dx, dy) {
                destination(d)
            }
            for pad in [8., 4., 1.] {
                color(c, 0x000708, 0.14);
                rect(
                    c,
                    x + dx * a - pad + 4.,
                    y + dy * a - pad + 8.,
                    l.w + pad * 2.,
                    bottom - y + l.h + pad * 2.,
                    10.,
                );
                fill(c);
            }
            for i in j..b.piles[p].len() {
                let (x, y) = l.pos(b, Pick(p, i));
                draw(c, p, i, x + dx * a, y + dy * a, None)
            }
        }
        if b.won() && frame.is_none() {
            victory::paint(c, g, l, t, |p, i| draw(c, p, i, -l.w / 2., -l.h / 2., None));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hit_test_tracks_resize_and_waste() {
        let mut b = Board::deal(
            &(0..52).collect::<Vec<_>>(),
            Mode {
                three: true,
                vegas: false,
            },
        );
        b.apply(Action::Draw);
        for (w, h) in [(810., 420.), (1000., 600.), (1500., 900.)] {
            let l = Layout::new(w, h);
            for p in 0..13 {
                let s = b.top(p).unwrap_or(Pick(p, 0));
                let (x, y) = l.pos(&b, s);
                assert!(x >= 0. && x + l.w <= w && y + l.h <= h);
                assert_eq!(l.hit(&b, x + l.w / 2., y + l.h / 2.), Some(s))
            }
        }
    }
    #[test]
    fn standard_back_has_gold_lily_below_tower() {
        let art = Art::new();
        let gold_pixels = |alternate| {
            let mut image = ImageSurface::create(cairo::Format::ARgb32, 100, 140).unwrap();
            art.card(&Context::new(&image).unwrap(), None, alternate);
            let pixels = image.data().unwrap();
            pixels.as_chunks::<400>().0[86..120]
                .iter()
                .flat_map(|row| row.as_chunks::<4>().0[15..85].iter())
                .filter(|px| px[2] > 155 && px[1] > 105 && px[0] < 125)
                .count()
        };
        assert!(gold_pixels(false) > 300);
        assert!(gold_pixels(false) > gold_pixels(true) * 2);
    }

    #[test]
    fn render_full_deck_and_all_finishes() {
        let art = Art::new();
        let canvas = ImageSurface::create(cairo::Format::ARgb32, 1000, 600).unwrap();
        let c = Context::new(&canvas).unwrap();
        for card in 0..52 {
            art.card(&c, Some(card), false)
        }
        let mut g = Game::new(Mode {
            three: true,
            vegas: true,
        });
        g.play(Action::Draw);
        for theme in [Theme::Emerald, Theme::Midnight, Theme::Charcoal] {
            g.theme = theme;
            art.paint(&c, &g, Layout::new(1000., 600.), &Focus::default(), 1.)
        }
        assert!(canvas.status().is_ok())
    }
}

#[test]
#[ignore = "timing probe for release builds"]
fn drag_cost() {
    let mut g = Game::new(Mode::default());
    g.board = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    let art = Art::new();
    let surface = ImageSurface::create(cairo::Format::ARgb32, 960, 540).unwrap();
    let c = Context::new(&surface).unwrap();
    let l = Layout::new(960., 540.);
    let mut f = Focus {
        selected: Some(Pick(0, 0)),
        ..Default::default()
    };
    let mut times = Vec::new();
    for i in 0..210 {
        f.drag = Some(((i * 3) as f64, 77.));
        let now = std::time::Instant::now();
        art.paint(&c, &g, l, &f, 1.);
        if i >= 10 {
            times.push(now.elapsed().as_micros());
        }
    }
    times.sort();
    println!("drag draw median {} us, p95 {} us", times[100], times[189]);
}

#[test]
fn selection_outlines_the_run_without_crossing_the_last_card() {
    let mut g = Game::new(Mode::default());
    g.board.piles[0] = vec![7, 19, 5]; // black eight, red seven, black six
    let l = Layout::new(910., 560.);
    let art = Art::new();
    let render = |selected| {
        let image = ImageSurface::create(cairo::Format::Rgb24, 910, 560).unwrap();
        let focus = Focus {
            selected,
            ..Default::default()
        };
        art.paint(&Context::new(&image).unwrap(), &g, l, &focus, 2.);
        image.take_data().unwrap().to_vec()
    };
    let plain = render(None);
    for i in 0..3 {
        let pick = Pick(0, i);
        let selected = render(Some(pick));
        let (x, y) = l.pos(&g.board, pick);
        let (_, last) = l.pos(&g.board, Pick(0, 2));
        let changed = |row: f64| {
            let offset = (row as usize * 910 + (x + l.w / 2.) as usize) * 4;
            selected[offset..offset + 4] != plain[offset..offset + 4]
        };
        assert!(changed(y - 2.));
        assert!(changed(last + l.h + 2.));
        if i < 2 {
            assert!(!changed(y + l.h + 2.));
        }
    }
}

#[test]
fn overlap_respects_legality_even_with_pointer_outside() {
    let mut b = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    b.piles[0] = vec![7];
    b.piles[1] = vec![21];
    b.hidden[1] = 0;
    let l = Layout::new(960., 560.);
    let s = Pick(0, 0);
    assert_eq!(l.target(&b, s, l.pitch + 0.55 * l.w, 0.), Some(1));
    b.piles[1] = vec![8];
    assert_eq!(l.target(&b, s, l.pitch, 0.), None);
    assert_eq!(l.target(&b, s, 0., 570.), None);
}

#[test]
fn stock_arrow_only_appears_when_recycling_is_available() {
    let mut g = Game::new(Mode::default());
    while !g.board.piles[STOCK].is_empty() {
        assert!(g.play(Action::Draw));
    }
    let l = Layout::new(900., 560.);
    let (x, y) = l.anchor(&g.board, Pick(STOCK, 0));
    let (cx, cy) = (x + l.w / 2., y + l.h / 2.);
    let art = Art::new();
    let has_arc = |game: &Game| {
        let image = ImageSurface::create(cairo::Format::Rgb24, 900, 560).unwrap();
        art.paint(
            &Context::new(&image).unwrap(),
            game,
            l,
            &Focus::default(),
            6.,
        );
        let pixels = image.take_data().unwrap();
        // Sample the top of the arc, above the terminal "End" label.
        let i = ((cy - 0.18 * l.w) as usize * 900 + cx as usize) * 4;
        pixels[i + 1] > 120
    };
    assert!(has_arc(&g));
    assert_eq!(l.hit(&g.board, cx, cy), Some(Pick(STOCK, 0)));
    assert!(g.play(Action::Draw));
    g.undo();
    g.board.pass = 3;
    assert!(!has_arc(&g));
    g.board.mode.three = true;
    assert!(has_arc(&g));
    g.board.piles[WASTE].clear();
    assert!(!has_arc(&g));
}

#[test]
fn deal_draw_recycle_and_reverse_frames() {
    use crate::audio::Cue;
    let indices: Vec<_> = (0..7)
        .flat_map(|i| (i..7).map(move |p| deal_order(p, i)))
        .collect();
    assert_eq!(indices, (0..28).collect::<Vec<_>>());
    let art = Art::new();
    let surface = ImageSurface::create(cairo::Format::ARgb32, 900, 520).unwrap();
    let c = Context::new(&surface).unwrap();
    let l = Layout::new(900., 520.);
    for three in [false, true] {
        let mut g = Game::new(Mode {
            three,
            vegas: false,
        });
        art.paint(&c, &g, l, &Focus::default(), 0.53);
        for cycle in 0..2 {
            if cycle == 1 {
                while !g.board.piles[STOCK].is_empty() {
                    g.play(Action::Draw);
                }
            }
            g.play(Action::Draw);
            for reverse in [false, true] {
                let mut flight = Flight::new(&g, reverse, None).unwrap();
                if cycle == 1 {
                    assert!(matches!(flight.cue(), Cue::Recycle))
                } else {
                    assert!(matches!(flight.cue(),Cue::Draw(n) if n==g.board.mode.count()))
                }
                flight.start -= std::time::Duration::from_secs_f64(flight.duration() * 0.5);
                let focus = Focus {
                    flight: Some(flight),
                    ..Default::default()
                };
                art.paint(&c, &g, l, &focus, 5.);
            }
        }
    }
    assert!(surface.status().is_ok())
}

#[test]
fn lifting_draw_one_reveals_the_exact_previous_face() {
    let art = Art::new();
    let l = Layout::new(960., 560.);
    let mut game = Game::new(Mode::default());
    game.board = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    let crop = |g: &Game, f: &Focus| {
        let mut image = ImageSurface::create(cairo::Format::ARgb32, 960, 560).unwrap();
        art.paint(&Context::new(&image).unwrap(), g, l, f, 2.);
        let (x, y) = l.anchor(&g.board, Pick(WASTE, 0));
        let mut pixels = Vec::new();
        for line in image
            .data()
            .unwrap()
            .chunks(960 * 4)
            .skip(y as usize)
            .take(l.h as usize)
        {
            pixels.extend_from_slice(&line[x as usize * 4..(x + l.w) as usize * 4]);
        }
        pixels
    };
    let mut previous = crop(&game, &Focus::default());
    for _ in 0..8 {
        assert!(game.play(Action::Draw));
        let top = game.board.top(WASTE);
        let normal = crop(&game, &Focus::default());
        assert!(normal != previous);
        let lifted = Focus {
            selected: top,
            drag: Some((250., 75.)),
            ..Default::default()
        };
        assert!(crop(&game, &lifted) == previous);
        assert!(crop(&game, &Focus::default()) == normal);
        previous = normal;
    }
}
#[test]
fn draw_three_exposes_older_cards_singly_until_next_draw() {
    let mut game = Game::new(Mode {
        three: true,
        vegas: false,
    });
    let l = Layout::new(960., 560.);
    let fan = |b: &Board| visible(b, WASTE, b.piles[WASTE].len());
    // Three cards, three aces, then a partial draw of two more cards.
    game.board.piles[STOCK] = vec![4, 3, 26, 13, 0, 1, 2, 10];
    assert!(game.play(Action::Draw));
    assert!(game.play(Action::Draw));
    assert_eq!(fan(&game.board), 3..6);
    let second = l.pos(&game.board, Pick(WASTE, 4));
    assert_eq!(visible(&game.board, WASTE, 5), 3..5);
    assert!(game.play(Action::Move(Pick(WASTE, 5), 9)));
    assert_eq!(fan(&game.board), 3..5);
    assert_eq!(second, l.pos(&game.board, Pick(WASTE, 4)));
    game.undo();
    assert_eq!(fan(&game.board), 3..6);
    game.redo();
    assert_eq!(fan(&game.board), 3..5);
    assert!(game.play(Action::Move(Pick(WASTE, 4), 8)));
    assert_eq!(fan(&game.board), 3..4);
    // Lifting the last card should already show just one older card.
    assert_eq!(visible(&game.board, WASTE, 3), 2..3);
    assert!(game.play(Action::Move(Pick(WASTE, 3), 7)));
    assert_eq!(fan(&game.board), 2..3);
    game.undo();
    assert_eq!(fan(&game.board), 3..4);
    game.redo();
    assert_eq!(fan(&game.board), 2..3);
    assert!(game.play(Action::Move(Pick(WASTE, 2), 7)));
    assert_eq!(fan(&game.board), 1..2);
    assert!(game.play(Action::Draw));
    assert_eq!(fan(&game.board), 2..4);
    assert!(game.play(Action::Draw));
    assert_eq!(fan(&game.board), 0..0);
    assert!(game.play(Action::Draw));
    assert_eq!(fan(&game.board), 0..3);
}

#[test]
fn pile_offsets_are_repeatable_and_match_hit_testing() {
    let mut b = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    for _ in 0..6 {
        b.apply(Action::Draw);
    }
    let top = b.top(WASTE).unwrap();
    let l = Layout::new(960., 560.);
    let (x, y) = l.pos(&b, top);
    assert_ne!((x, y), l.pos(&b, Pick(WASTE, 4)));
    assert_eq!(l.hit(&b, x + l.w / 2., y + l.h / 2.), Some(top));
    assert_eq!(l.pos(&b, top), (x, y));
    assert!(!b.selectable(Pick(WASTE, 4)));
}

#[test]
fn long_runs_pack_the_middle_and_keep_every_card_selectable() {
    let mut b = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    for l in [Layout::new(910., 459.), Layout::new(800., 720.)] {
        for down in 0..=6 {
            b.hidden[6] = down;
            for up in 1..=13 {
                b.piles[6] = (0..(down + up) as u8).collect();
                let y = |i| l.pos(&b, Pick(6, i)).1;
                let last = down + up - 1;
                assert!(y(last) + l.h < l.height);
                if down > 0 {
                    assert!(y(down) - y(down - 1) >= 0.089 * l.w);
                }
                for i in 0..last {
                    let (x, top) = l.pos(&b, Pick(6, i));
                    assert_eq!(
                        l.hit(&b, x + l.w / 2., (top + y(i + 1)) / 2.),
                        Some(Pick(6, i))
                    );
                }
                if up == 12 && down == 0 && l.height < 5. * l.w {
                    let mid = y(6) - y(5);
                    assert!(y(1) - y(0) > mid * 1.5);
                    assert!(y(last) - y(last - 1) > mid * 1.5);
                }
            }
        }
    }
}

#[test]
fn fresh_deal_shows_a_narrow_strip_of_each_back() {
    let b = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    let l = Layout::new(910., 459.);
    for p in 1..7 {
        let y = |i| l.pos(&b, Pick(p, i)).1;
        for i in 0..p {
            let gap = (y(i + 1) - y(i)) / l.w;
            assert!((0.089..=0.111).contains(&gap));
        }
    }
}

#[test]
fn table_extends_under_actions_but_cards_stop_above_them() {
    let layout = Layout::with_actions(910., 560., 50.);
    let mut g = Game::new(Mode::default());
    g.board = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    let art = Art::new();
    let mut canvas = ImageSurface::create(cairo::Format::ARgb32, 910, 560).unwrap();
    art.paint(
        &Context::new(&canvas).unwrap(),
        &g,
        layout,
        &Focus::default(),
        2.,
    );
    let pixels = canvas.data().unwrap();
    // The empty space above and behind the controls is one continuous color.
    let background = &pixels[..4];
    assert!(background[..3].iter().all(|v| (1..95).contains(v)));
    assert!(
        pixels[450 * 910 * 4..]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel == background)
    );
    assert_eq!(layout.hit(&g.board, 455., 535.), None);
    for p in 0..7 {
        let (_, y) = layout.pos(&g.board, g.board.top(p).unwrap());
        assert!(y + layout.h < 510.);
    }
}

#[test]
fn only_tens_use_the_smaller_corner_font() {
    let art = Art::new();
    let canvas = ImageSurface::create(cairo::Format::ARgb32, 100, 140).unwrap();
    let c = Context::new(&canvas).unwrap();
    for card in 0..52 {
        art.card(&c, Some(card), false);
        let expected = if rank(card) == 10 { 20. } else { 22. };
        assert_eq!(c.font_matrix().xx(), expected, "card {card}");
        assert_eq!(c.font_matrix().yy(), expected, "card {card}");
    }
}

#[test]
fn overlap_preserves_full_size_corner_art() {
    let mut game = Game::new(Mode::default());
    game.board = Board::deal(&(0..52).collect::<Vec<_>>(), Mode::default());
    let layout = Layout::new(910., 510.);
    let art = Art::new();
    let corner = |g: &Game| {
        let mut canvas = ImageSurface::create(cairo::Format::ARgb32, 910, 510).unwrap();
        art.paint(
            &Context::new(&canvas).unwrap(),
            g,
            layout,
            &Focus::default(),
            2.,
        );
        let (x, y) = layout.pos(&g.board, Pick(0, 0));
        let mut pixels = Vec::new();
        for row in canvas
            .data()
            .unwrap()
            .chunks(910 * 4)
            .skip(y as usize)
            .take(17)
        {
            pixels.extend_from_slice(&row[x as usize * 4..(x as usize + 36) * 4]);
        }
        pixels
    };
    game.board.piles[0] = vec![9];
    let ten = corner(&game);
    game.board.piles[0].extend([21, 7, 19, 5, 17, 3, 15, 1]);
    assert!(ten == corner(&game));

    game.board.piles[0] = vec![12];
    let full = corner(&game);
    game.board.piles[0].extend([24, 10, 22, 8, 20, 6, 18, 4]);
    assert!(full == corner(&game));
}
