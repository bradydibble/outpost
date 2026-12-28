use super::*;

pub const WIN_TIME: f64 = 5.5;
const GOLD: u32 = 0xffce77;
const IVORY: u32 = 0xfff5d6;
const COLORS: [u32; 4] = [0x57e5d2, GOLD, 0xff8261, IVORY];

fn ease(t: f64) -> f64 {
    let u = t.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

// A ring of bright tips with ballistic trails and a second, slower inner bloom.
fn burst(c: &Context, x: f64, y: f64, radius: f64, age: f64, seed: usize) {
    if !(0.0..1.0).contains(&age) {
        return;
    }
    c.save().unwrap();
    c.translate(x, y);
    let fade = 1. - ease((age - 0.35) / 0.65);
    let r = radius * (0.15 + age);
    let glow = cairo::RadialGradient::new(0., 0., 0., 0., 0., r);
    glow.add_color_stop_rgba(0., 1., 0.88, 0.48, 0.9 * (1. - age).powi(5));
    glow.add_color_stop_rgba(1., 1., 0.44, 0.08, 0.);
    c.set_source(&glow).unwrap();
    c.arc(0., 0., r, 0., TAU);
    fill(c);
    let mut rng = fastrand::Rng::with_seed(195 + seed as u64);
    for i in 0..64 {
        let a = TAU * (i as f64 + rng.f64()) / 64.;
        let speed = radius * (0.52 + 0.52 * rng.f64()) * if i % 3 == 0 { 0.55 } else { 1. };
        let point = |t: f64| {
            let d = speed * (1. - (-3.8 * t).exp());
            (a.cos() * d, a.sin() * d + radius * 0.52 * t * t)
        };
        let (u, v) = point((age - 0.11).max(0.));
        let (px, py) = point(age);
        let glitter = 0.5 + 0.5 * (age * 31. + a * 13.).sin();
        c.set_line_width(4.);
        color(c, COLORS[seed % 3], 0.22 * fade);
        c.move_to(u, v);
        c.line_to(px, py);
        c.stroke().unwrap();
        color(
            c,
            COLORS[if i % 4 == 0 { 3 } else { seed % 3 }],
            fade * (0.4 + glitter * 0.6),
        );
        c.set_line_width(1.6);
        c.move_to(u, v);
        c.line_to(px, py);
        c.stroke().unwrap();
        let size = fade * (1. + glitter * if i % 4 == 0 { 5. } else { 1. });
        color(c, IVORY, fade);
        c.move_to(px - size, py);
        c.line_to(px + size, py);
        c.move_to(px, py - size);
        c.line_to(px, py + size);
        c.stroke().unwrap();
    }
    c.restore().unwrap();
}

pub(super) fn paint(c: &Context, g: &Game, l: Layout, t: f64, draw: impl Fn(usize, usize)) {
    let width = l.edge * 2. + 6. * l.pitch + l.w;
    let h = l.height;
    c.save().unwrap();
    c.rectangle(0., 0., width, h);
    c.clip();
    color(c, 0x041316, ease(t / 0.85));
    c.paint().unwrap();
    if t < WIN_TIME {
        for p in HOME {
            let (x, y) = l.pos(&g.board, Pick(p, 12));
            burst(
                c,
                x + l.w / 2.,
                y + l.h / 2.,
                l.w * 1.45,
                t - (p - 7) as f64 * 0.14,
                p,
            );
        }
        // Throw the Kings first. Use the same gravity before and after impact
        // and reflect horizontal travel at the side rails.
        for i in 0..52 {
            let age = t - i as f64 * 0.046;
            if !(0.0..1.65).contains(&age) {
                continue;
            }
            let p = 7 + i % 4;
            let rank_index = 12 - i / 4;
            let (x, y) = l.pos(&g.board, Pick(p, rank_index));
            let mut rng = fastrand::Rng::with_seed(117 + i as u64);
            let vx = (0.26 + 0.65 * rng.f64())
                * if p == 7 || p == 8 || rng.bool() {
                    -1.
                } else {
                    1.
                };
            let launch = 0.35 + 0.55 * rng.f64();
            let floor = h - l.h / 2.;
            let drop = (floor - y - l.h / 2.) / h;
            let impact = (launch * launch + 8. * drop).sqrt();
            let after = age - (launch + impact) / 4.;
            let cy = if after < 0. {
                y + l.h / 2. + h * age * (2. * age - launch)
            } else {
                floor + h * after * (2. * after - 0.52 * impact)
            };
            let span = width - l.w;
            let cx = width - l.w / 2. - ((x + age * width * vx).rem_euclid(2. * span) - span).abs();
            let scale = 1. - ease((age - 1.22) / 0.43);
            c.save().unwrap();
            c.translate(cx, cy);
            c.rotate(age * vx * 4.5);
            c.scale(scale.max(0.001), scale.max(0.001));
            draw(p, rank_index);
            c.restore().unwrap();
        }
        for (i, (x, y, start)) in [
            (0.18, 0.45, 0.85),
            (0.82, 0.62, 1.35),
            (0.43, 0.3, 1.9),
            (0.68, 0.48, 2.38),
            (0.27, 0.55, 2.9),
            (0.5, 0.38, 3.25),
            (0.16, 0.33, 3.92),
            (0.84, 0.33, 3.92),
            (0.5, 0.28, 4.45),
        ]
        .into_iter()
        .enumerate()
        {
            burst(c, width * x, h * y, h * 0.32, t - start, i);
        }
    }
    let reveal = ease((t - 2.85) / 0.68);
    if reveal > 0. {
        c.translate(width / 2., h * 0.385);
        let radius = l.w * 2.15;
        let halo = cairo::RadialGradient::new(0., 0., 0., 0., 0., radius);
        halo.add_color_stop_rgba(0., 1., 0.67, 0.14, 0.53 * reveal);
        halo.add_color_stop_rgba(1., 1., 0.65, 0.2, 0.);
        c.set_source(&halo).unwrap();
        c.arc(0., 0., radius, 0., TAU);
        fill(c);
        for i in 0..4 {
            let f = ease((t - 2.85 - i as f64 * 0.12) / 0.6);
            if f == 0. {
                continue;
            }
            c.save().unwrap();
            c.translate(0., l.w * 1.28);
            c.rotate((i as f64 - 1.5) * 0.39 * f);
            c.translate(0., -l.w * 1.28 * f);
            c.scale(f, f);
            draw(7 + i, 0);
            c.restore().unwrap();
        }
        let alpha = ease((t - 3.48) / 0.44);
        let y = h * 0.33;
        color(c, GOLD, alpha);
        text(c, "Deal won!", 0., y, l.w * 0.54);
        for side in [-1., 1.] {
            c.move_to(side * l.w * 1.78, y);
            c.line_to(side * l.w * 2.52, y);
            c.set_line_width(1.5);
            c.stroke().unwrap();
            pip(c, 3, side * l.w * 2.65, y, l.w * 0.13);
        }
        color(c, IVORY, alpha);
        text(
            c,
            &format!(
                "{} moves   ·   {}:{:02}",
                g.moves(),
                g.seconds / 60,
                g.seconds % 60
            ),
            0.,
            y + h * 0.117,
            l.w * 0.22,
        );
    }
    c.restore().unwrap();
}

#[test]
fn celebration_settles_without_changing_the_winning_deal() {
    let mut g = Game::new(Mode::default());
    g.board.piles = Default::default();
    for p in HOME {
        let ace = ((p - 7) * 13) as u8;
        g.board.piles[p] = (ace..ace + 13).collect();
    }
    let before = g.board.clone();
    let art = Art::new();
    let render = |t: f64| {
        let image = ImageSurface::create(cairo::Format::Rgb24, 900, 560).unwrap();
        art.paint(
            &Context::new(&image).unwrap(),
            &g,
            Layout::with_actions(900., 560., 0.),
            &Focus::default(),
            t,
        );
        image.take_data().unwrap().to_vec()
    };
    assert_ne!(render(0.4), render(1.8));
    assert_ne!(render(4.2), render(WIN_TIME));
    let result = render(WIN_TIME);
    assert_eq!(result, render(12.));
    // The winning backdrop continues right through the former action row.
    assert_eq!(&result[..4], &result[result.len() - 4..]);
    assert_eq!(g.board, before);
}

#[test]
fn recorded_win_frames_are_independent_and_preserve_the_parent_context() {
    let mut g = Game::new(Mode::default());
    g.board.piles = Default::default();
    for p in HOME {
        let ace = ((p - 7) * 13) as u8;
        g.board.piles[p] = (ace..ace + 13).collect();
    }
    let art = Art::new();
    let l = Layout::new(900., 560.);
    let recording = cairo::RecordingSurface::create(cairo::Content::ColorAlpha, None).unwrap();
    let parent = Context::new(&recording).unwrap();
    parent.translate(4., 8.);
    parent.rectangle(0., 0., 900., 560.);
    parent.clip();
    let matrix = parent.matrix();
    let clip = parent.clip_extents().unwrap();
    art.paint(&parent, &g, l, &Focus::default(), 1.2);
    assert_eq!(parent.matrix(), matrix);
    assert_eq!(parent.clip_extents().unwrap(), clip);
    let replay = || {
        let image = ImageSurface::create(cairo::Format::ARgb32, 920, 580).unwrap();
        {
            let c = Context::new(&image).unwrap();
            c.set_source_surface(&recording, 0., 0.).unwrap();
            c.paint().unwrap();
        }
        image.take_data().unwrap().to_vec()
    };
    let before = replay();
    for t in [0., 0.2, 2.8, 3.48, 4.9, WIN_TIME, 20.] {
        let image = ImageSurface::create(cairo::Format::ARgb32, 900, 560).unwrap();
        art.paint(&Context::new(&image).unwrap(), &g, l, &Focus::default(), t);
        assert!(image.status().is_ok());
    }
    assert_eq!(before, replay());
    assert!(parent.status().is_ok());
}
