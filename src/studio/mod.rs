mod scene;
mod term;
use anyhow::{ensure, Context, Result};
use scene::{ease, Scene};
use std::{
    io::{self, Read},
    time::{Duration, Instant},
};
use term::*;

const SIDES: [&str; 4] = ["Left", "Right", "Top", "Bottom"];
const TITLE: f32 = 1.94;
const INTRO: f32 = 1.65;
const PERIOD: f32 = 2.85;
const MIN_COLS: usize = 32;
const MIN_ROWS: usize = 14;
type Rect = (usize, usize, usize, usize);

struct Layout {
    frame: Rect,
    stage: Rect,
    logo: (usize, usize),
    menu: Rect,
    footer: usize,
}
impl Layout {
    fn new(w: usize, h: usize) -> Self {
        let height = h.min(46);
        let width = w.min(146).min(3 * height + 32);
        let ox = (w - width) / 2;
        let oy = (h - height) / 2;
        let frame = (ox, oy, width, height);
        let footer = oy + height - 1 - usize::from(height >= 22);
        let bottom = footer - usize::from(height >= 19);
        // Tall panes can spend rows on the model instead of squeezing both columns.
        if width < 66 || (width < 86 && height * 2 > width) {
            let mw = width.min(37);
            let mx = ox + (width - mw) / 2;
            let logo = (ox + (width - 24) / 2, oy + usize::from(height >= 21));
            let top = logo.1 + 3;
            let gap = usize::from(height >= 22);
            let sh = ((height * 2 / 5).min(width / 2)).min(bottom - top - 5 - gap);
            let stage = (ox, top, width, sh);
            let my = top + sh + 1 + gap;
            Self {
                frame,
                stage,
                logo,
                menu: (mx, my, mw, bottom - my),
                footer,
            }
        } else {
            let mw = (width * 3 / 10).clamp(32, 38);
            let right = ox + width - (width / 18).max(1);
            let mx = right - mw;
            let sw = mx - ox - 2;
            let sh = (bottom - oy - 1 - height / 12).min(sw * 2 / 5 + 1);
            let top = oy + (bottom - oy - sh - 1) / 2;
            let stage = (ox + 1, top, sw, sh);
            let pad = (height.saturating_sub(13) / 3).min(10);
            let logo = (mx + 3, oy + pad);
            let my = logo.1 + 3 + usize::from(height >= 18) + usize::from(height >= 32);
            let room = bottom - my;
            Self {
                frame,
                stage,
                logo,
                menu: (mx, my, mw, room),
                footer,
            }
        }
    }
}

fn wordmark(s: &mut Screen, x: usize, y: usize) {
    let glyphs = [
        [14, 9, 14, 9, 14, 0],
        [15, 8, 14, 8, 15, 0],
        [15, 1, 6, 8, 15, 0],
        [15, 8, 14, 8, 15, 0],
        [8, 8, 8, 8, 15, 0],
    ];
    for (i, rows) in glyphs.iter().enumerate() {
        for j in 0..3 {
            for k in 0..4 {
                let mask = 8 >> k;
                let a = if rows[j * 2] & mask != 0 {
                    [0xffe7bd, 0xffbb72, 0xf37d4e][j]
                } else {
                    BG
                };
                let b = if rows[j * 2 + 1] & mask != 0 {
                    [0xffce8e, 0xff9657, BG][j]
                } else {
                    BG
                };
                s.put(x + i * 5 + k, y + j, '▀', a, b, false);
            }
        }
    }
}

const GESTURES: [&str; 15] = [
    "swipe_up",
    "swipe_down",
    "swipe_left",
    "swipe_right",
    "tap",
    "slide_up",
    "slide_down",
    "double_tap",
    "hold",
    "swipe_up_left",
    "swipe_up_right",
    "swipe_down_left",
    "swipe_down_right",
    "slide_left",
    "slide_right",
];

fn clip(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= limit {
            if limit == 0 {
                break;
            }
            out.pop();
            out.push('…');
            break;
        }
        out.push(
            if unicode_width::UnicodeWidthChar::width(ch) == Some(1) && !ch.is_control() {
                ch
            } else {
                ' '
            },
        );
    }
    out
}

