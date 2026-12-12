use std::io::{self, Write};

use std::time::Duration;

pub type Color = u32;
pub const BG: Color = 0x0c0e12;
pub const FG: Color = 0xf2ede5;
pub const LOW: Color = 0x959da9;

pub const ORANGE: Color = 0xf7a878;

#[derive(Clone, Copy, PartialEq)]
struct Cell(char, Color, Color, bool);
pub struct Image {
    pub rect: (usize, usize, usize, usize),
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

pub fn graphics_enabled() -> bool {
    let env = |key| std::env::var(key).unwrap_or_default();
    env("TMUX").is_empty()
        && env("STY").is_empty()
        && env("SSH_CONNECTION").is_empty()
        && matches!(env("TERM").as_str(), "xterm-kitty" | "xterm-ghostty")
}

impl Image {
    fn send(&self, id: u32, out: &mut Vec<u8>) -> io::Result<()> {
        use base64::prelude::{Engine, BASE64_STANDARD};
        let (x, y, w, h) = self.rect;
        write!(out, "\x1b[{};{}H", y + 1, x + 1)?;
        let mut buf = [0; 4096];
        // Compression keeps repeated pixel rows inexpensive to transmit.
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&self.rgb, 1);
        for (i, chunk) in compressed.chunks(3072).enumerate() {
            out.extend_from_slice(b"\x1b_G");
            if i == 0 {
                write!(
                    out,
                    "a=T,f=24,o=z,s={},v={},c={w},r={h},i={id},C=1,",
                    self.width, self.height
                )?;
            }
            let more = ((i + 1) * 3072 < compressed.len()) as u8;
            write!(out, "q=2,m={more};")?;
            let n = BASE64_STANDARD.encode_slice(chunk, &mut buf).unwrap();
            out.extend_from_slice(&buf[..n]);
            out.extend_from_slice(b"\x1b\\");
        }
        Ok(())
    }
}

pub struct Screen {
    pub w: usize,
    pub h: usize,
    cells: Vec<Cell>,
    pub image: Option<Image>,
    image_id: u32,
}
impl Screen {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            image: None,
            image_id: 0,
            cells: vec![Cell(' ', FG, BG, false); w * h],
        }
    }
    pub fn put(&mut self, x: usize, y: usize, ch: char, fg: Color, bg: Color, bold: bool) {
        if x < self.w && y < self.h {
            self.cells[y * self.w + x] = Cell(ch, fg, bg, bold)
        }
    }
    pub fn label(&mut self, x: usize, y: usize, s: &str, color: Color) {
        for (i, c) in s.chars().enumerate() {
            self.put(x + i, y, c, color, BG, false);
        }
    }
    pub fn center(&mut self, x: usize, y: usize, w: usize, s: &str, color: Color) {
        self.label(x + w.saturating_sub(s.chars().count()) / 2, y, s, color)
    }
    pub fn send(&mut self, old: Option<&Self>, out: &mut impl Write) -> io::Result<()> {
        let previous_id = old.map_or(0, |s| s.image_id);
        let old = old.filter(|s| (s.w, s.h) == (self.w, self.h));
        let mut bytes = Vec::with_capacity(self.cells.len() * 15);

        let mut last = None;
        let mut style = None;
        for (i, &cell) in self.cells.iter().enumerate() {
            if old.is_some_and(|s| s.cells[i] == cell) {
                continue;
            }
            if i % self.w == 0 || last != Some(i) {
                write!(bytes, "\x1b[{};{}H", i / self.w + 1, i % self.w + 1)?;
            }
            last = Some(i + 1);
            let Cell(c, f, b, bold) = cell;
            if style != Some((f, b, bold)) {
                write!(
                    bytes,
                    "\x1b[{};38;2;{};{};{};48;2;{};{};{}m",
                    if bold { 1 } else { 22 },
                    f >> 16,
                    (f >> 8) & 255,
                    f & 255,
                    b >> 16,
                    (b >> 8) & 255,
                    b & 255
                )?;
                style = Some((f, b, bold));
            }
            write!(bytes, "{c}")?;
        }
        // Retire the last frame only after the next placement is complete.
        if let Some(image) = self.image.take() {
            self.image_id = if previous_id == 7101 { 7102 } else { 7101 };
            image.send(self.image_id, &mut bytes)?;
        }
        if previous_id != 0 {
            write!(bytes, "\x1b_Ga=d,d=I,i={previous_id},q=2;\x1b\\")?;
        }
        out.write_all(&bytes)?;
        out.flush()
    }
}
// The shell owns terminal modes and passes its terminal on fd 3.
// stdin carries menu data, stdout returns the choice, stderr draws the UI.
pub struct Terminal;
impl Terminal {
    pub fn size(&self) -> (usize, usize) {
        unsafe {
            let mut win: libc::winsize = std::mem::zeroed();
            libc::ioctl(3, libc::TIOCGWINSZ, &mut win);
            (win.ws_col as usize, win.ws_row as usize)
        }
    }
    fn byte(&self, timeout: Duration) -> io::Result<Option<u8>> {
        let mut fd = libc::pollfd {
            fd: 3,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut b = 0u8;
        unsafe {
            let n = libc::poll(&mut fd, 1, timeout.as_millis() as i32);

            if n == 0 || (n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted)
            {
                return Ok(None);
            }
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::read(3, (&mut b as *mut u8).cast(), 1) != 1 {
                return Ok(Some(4));
            }
        }
        Ok(Some(b))
    }
    pub fn key(&self, timeout: Duration) -> io::Result<Option<char>> {
        let Some(b) = self.byte(timeout)? else {
            return Ok(None);
        };
        if b >= 128 {
            let mut bytes = [b; 4];
            for i in 1..4 {
                let Some(next) = self.byte(Duration::from_millis(24))? else {
                    break;
                };
                bytes[i] = next;
                if let Ok(s) = std::str::from_utf8(&bytes[..=i]) {
                    return Ok(s.chars().next());
                }
            }
            return Ok(None);
        }
        if b != 27 {
            return Ok(Some(b as char));
        }
        let next = || self.byte(Duration::from_millis(24));
        if !matches!(next()?, Some(b'[' | b'O')) {
            return Ok(Some('\x1b'));
        }
        for _ in 0..12 {
            match next()? {
                Some(b'A') => return Ok(Some('↑')),
                Some(b'B') => return Ok(Some('↓')),
                Some(b'C') => return Ok(Some('→')),
                Some(b'D') => return Ok(Some('←')),
                Some(0x40..=0x7e) | None => break,
                _ => (),
            }
        }
        Ok(None)
    }
}
