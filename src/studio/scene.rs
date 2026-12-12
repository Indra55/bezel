use super::term::*;
use std::f32::consts::TAU;

pub fn ease(v: f32) -> f32 {
    let a = v.clamp(0., 1.);
    a * a * (3. - 2. * a)
}
#[derive(Clone, Copy, Default)]
struct Rgb(f32, f32, f32);
const FIRE: Rgb = Rgb(255., 123., 57.);
const SKY: Rgb = Rgb(202., 212., 226.);
const HOT: Rgb = Rgb(255., 221., 177.);
const BASE: Rgb = Rgb(12., 14., 18.);
impl Rgb {
    // Limit the glass and metal to a shared sprite palette. A small ordered
    // dither breaks up the transitions without crawling noise between frames.
    fn palette(self, x: usize, y: usize) -> Self {
        const METAL: [Rgb; 10] = [
            Rgb(6., 7., 12.),
            BASE,
            Rgb(25., 25., 38.),
            Rgb(37., 37., 55.),
            Rgb(51., 52., 75.),
            Rgb(68., 70., 97.),
            Rgb(86., 91., 123.),
            Rgb(121., 131., 164.),
            Rgb(167., 179., 200.),
            Rgb(230., 227., 215.),
        ];
        const COPPER: [Rgb; 7] = [
            Rgb(47., 30., 38.),
            Rgb(89., 42., 42.),
            Rgb(152., 66., 43.),
            Rgb(208., 87., 44.),
            Rgb(254., 134., 60.),
            Rgb(255., 188., 92.),
            Rgb(255., 237., 172.),
        ];
        let d = ([0., 2., 3., 1.][x % 2 + 2 * (y % 2)] - 1.5) * 0.17;
        if self.0 > self.2 + 10. {
            let k = (self.0 * 0.018 + self.1 * 0.008 - 0.66 + d)
                .round()
                .clamp(0., 6.);
            return COPPER[k as usize];
        }
        let value = (self.0 + self.1 + self.2) / 3.;
        if value < 17. {
            return if value < 9. { METAL[0] } else { BASE };
        }
        let k = if value < 75. {
            (value - 17.) / 12. + 1.6
        } else {
            6.4 + (value - 75.) / 49.
        };
        METAL[(k + d).round().min(9.) as usize]
    }