struct Menu {
    kind: String,
    title: String,
    rows: Vec<(String, String)>,
    bindings: Vec<(String, String)>,
    edge: String,
    fingers: usize,
    gesture: String,
    notice: String,
    initial: usize,
    input: String,
    edit: usize,
    search: Option<String>,
    numbers: String,
    cursor: usize,
    cycle: usize,
    help: bool,
    orbit: bool,
    explode: bool,
    angle: f32,
    still: bool,
    graphics: bool,
    time: f32,
    started: f32,
    yaw: f32,
    split: f32,
    lights: [f32; 4],
}
impl Menu {
    fn read() -> Result<Self> {
        let mut data = String::new();
        io::stdin().read_to_string(&mut data)?;
        let mut fields = data.split_terminator('\0');
        let mut field = || {
            fields
                .next()
                .map(String::from)
                .context("Incomplete studio menu")
        };
        let kind = field()?;
        let title = field()?;
        let initial = field()?.parse::<usize>()?;
        let edge = field()?;
        let fingers = field()?.parse::<usize>()?;
        let gesture = field()?;
        let notice = field()?;
        let input = field()?;
        let count = field()?.parse::<usize>()?;
        let mut rows = Vec::new();
        for _ in 0..count {
            rows.push((field()?, field()?));
        }
        ensure!(!rows.is_empty(), "Empty studio menu");
        let mut bindings = vec![];
        while let Some(k) = fields.next() {
            bindings.push((k.into(), fields.next().context("Missing action")?.into()));
        }
        let still = std::env::args().any(|a| a == "--no-animation");
        let intro = !still && std::env::args().any(|a| a == "--intro");
        let cursor = initial.min(rows.len() - 1);
        let mut menu = Self {
            kind,
            title,
            initial: cursor,
            rows,
            bindings,
            edge,
            fingers,
            gesture,
            notice,
            edit: input.chars().count(),
            input,
            search: None,
            numbers: String::new(),
            cursor,
            cycle: 0,
            help: false,
            orbit: false,
            explode: false,
            angle: 0.,
            still,
            graphics: graphics_enabled(),
            time: if intro { -TITLE } else { INTRO },
            started: INTRO,
            yaw: 0.,
            split: 0.,
            lights: [0.; 4],
        };
        menu.tick(1.);
        menu.time = if intro { -TITLE } else { INTRO };
        Ok(menu)
    }
    fn matches(&self) -> Vec<usize> {
        let q = self.search.as_deref().unwrap_or("").to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, (_, name))| q.is_empty() || name.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }
    fn preview(&self) -> (usize, usize, usize, &str) {
        let (value, label) = &self.rows[self.cursor];
        let mut edge = self.edge.as_str();
        let mut gesture = self.gesture.as_str();
        let mut fingers = self.fingers;
        let mut action = "";
        let mut binding = None;
        match self.kind.as_str() {
            "edge" => {
                edge = value;
                let entries: Vec<_> = self
                    .bindings
                    .iter()
                    .filter(|(k, _)| k.starts_with(edge))
                    .collect();
                if !entries.is_empty() {
                    binding = Some(entries[self.cycle % entries.len()]);
                }
            }
            "gesture" => {
                gesture = value;
                action = label.split_once(" / ").map_or("", |(_, a)| a);
            }
            "action" => action = label,
            "review" => binding = self.bindings.iter().find(|(k, _)| k == value),
            _ => (),
        }
        if let Some((key, name)) = binding {
            let mut parts = key.split('.');
            edge = parts.next().unwrap_or("left");
            fingers = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
            gesture = parts.next().unwrap_or("tap");
            action = name;
        }
        let e = SIDES
            .iter()
            .position(|s| s.eq_ignore_ascii_case(edge))
            .unwrap_or(0);
        let g = GESTURES.iter().position(|&s| s == gesture).unwrap_or(0);
        (e, fingers, g, action)
    }
    fn tick(&mut self, dt: f32) {
        self.time += dt;
        if self.orbit && !self.still {
            self.angle += dt * 0.29;
        }
        let e = self.preview().0;
        let blend = if self.still {
            1.
        } else {
            1. - (-10. * dt).exp()
        };
        let target = [-0.39, 0.39, -0.16, 0.24][e] + self.angle;
        self.yaw += (target - self.yaw) * blend;
        self.split += (self.explode as u8 as f32 - self.split) * blend;
        for (i, weight) in self.lights.iter_mut().enumerate() {
            *weight += ((i == e) as u8 as f32 - *weight) * blend;
        }
    }
    fn draw(&self, w: usize, h: usize) -> Screen {
        let mut s = Screen::new(w, h);
        if w < MIN_COLS || h < MIN_ROWS {
            s.center(0, h / 2, w, "32 × 14 minimum   ·   Q Quit", FG);
            return s;
        }
        let layout = Layout::new(w, h);
        let (ox, oy, width, height) = layout.frame;
        if self.time < 0. {
            scene::title(
                &mut s,
                layout.frame,
                layout.logo,
                self.time + TITLE,
                self.graphics,
            );
            return s;
        }
        let (edge, fingers, g, action) = self.preview();
        let time = if self.still { 0. } else { self.time };
        let split = 1. - (1. - self.split) * ease((self.time - 0.53) / 1.12);
        let icon = match action {
            "Volume up" => 1,
            "Volume down" => 2,
            "Mute speakers" | "Mute microphone" => 3,
            "Play / pause" | "Next track" | "Previous track" | "Seek forward 10s"
            | "Seek backward 10s" => 9,
            "" | "·" | "Leave unused" => 0,
            a if a.to_lowercase().contains("brightness") => 4,
            a if a.contains("workspace") || a.contains("window") => 6,
            _ => 13,
        };
        let scene = Scene {
            time,
            edge,
            edges: self.lights,
            fingers,
            gesture: g,
            action: icon,
            complete: self.kind == "review"
                && matches!(self.rows[self.cursor].0.as_str(), "1" | "2"),
            split,
            cycle: if self.still {
                0.48
            } else {
                ((self.time - self.started).max(0.) / PERIOD).fract()
            },
            enter: ease(self.time / 0.55),
            yaw: self.yaw + 0.023 * (time * 0.65).sin() - 0.67 * (1. - ease(self.time / INTRO)),
            tilt: if self.orbit {
                0.82
            } else {
                [0.80, 0.80, 0.52, 0.84][edge]
            } + 0.014 * (time * 0.94).sin()
                + 0.18 * split,
        };
        if self.orbit {
            scene::render(&mut s, (ox, oy, width, height - 2), &scene, self.graphics);
            s.center(
                ox,
                layout.footer,
                width,
                "←→ Rotate   X Layers   F Back",
                LOW,
            );
            return s;
        }
        if self.help {
            let keys = [
                ("↑ ↓", "Move"),
                ("← →", "Preview / fingers"),
                ("Enter", "Select"),
                ("Esc", "Back"),
                ("Space", "Replay"),
                ("X", "Layers"),
                ("F", "Orbit"),
                ("I", "Intro"),
                ("/", "Find action"),
                ("Tab", "Review from edges"),
                ("U", "Undo binding"),
                ("Q", "Quit without saving"),
            ];
            let x = ox + (width - 28) / 2;
            let y = oy + (height - 14) / 2;
            s.label(x, y, "Keyboard", FG);
            for (i, (k, v)) in keys.iter().enumerate() {
                s.label(x, y + i + 1, k, ORANGE);
                s.label(x + 8, y + i + 1, v, FG);
            }
            s.center(ox, oy + height - 1, width, "Press any key to return", LOW);
            return s;
        }
        wordmark(&mut s, layout.logo.0, layout.logo.1);
        scene::render(&mut s, layout.stage, &scene, self.graphics);
        if self.time < 0.72 {
            return s;
        }
        let (sx, sy, sw, sh) = layout.stage;
        let (mx, my, mw, mh) = layout.menu;
        let caption = if self.kind == "edge" && !action.is_empty() {
            format!(
                "{}F {} → {}",
                fingers,
                GESTURES[g].replace('_', " "),
                action
            )
        } else if !action.is_empty() {
            format!("{}  →  {}", GESTURES[g].replace('_', " "), action)
        } else {
            self.rows[self.cursor].1.clone()
        };
        s.center(sx, sy + sh, sw, &clip(&caption, sw), LOW);
        let sub = match self.kind.as_str() {
            "gesture" => format!(
                "{} edge · ← {} finger{} →",
                SIDES[edge],
                fingers,
                if fingers == 1 { "" } else { "s" }
            ),
            "action" => self
                .search
                .as_ref()
                .map_or("/ Search".into(), |q| format!("/ {q}▏")),
            "input" => "Ctrl+U clears".into(),
            _ => String::new(),
        };
        let list = self.matches();
        let pos = list.iter().position(|&i| i == self.cursor).unwrap_or(0);
        let first = 1 + usize::from(!sub.is_empty()) + usize::from(mh >= 7) + usize::from(mh >= 16);
        let room = mh - first;
        let spacing = if self.rows.len() * 2 <= room + 1 {
            2
        } else {
            1
        };
        let shown = room.div_ceil(spacing).min(list.len());
        let start = pos.saturating_sub(shown / 2).min(list.len() - shown);
        let marker = if shown < list.len() {
            format!(" {}/{}", pos + 1, list.len())
        } else {
            String::new()
        };
        s.label(mx + 3, my, &clip(&self.title, mw - 3 - marker.len()), FG);
        s.label(mx + mw - marker.len(), my, &marker, LOW);
        s.label(mx + 3, my + 1, &clip(&sub, mw - 3), LOW);
        if list.is_empty() {
            s.label(mx + 3, my + first, "No matches", LOW);
        }
        for (j, &i) in list.iter().skip(start).take(shown).enumerate() {
            let row = my + first + j * spacing;
            let (v, name) = &self.rows[i];
            let active = i == self.cursor;
            if self.kind == "input" {
                let mut chars: Vec<_> = self.input.chars().collect();
                chars.insert(self.edit, '▏');
                let text: String = chars
                    .iter()
                    .skip((self.edit + 1).saturating_sub(mw))
                    .take(mw)
                    .collect();
                s.label(mx, row, &clip(&text, mw), ORANGE);
                continue;
            }
            if active {
                s.label(mx + usize::from((time * 5.).sin() > 0.), row, "▶", ORANGE);
            }
            let (left, right) = name.split_once(" / ").unwrap_or((name, ""));
            let left = if self.kind == "action" {
                format!("{v}  {name}")
            } else {
                left.into()
            };
            let left = clip(&left, mw - 3);
            s.label(mx + 3, row, &left, if active { ORANGE } else { FG });
            if self.kind != "action" {
                let right = clip(right, mw.saturating_sub(4 + left.chars().count()));
                s.label(
                    mx + mw - right.chars().count(),
                    row,
                    &right,
                    if active { ORANGE } else { LOW },
                );
            }
        }
        let hint = if !self.numbers.is_empty() {
            format!("Choice {}   Enter Select", self.numbers)
        } else if !self.notice.is_empty() {
            self.notice.clone()
        } else if self.search.is_some() || self.kind == "input" {
            "Enter Confirm    Esc Back".into()
        } else if width < 70 {
            "↑↓ Move   Enter Set   ? Keys".into()
        } else if self.kind == "edge" {
            "↑↓ Move    ←→ Preview    Enter Edit    F Orbit    X Layers    ? Keys".into()
        } else {
            "↑↓ Move    Enter Select    Esc Back    ? Keys".into()
        };
        s.center(ox, layout.footer, width, &clip(&hint, width), LOW);
        s
    }
    fn key(&mut self, k: char) -> Option<String> {
        if k == '\x04' {
            return Some("quit".into());
        }
        if self.help {
            self.help = false;
            return None;
        }
        if self.time < 0.72 {
            if matches!(k, 'q' | 'Q' | '\x1b') {
                return Some("quit".into());
            }
            self.time = INTRO;
            self.started = INTRO;
            return None;
        }
        self.notice.clear();
        if self.kind == "input" {
            let mut chars: Vec<_> = self.input.chars().collect();
            match k {
                '\r' | '\n' => return Some(format!("text {}!", self.input)),
                '\x1b' => return Some("back".into()),
                '←' => self.edit = self.edit.saturating_sub(1),
                '→' => self.edit = (self.edit + 1).min(chars.len()),
                '\x15' => {
                    chars.clear();
                    self.edit = 0;
                }
                '\x7f' | '\x08' if self.edit > 0 => {
                    self.edit -= 1;
                    chars.remove(self.edit);
                }
                c if !c.is_control() => {
                    chars.insert(self.edit, c);
                    self.edit += 1;
                }
                _ => (),
            }
            self.input = chars.into_iter().collect();
            return None;
        }
        if self.search.is_some() && !matches!(k, '↑' | '↓' | '\r' | '\n') {
            let q = self.search.as_mut()?;
            match k {
                '\x1b' => {
                    self.search = None;
                    self.cursor = self.initial;
                    return None;
                }
                '\x7f' | '\x08' => {
                    q.pop();
                }
                c if !c.is_control() => q.push(c),
                _ => (),
            }
            self.cursor = self.matches().first().copied().unwrap_or(0);
            self.started = self.time;
            return None;
        }
        let list = self.matches();
        if k == 'q' || k == 'Q' {
            return Some("quit".into());
        }
        self.started = self.time;
        if self.orbit {
            match k {
                '←' => self.angle -= 0.3,
                '→' => self.angle += 0.3,
                'x' | 'X' => self.explode = !self.explode,
                'f' | 'F' | '\x1b' => {
                    self.orbit = false;
                    self.angle = 0.;
                }
                _ => (),
            }
            return None;
        }
        match k {
            '\x1b' => return Some("back".into()),
            '?' => self.help = true,
            'f' | 'F' => self.orbit = true,
            'x' | 'X' => self.explode = !self.explode,
            'i' | 'I' if !self.still => {
                self.time = -TITLE;
                self.started = INTRO;
            }
            '/' if self.kind == "action" => {
                self.search = Some(String::new());
                self.cursor = 0;
            }
            'u' | 'U' if matches!(self.kind.as_str(), "edge" | "gesture" | "review") => {
                return Some(format!("undo {}", self.cursor))
            }
            '\t' if self.kind == "edge" => return Some("select 4".into()),
            '←' | '→' if self.kind == "gesture" => {
                return Some(format!(
                    "finger {} {}",
                    1 + (self.fingers + if k == '→' { 0 } else { 2 }) % 4,
                    self.cursor
                ))
            }
            '←' | '→' if self.kind == "edge" => {
                let count = self
                    .bindings
                    .iter()
                    .filter(|(key, _)| key.starts_with(&self.rows[self.cursor].0))
                    .count()
                    .max(1);
                self.cycle = (self.cycle + if k == '→' { 1 } else { count - 1 }) % count;
            }
            '↑' | '↓' | 'j' | 'k' if !list.is_empty() => {
                let pos = list.iter().position(|&i| i == self.cursor)?;
                self.cursor = list[(pos
                    + if matches!(k, '↑' | 'k') {
                        list.len() - 1
                    } else {
                        1
                    })
                    % list.len()];
                self.cycle = 0;
            }
            '0'..='9' => {
                if self.numbers.len() == 3 {
                    self.numbers.clear()
                }
                self.numbers.push(k);
                return None;
            }
            '\x7f' | '\x08' => {
                self.numbers.pop();
                return None;
            }
            '\r' | '\n' if !list.is_empty() => {
                if !self.numbers.is_empty() {
                    let n = std::mem::take(&mut self.numbers);
                    self.cursor = if self.kind == "action" {
                        self.rows.iter().position(|(id, _)| id == &n)?
                    } else {
                        n.parse::<usize>()
                            .ok()?
                            .checked_sub(1)
                            .filter(|&i| i < self.rows.len())?
                    };
                }
                return Some(format!("select {}", self.cursor));
            }
            _ => (),
        }
        self.numbers.clear();
        None
    }
}

pub fn run() -> Result<()> {
    if std::env::args().nth(2).as_deref() == Some("--probe") {
        println!("pixel-v1");
        return Ok(());
    }
    ensure!(
        unsafe { libc::isatty(3) == 1 && libc::isatty(2) == 1 },
        "Run bezel --configure in a terminal"
    );
    let mut menu = Menu::read()?;
    let term = Terminal;
    let mut previous = None;
    let mut size = (0, 0);
    let mut dirty = true;
    let mut last = Instant::now();
    loop {
        let start = Instant::now();
        let dims = term.size();
        let moving =
            !menu.still && !menu.help && (menu.orbit || menu.time - menu.started < 2. * PERIOD);
        if dirty || moving || size != dims {
            menu.tick((start - last).as_secs_f32().min(0.1));
            last = start;
            size = dims;
            let mut screen = menu.draw(size.0, size.1);
            screen.send(previous.as_ref(), &mut io::stderr().lock())?;
            previous = Some(screen);
            dirty = false;
        }
        let wait =
            Duration::from_millis(if moving { 33 } else { 150 }).saturating_sub(start.elapsed());
        if let Some(k) = term.key(wait)? {
            if (size.0 < MIN_COLS || size.1 < MIN_ROWS) && !matches!(k, 'q' | 'Q' | '\x04') {
                continue;
            }
            if let Some(reply) = menu.key(if size.0 < MIN_COLS || size.1 < MIN_ROWS {
                '\x04'
            } else {
                k
            }) {
                if menu.graphics {
                    eprint!("\x1b_Ga=d,d=I,i=7101,q=2;\x1b\\\x1b_Ga=d,d=I,i=7102,q=2;\x1b\\");
                }
                println!("{reply}");
                return Ok(());
            }
            dirty = true;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_leave_space_for_the_model_caption_and_scrolling_menu() {
        for w in MIN_COLS..=156 {
            for h in MIN_ROWS..=48 {
                let layout = Layout::new(w, h);
                let (sx, sy, sw, sh) = layout.stage;
                let (mx, my, mw, mh) = layout.menu;
                let (lx, ly) = layout.logo;
                assert!(sw >= 24 && sh >= 5 && sx + sw <= w && sy + sh < layout.footer);
                assert!(mw >= 32 && mh >= 4 && mx + mw <= w && my + mh <= layout.footer);
                assert!(lx + 24 <= w && ly + 3 <= my);
                assert!(sx + sw <= mx || sy + sh < my);
                assert!(sx + sw <= lx || ly + 3 <= sy);
                assert!(layout.footer < h);
            }
        }
    }
}