    fn scale(self, t: f32) -> Self {
        Self(self.0 * t, self.1 * t, self.2 * t)
    }
    fn add(self, c: Self) -> Self {
        Self(self.0 + c.0, self.1 + c.1, self.2 + c.2)
    }
    fn mix(self, c: Self, t: f32) -> Self {
        self.scale(1. - t).add(c.scale(t))
    }
    fn pack(self) -> Color {
        ((self.0 as u8 as u32) << 16) | ((self.1 as u8 as u32) << 8) | self.2 as u8 as u32
    }
}
struct Canvas {
    w: usize,
    h: usize,
    pixels: Vec<Rgb>,
}
impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            pixels: vec![BASE; w * h],
        }
    }
    fn draw(&self, screen: &mut Screen, x: usize, y: usize) {
        for j in 0..self.h / 2 {
            for i in 0..self.w {
                let p = j * 2 * self.w + i;
                screen.put(
                    x + i,
                    y + j,
                    '▀',
                    self.pixels[p].pack(),
                    self.pixels[p + self.w].pack(),
                    false,
                );
            }
        }
    }
}
const F: f32 = 6.5;
struct Camera {
    cx: f32,
    cy: f32,
    zoom: f32,
    s: f32,
    c: f32,
    st: f32,
    ct: f32,
}
impl Camera {
    fn project(&self, x: f32, y: f32, z: f32) -> (f32, f32) {
        let u = self.c * x - self.s * y;
        let v = self.s * x + self.c * y;
        let scale = self.zoom * F / (F - v * self.st - z * self.ct);
        (
            self.cx + scale * u,
            self.cy + scale * (v * self.ct - z * self.st),
        )
    }
    // Invert the perspective transform for a ray hitting the plane at height z.
    fn plane(&self, u: f32, v: f32, z: f32) -> (f32, f32) {
        let b = (v + z * (self.st - v * self.ct / F)) / (self.ct + v * self.st / F);
        let a = u * (1. - (b * self.st + z * self.ct) / F);
        (a * self.c + b * self.s, b * self.c - a * self.s)
    }
}
fn rounded(x: f32, y: f32) -> f32 {
    let a = x.abs() - 0.86;
    let b = y.abs() - 0.52;
    0.14 - a.max(b).min(0.) - (a.max(0.).powi(2) + b.max(0.).powi(2)).sqrt()
}
pub struct Scene {
    pub time: f32,
    pub cycle: f32,
    pub yaw: f32,
    pub tilt: f32,
    pub split: f32,
    pub enter: f32,
    pub edges: [f32; 4],
    pub edge: usize,
    pub fingers: usize,
    pub gesture: usize,
    pub action: usize,
    pub complete: bool,
}
impl Scene {
    fn sample(&self, cam: &Camera, u: f32, v: f32, reflection: f32) -> (Rgb, bool) {
        let sep = self.split * 0.43;
        let mut glow = 0.;
        let mut refine = false;
        let aa = 1.8 / cam.zoom;
        // Stack a chamfered glass cover, copper sensor and milled chassis.
        for (layer, z, depth, inset) in [
            (0, sep, 0.038, 0.016),
            (1, -0.042, 0.022, 0.031),
            (2, -0.066 - sep, 0.087, 0.),
        ] {
            let (x, y) = cam.plane(u, v, z);
            let d = rounded(x, y) - inset;
            refine |= d.abs() < 0.045 + aa;
            if d < -0.42 {
                continue;
            }
            let side = if d < 0. {
                let (bx, by) = cam.plane(u, v, z - depth);
                let lower = rounded(bx, by) - inset;
                refine |= lower.abs() < aa;
                if lower >= 0. {
                    Some(-d / (lower - d))
                } else {
                    None
                }
            } else {
                None
            };
            let light = if layer == 0 {
                let weights = [1. + x, 1. - x, 0.66 + y, 0.66 - y];
                let mut edge = 0.;
                for (w, f) in weights.into_iter().zip(self.edges) {
                    edge += f * ease(1. - w / 0.15);
                }
                glow = edge * ease(1. + d / 0.13);
                edge
            } else {
                0.
            };
            if d < 0. && side.is_none() {
                continue;
            }
            // Two softboxes in world space and a narrow highlight on the corner radii.
            let band = x + 0.57 * y - reflection;
            let key = ease(1. - (band + 0.62).abs() / 1.16);
            let rim = ease(1. - (band - 0.76).abs() / 0.42);
            let corner = ease((x.abs() - 0.83) * 7.) * ease((y.abs() - 0.50) * 7.);
            let metal = 0.24 + 0.39 * key + 0.22 * rim + 0.31 * corner;
            if let Some(t) = side {
                let rgb = match layer {
                    0 => SKY
                        .scale(metal * (0.32 - 0.18 * t))
                        .add(FIRE.scale(light * (0.57 - 0.43 * t))),
                    1 => Rgb(15., 13., 12.).add(FIRE.scale(self.split * 0.23)),
                    _ => {
                        let bevel = if t < 0.14 {
                            1.35
                        } else if t > 0.82 {
                            0.20
                        } else {
                            0.76 - 0.26 * t
                        };
                        SKY.scale(metal * bevel).add(FIRE.scale(glow * 0.083))
                    }
                };
                return (rgb, true);
            }
            if layer == 2 {
                let base = SKY.scale(0.115 + 0.12 * key + 0.042 * rim);
                let lip = ease(1. - d / 0.027);
                return (
                    base.mix(SKY.scale(metal * 1.42), lip)
                        .add(FIRE.scale(glow * 0.23)),
                    refine,
                );
            }
            if layer == 1 {
                // A regular electrode lattice with a travelling readout.
                let freq = 3.2;
                let trace = ((x * freq).round() - x * freq)
                    .abs()
                    .min(((y * freq).round() - y * freq).abs());
                let scan = ease(1. - (x - reflection * 2.).abs() / 0.65);
                let line = ease((0.14 - trace) / 0.11);
                let copper = if d < 0.012 {
                    0.86
                } else {
                    0.10 + 0.14 * key + line * (0.40 + 0.27 * scan)
                };
                return (Rgb(29., 19., 16.).add(FIRE.scale(copper)), true);
            }
            let glass =
                Rgb(24., 26., 31.).add(SKY.scale(0.045 + 0.145 * key + 0.059 * rim - 0.048 * y));
            let highlight = ease(1. - d / 0.013);
            let mut surface = glass.mix(SKY.scale(metal * 1.27), highlight);
            let strip = ease(1. - ((d - 0.019) / 0.018_f32.max(0.54 / cam.zoom)).abs());
            surface = surface
                .add(FIRE.scale(light * (0.17 + strip * 0.76)))
                .add(HOT.scale(strip * light * 0.27));
            return (surface, refine);
        }
        let (gx, gy) = cam.plane(u, v, -0.30 - sep);
        let shadow = ease((rounded(gx, gy) + 0.26) / 0.49);
        (
            BASE.scale(1. - shadow * 0.84).add(FIRE.scale(glow * 0.077)),
            refine,
        )
    }

    fn paint(&self, can: &mut Canvas, graphics: bool) {
        let (w, h) = (can.w as f32, can.h as f32);
        let (s, c) = self.yaw.sin_cos();
        let (st, ct) = self.tilt.sin_cos();
        let zoom = (w * 0.357)
            .min(h / (2.18 + 0.65 * self.split + 0.54 * (s.abs() - 0.42).max(0.)))
            * (0.88 + 0.12 * self.enter);
        let cam = Camera {
            cx: w * 0.5,
            cy: h * 0.456 + zoom * 0.012 * (self.time * 1.25).sin(),
            zoom,
            s,
            c,
            st,
            ct,
        };
        let reflection = 0.44 * s + 0.18 * (self.time * 0.84).sin();
        for j in 0..can.h {
            for i in 0..can.w {
                let u = (i as f32 - cam.cx) / zoom;
                let v = (j as f32 - cam.cy) / zoom;
                let (mut rgb, refine) = self.sample(&cam, u, v, reflection);
                if refine || !graphics {
                    // Supersample silhouette and specular edges, where motion aliases most.
                    let n = if graphics { 2 } else { 5 };
                    rgb = Rgb::default();
                    for iy in 0..n {
                        for ix in 0..n {
                            let du = ((ix as f32 + 0.5) / n as f32 - 0.5) / zoom;
                            let dv = ((iy as f32 + 0.5) / n as f32 - 0.5) / zoom;
                            rgb = rgb.add(self.sample(&cam, u + du, v + dv, reflection).0);
                        }
                    }
                    rgb = rgb.scale(1. / (n * n) as f32);
                }
                can.pixels[j * can.w + i] = BASE.mix(rgb, self.enter);
            }
        }
        for (i, p) in can.pixels.iter_mut().enumerate() {
            *p = p.palette(i % can.w, i / can.w);
        }
        self.sprites(can, &cam);
        self.contacts(can, &cam, self.split * 0.43);
    }

    fn sprites(&self, can: &mut Canvas, cam: &Camera) {
        let (w, h) = (can.w as f32, can.h as f32);
        for (i, (fx, fy)) in [
            (0.12, 0.23),
            (0.82, 0.12),
            (0.86, 0.76),
            (0.19, 0.87),
            (0.94, 0.47),
            (0.19, 0.16),
            (0.89, 0.68),
            (0.075, 0.62),
        ]
        .into_iter()
        .enumerate()
        {
            let a = (self.time * 2.7 + i as f32 * 4.1).cos() * 0.5 + 0.5;
            let x = (w * fx) as i32;
            let y = (h * fy) as i32;
            let r = if i < 4 && can.w > 64 {
                (a * 2.8) as i32
            } else {
                0
            };
            let tint = if i % 2 == 0 { HOT } else { SKY };
            if r == 2 {
                for dx in [-1, 1] {
                    for dy in [-1, 1] {
                        can.pixel(x + dx, y + dy, BASE.mix(tint, a * 0.40 * self.enter));
                    }
                }
            }
            for n in -r..=r {
                let c = BASE.mix(tint, (0.2 + a * 0.7) * self.enter);
                if r < 2 || n.abs() < 2 {
                    can.pixel(x + n, y, c);
                }
                can.pixel(x, y + n, c);
            }
        }
        if self.action == 0 || self.complete || self.split > 0.6 {
            return;
        }
        let (cx, cy) = cam.project(0., 0., 0.43 * self.split);
        if cam.zoom < 11. {
            return;
        }
        let scale = (cam.zoom / 32.).round().max(1.) as i32;
        let bob = (self.time * 3.).sin().round() as i32;
        let top = cy.round() as i32 - 5 * scale + bob;
        let left = cx.round() as i32 - 5 * scale;
        let alpha = self.enter * ease(1. - self.split / 0.6);
        let mut sprite = [0u16; 11];
        match self.action {
            1 | 2 => {
                for i in 0..5 {
                    let wave = (self.time * 5. + i as f32 * 1.75).sin() * 0.5 + 0.5;
                    let level = if self.action == 1 {
                        self.cycle
                    } else {
                        1. - self.cycle
                    };
                    let amp = 1 + (wave * (2. + 2.5 * level)) as usize;
                    for row in &mut sprite[5 - amp..=5 + amp] {
                        *row |= 1 << (1 + 2 * i);
                    }
                }
            }
            3 => sprite = [0, 0, 64, 192, 470, 500, 470, 192, 64, 0, 0],
            4 | 5 => {
                sprite = [32, 546, 136, 112, 248, 1277, 248, 112, 136, 546, 32];
                if (self.time * 3.) as i32 % 2 == 0 {
                    sprite[0] = 0;
                    sprite[10] = 0;
                    sprite[5] = 248;
                }
            }
            6..=8 | 12 => sprite = [0, 0, 2044, 1028, 1028, 1279, 257, 257, 257, 511, 0],
            9..=11 => sprite = [0, 15, 127, 127, 68, 68, 71, 455, 455, 448, 0],
            _ => sprite = [0, 438, 438, 0, 438, 438, 0, 438, 438, 0, 0],
        }
        for pass in [1, 0] {
            for (y, row) in sprite.iter().enumerate() {
                let color = if pass == 1 {
                    Rgb(22., 18., 31.)
                } else if y < 5 {
                    Rgb(255., 229., 163.)
                } else {
                    Rgb(255., 164., 81.)
                };
                for x in 0..11 {
                    if row & (1 << (10 - x)) == 0 {
                        continue;
                    }
                    for v in 0..scale {
                        for u in 0..scale {
                            let (x, y) =
                                (left + x * scale + u, top + (y as i32 + pass) * scale + v);
                            can.pixel(x, y, BASE.mix(color, alpha));
                        }
                    }
                }
            }
        }
    }
    fn contacts(&self, can: &mut Canvas, cam: &Camera, z: f32) {
        let strength = self.enter * (1. - self.split);
        if strength < 0.01 {
            return;
        }
        let t = self.cycle;
        let px = cam.zoom;
        if self.complete {
            for i in 0..(ease(t * 3.) * 60.) as usize {
                let x = i as f32 / 60. - 0.5;
                let y = 0.28 - (x + 0.17).abs();
                can.dot(
                    cam.project(x * 0.62, y * 0.62, z),
                    (px * 0.015).max(0.65),
                    HOT,
                    strength,
                );
            }
            return;
        }
        let g = self.gesture;
        let tap = matches!(g, 4 | 7 | 8);
        let phase = if matches!(g, 5..=7 | 13 | 14) {
            (t * 2.).fract()
        } else {
            t
        };
        let movement = |time: f32| ease((time - 0.09) / 0.59) - 0.5;
        let alpha = strength * ease(phase / 0.105) * ease((1. - phase) / 0.27);
        if alpha < 0.005 {
            return;
        }
        for i in 0..self.fingers {
            let spread = i as f32 - (self.fingers - 1) as f32 * 0.5;
            let lane = i as f32 * 0.126;
            let horizontal = matches!(g, 2 | 3 | 13 | 14);
            let location = |time: f32| {
                let dir = if matches!(g, 0 | 2 | 5 | 13) { -1. } else { 1. };
                let m = movement(time) * dir;
                let sign = if self.edge.is_multiple_of(2) { -1. } else { 1. };
                let (x, y) = match (self.edge < 2, tap, horizontal) {
                    (true, true, _) => (sign * 0.88, spread * 0.25),
                    (false, true, _) => (spread * 0.27, sign * 0.54),
                    (true, _, false) => (sign * (0.89 - lane), m * 0.94),
                    (false, _, true) => (m * 1.36, sign * (0.55 - lane)),
                    (true, _, true) => (sign * 0.50 + m * 0.76, spread * 0.23),
                    (false, _, false) => (spread * 0.26, sign * 0.32 + m * 0.45),
                };
                if (9..=12).contains(&g) {
                    let u = movement(time) + 0.5;
                    let dx = if g == 9 || g == 11 { -1. } else { 1. };
                    let dy = if g <= 10 { -1. } else { 1. };
                    let x0 = if self.edge < 2 {
                        sign * 0.80
                    } else {
                        spread * 0.2
                    };
                    let y0 = if self.edge < 2 {
                        spread * 0.18
                    } else {
                        sign * 0.48
                    };
                    return cam.project(
                        (x0 + dx * u * 0.61).clamp(-0.94, 0.94),
                        (y0 + dy * u * 0.54).clamp(-0.60, 0.60),
                        z,
                    );
                }
                cam.project(x, y, z)
            };
            let p = location(phase);
            let r = (px * 0.032).max(0.82);
            if !tap {
                for k in (1..=32).rev() {
                    let f = k as f32 / 32.;
                    can.dot(
                        location(phase - f * 0.19),
                        r * (0.56 - 0.39 * f),
                        FIRE,
                        0.28 * (1. - f) * alpha,
                    );
                }
            } else {
                let hold = g == 8;
                let radius = if hold {
                    r * 2.15
                } else {
                    r * (1. + phase * if self.fingers > 1 { 3. } else { 6. })
                };
                let count = if hold {
                    (ease(phase / 0.75) * 96.) as usize
                } else {
                    96
                };
                for k in 0..count {
                    let (s, c) = (k as f32 * TAU / 96.).sin_cos();
                    can.dot(
                        (p.0 + radius * s, p.1 - radius * c),
                        (r * 0.14).max(0.42),
                        HOT,
                        alpha * 0.44 * (1. - phase * 0.65),
                    );
                }
            }
            can.dot(p, r * 1.45, Rgb(24., 18., 15.), alpha * 0.7);
            can.dot(p, r, Rgb(255., 240., 215.), alpha);
        }
    }
}
impl Canvas {
    fn pixel(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.pixels[y as usize * self.w + x as usize] = c;
        }
    }
    fn dot(&mut self, (x, y): (f32, f32), r: f32, c: Rgb, alpha: f32) {
        let reach = (r + 1.).ceil() as i32;
        for j in (y as i32 - reach).max(0)..=(y as i32 + reach).min(self.h as i32 - 1) {
            for i in (x as i32 - reach).max(0)..=(x as i32 + reach).min(self.w as i32 - 1) {
                let d = ((i as f32 - x).powi(2) + (j as f32 - y).powi(2)).sqrt();
                let p = &mut self.pixels[j as usize * self.w + i as usize];
                *p = p.mix(c, alpha * (r + 0.5 - d).clamp(0., 1.));
            }
        }
    }
}

pub fn render(
    screen: &mut Screen,
    rect: (usize, usize, usize, usize),
    scene: &Scene,
    graphics: bool,
) {
    let (_, _, w, h) = rect;
    let scale = if graphics {
        (148. / w as f32).min(98. / (2 * h) as f32).min(2.5)
    } else {
        1.
    };
    let mut can = Canvas::new(
        (w as f32 * scale).round() as usize,
        ((2 * h) as f32 * scale).round() as usize,
    );
    scene.paint(&mut can, graphics);
    present(can, screen, rect, graphics, 4);
}

fn present(
    can: Canvas,
    screen: &mut Screen,
    rect: (usize, usize, usize, usize),
    graphics: bool,
    k: usize,
) {
    if graphics {
        // Integer replication keeps the artwork crisp when the terminal scales it.

        let mut rgb = Vec::with_capacity(can.w * can.h * 3 * k * k);
        for row in can.pixels.chunks_exact(can.w) {
            let start = rgb.len();
            for p in row {
                for _ in 0..k {
                    rgb.extend_from_slice(&[p.0 as u8, p.1 as u8, p.2 as u8]);
                }
            }
            let end = rgb.len();
            for _ in 1..k {
                rgb.extend_from_within(start..end);
            }
        }
        screen.image = Some(Image {
            rect,
            width: can.w * k,
            height: can.h * k,
            rgb,
        });
    } else {
        can.draw(screen, rect.0, rect.1);
    }
}

// Nine rows per letter, most significant bit on the left.
const BEZEL: [[u8; 9]; 5] = [
    [126, 127, 99, 99, 126, 99, 99, 127, 126],
    [127, 127, 96, 96, 124, 96, 96, 127, 127],
    [127, 127, 7, 14, 28, 56, 112, 127, 127],
    [127, 127, 96, 96, 124, 96, 96, 127, 127],
    [96, 96, 96, 96, 96, 96, 96, 127, 127],
];

pub fn title(
    screen: &mut Screen,
    rect: (usize, usize, usize, usize),
    logo: (usize, usize),
    t: f32,
    graphics: bool,
) {
    let (_, _, cols, rows) = rect;
    let scale = if graphics { 2 } else { 1 };
    let mut can = Canvas::new(cols * scale, rows * 2 * scale);
    let (w, h) = (can.w as f32, can.h as f32);
    let flight = ease((t - 1.36) / (super::TITLE - 1.36));
    let unit = (w / 59.).min(h / 19.).round().max(1.);
    let end = scale as f32 * 0.55;
    let size = unit + (end - unit) * flight;
    let center_x = w * 0.5 + ((logo.0 - rect.0 + 12) as f32 * scale as f32 - w * 0.5) * flight;
    let center_y = h * 0.5
        + (((logo.1 - rect.1) as f32 * 2. + 2.5) * scale as f32 - h * 0.5) * flight
        - 0.34 * h * flight * (1. - flight);
    // At sub-cell sizes the thin crossbars disappear. Land with the same
    // compact lettering used by the header instead.
    if size < 0.80 || w < 43. {
        super::wordmark(
            screen,
            rect.0 + (center_x - 12.).round() as usize,
            rect.1 + ((center_y - 2.5) / 2.).round() as usize,
        );
        return;
    }
    let origin = center_x - 21.5 * size;
    let shine = (t - 0.64) * 78.;
    let colors = [
        Rgb(255., 248., 208.),
        Rgb(255., 230., 167.),
        Rgb(255., 215., 140.),
        Rgb(255., 195., 113.),
        Rgb(255., 174., 88.),
        Rgb(255., 148., 71.),
        Rgb(255., 132., 60.),
        Rgb(252., 113., 55.),
        Rgb(237., 90., 47.),
    ];

    // Stagger the landings. Each letter kicks out two short sparks on contact.
    for (i, letter) in BEZEL.iter().enumerate() {
        let age = t - 0.075 * i as f32;
        if age <= 0. {
            continue;
        }
        let fall = (1. - age / 0.30).max(0.);
        let bounce = ((age - 0.30) / 0.19).clamp(0., 1.);
        let baseline =
            center_y + size * 4. - h * 0.74 * fall * fall - size * 3.6 * bounce * (1. - bounce);
        let left = origin + i as f32 * 9. * size;
        let depth = (size * 0.92 * (1. - flight)).round() as i32;
        for layer in (0..=depth).rev() {
            for (j, &bits) in letter.iter().enumerate() {
                let y = baseline + (j as f32 - 9.) * size + layer as f32;
                for col in 0..7 {
                    if bits & (64 >> col) == 0 {
                        continue;
                    }
                    let x = left + col as f32 * size;
                    for px in x.round() as i32..(x + size).round() as i32 {
                        let distance = ((px as f32 - origin) / size + j as f32 * 0.4 - shine).abs();
                        let tint = if layer == 0 {
                            colors[j].mix(Rgb(255., 255., 238.), ease(1. - distance / 3.3))
                        } else if layer == depth {
                            Rgb(80., 34., 46.)
                        } else {
                            Rgb(151., 52., 39.)
                        };
                        for py in y.round() as i32..(y + size).round() as i32 {
                            can.pixel(px, py, tint);
                        }
                    }
                }
            }
        }
        let spark = (age - 0.30) / 0.28;
        if (0.0..1.0).contains(&spark) {
            for side in [-1., 1.] {
                let x = left + size * (3.5 + side * (3.7 + 2.2 * spark));
                let y = center_y + size * (4. - 8. * spark * (1. - spark));
                can.pixel(
                    x.round() as i32,
                    y.round() as i32,
                    BASE.mix(HOT, 1. - spark),
                );
            }
        }
    }
    // A glint follows the diagonal highlight across the face of the letters.
    for (x, y, start) in [
        (-21., -5., 0.60),
        (-12., 7., 0.77),
        (3., -6., 0.93),
        (21., 4., 1.13),
    ] {
        let pulse = (1. - ((t - start) / 0.21).abs()).max(0.);
        let r = (pulse * unit * 1.6).round() as i32;
        if r < 1 {
            continue;
        }
        let cx = (w * 0.5 + x * unit) as i32;
        let cy = (h * 0.5 + y * unit) as i32;
        for k in -r..=r {
            let c = HOT.mix(Rgb(255., 255., 248.), 1. - k.abs() as f32 / r as f32);
            can.pixel(cx, cy + k, c);
            if k.abs() * 3 <= r * 2 {
                can.pixel(cx + k, cy, c);
            }
        }
    }
    present(can, screen, rect, graphics, 3);
}
