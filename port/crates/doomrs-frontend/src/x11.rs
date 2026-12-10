//! A small X11 client spoken directly over the X protocol socket: one
//! window that shows the 320x200 screen scaled by a whole number, and the
//! keyboard events sent to it.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver};
use std::thread;

pub const SCREENW: usize = 320;
pub const SCREENH: usize = 200;

/// Events of the window, in the order the server sent them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinEvent {
    /// A key went down (`true`) or up (`false`); the keysym of its first
    /// column.
    Key(bool, u32),
    /// The window lost the keyboard focus.
    FocusOut,
    /// The window's size changed.
    Resize(u16, u16),
    /// Part of the window must be drawn again.
    Expose,
    /// The window manager asked the window to close.
    Close,
    /// The connection to the X server is gone.
    Gone,
}

enum Conn {
    Unix(UnixStream),
    Tcp(TcpStream),
}

impl Conn {
    fn try_clone(&self) -> io::Result<Conn> {
        Ok(match self {
            Conn::Unix(s) => Conn::Unix(s.try_clone()?),
            Conn::Tcp(s) => Conn::Tcp(s.try_clone()?),
        })
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conn::Unix(s) => s.read(buf),
            Conn::Tcp(s) => s.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Conn::Unix(s) => s.write(buf),
            Conn::Tcp(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Conn::Unix(s) => s.flush(),
            Conn::Tcp(s) => s.flush(),
        }
    }
}

fn err<T>(msg: impl Into<String>) -> io::Result<T> {
    Err(io::Error::new(io::ErrorKind::Other, msg.into()))
}

fn pad4(n: usize) -> usize {
    (4 - n % 4) % 4
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// A request being built: little-endian, padded to 4 bytes, with its
/// length filled in by `finish`.
struct Req(Vec<u8>);

impl Req {
    fn new(opcode: u8, data: u8) -> Req {
        Req(vec![opcode, data, 0, 0])
    }
    fn u8(mut self, v: u8) -> Req {
        self.0.push(v);
        self
    }
    fn u16(mut self, v: u16) -> Req {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i16(self, v: i16) -> Req {
        self.u16(v as u16)
    }
    fn u32(mut self, v: u32) -> Req {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn bytes(mut self, b: &[u8]) -> Req {
        self.0.extend_from_slice(b);
        let p = pad4(self.0.len());
        self.0.extend(std::iter::repeat(0).take(p));
        self
    }
    fn finish(mut self) -> Vec<u8> {
        let p = pad4(self.0.len());
        self.0.extend(std::iter::repeat(0).take(p));
        let words = (self.0.len() / 4) as u16;
        self.0[2..4].copy_from_slice(&words.to_le_bytes());
        self.0
    }
}

/// The display named by `$DISPLAY`: where to connect, and the display
/// number for the authority file.
fn open_display() -> io::Result<(Conn, String)> {
    let name = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".to_string());
    let Some(colon) = name.rfind(':') else { return err(format!("bad DISPLAY '{name}'")) };
    let host = &name[..colon];
    let num = name[colon + 1..].split('.').next().unwrap_or("0").to_string();
    if num.is_empty() || !num.bytes().all(|c| c.is_ascii_digit()) {
        return err(format!("bad DISPLAY '{name}'"));
    }
    if host.is_empty() || host == "unix" || host.starts_with('/') {
        let path = if host.starts_with('/') { host.to_string() } else { format!("/tmp/.X11-unix/X{num}") };
        let s = UnixStream::connect(&path).map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
        Ok((Conn::Unix(s), num))
    } else {
        let port: u16 = 6000 + num.parse::<u16>().unwrap_or(0);
        let s = TcpStream::connect((host, port))?;
        s.set_nodelay(true)?;
        Ok((Conn::Tcp(s), num))
    }
}

/// An MIT-MAGIC-COOKIE-1 for display `num` from the authority file, if
/// there is one.
fn auth_cookie(num: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let path = match std::env::var_os("XAUTHORITY") {
        Some(p) => std::path::PathBuf::from(p),
        None => std::path::PathBuf::from(std::env::var_os("HOME")?).join(".Xauthority"),
    };
    let data = std::fs::read(path).ok()?;
    let mut i = 0;
    let field = |i: &mut usize| -> Option<Vec<u8>> {
        let n = u16::from_be_bytes([*data.get(*i)?, *data.get(*i + 1)?]) as usize;
        let v = data.get(*i + 2..*i + 2 + n)?.to_vec();
        *i += 2 + n;
        Some(v)
    };
    while i + 2 <= data.len() {
        i += 2; // family
        let _addr = field(&mut i)?;
        let number = field(&mut i)?;
        let name = field(&mut i)?;
        let cookie = field(&mut i)?;
        if (number.is_empty() || number == num.as_bytes()) && name == b"MIT-MAGIC-COOKIE-1" {
            return Some((name, cookie));
        }
    }
    None
}

pub struct Window {
    conn: Conn,
    events: Receiver<WinEvent>,
    win: u32,
    gc: u32,
    depth: u8,
    /// Bytes per pixel in a ZPixmap image (4 for depth 24 at 32 bpp).
    bpp: usize,
    big_endian: bool,
    /// Shift and width of the red, green and blue masks of the visual.
    masks: [(u32, u32); 3],
    max_request: usize,
    pub width: u16,
    pub height: u16,
    /// Keysym of each keycode, from `min_keycode`.
    keymap: Vec<u32>,
    min_keycode: u8,
    /// The image last shown, as a 320x200 array of pixel values.
    last: Vec<u32>,
    scratch: Vec<u8>,
}

fn mask_shift(m: u32) -> (u32, u32) {
    if m == 0 {
        return (0, 0);
    }
    (m.trailing_zeros(), (m >> m.trailing_zeros()).trailing_ones())
}

fn read_exact_vec(c: &mut Conn, n: usize) -> io::Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    c.read_exact(&mut b)?;
    Ok(b)
}

/// Reads until the reply to a request (`sequence`), skipping events.
fn read_reply(c: &mut Conn, what: &str) -> io::Result<Vec<u8>> {
    loop {
        let mut b = read_exact_vec(c, 32)?;
        match b[0] {
            0 => return err(format!("X error {} on {what}", b[1])),
            1 => {
                let extra = u32_at(&b, 4) as usize * 4;
                b.extend(read_exact_vec(c, extra)?);
                return Ok(b);
            }
            35 => {
                let extra = u32_at(&b, 4) as usize * 4;
                read_exact_vec(c, extra)?;
            }
            _ => {}
        }
    }
}

impl Window {
    /// Opens a window titled `title`: `w` x `h`, or covering the whole
    /// screen (and asking the window manager for full screen) if `None`.
    pub fn open(title: &str, size: Option<(u16, u16)>) -> io::Result<Window> {
        let (mut conn, num) = open_display()?;
        let (aname, adata) = auth_cookie(&num).unwrap_or_default();
        let mut setup = vec![b'l', 0];
        setup.extend_from_slice(&11u16.to_le_bytes());
        setup.extend_from_slice(&0u16.to_le_bytes());
        setup.extend_from_slice(&(aname.len() as u16).to_le_bytes());
        setup.extend_from_slice(&(adata.len() as u16).to_le_bytes());
        setup.extend_from_slice(&[0, 0]);
        setup.extend_from_slice(&aname);
        setup.extend(std::iter::repeat(0).take(pad4(aname.len())));
        setup.extend_from_slice(&adata);
        setup.extend(std::iter::repeat(0).take(pad4(adata.len())));
        conn.write_all(&setup)?;
        let mut s = read_exact_vec(&mut conn, 8)?;
        let more = u16_at(&s, 6) as usize * 4;
        s.extend(read_exact_vec(&mut conn, more)?);
        if s[0] != 1 {
            let n = (s[1] as usize).min(s.len().saturating_sub(8));
            let why = String::from_utf8_lossy(&s[8..8 + n]).into_owned();
            return err(format!("the X server refused the connection: {why}"));
        }
        let id_base = u32_at(&s, 12);
        let id_mask = u32_at(&s, 16);
        let vendor_len = u16_at(&s, 24) as usize;
        let max_request = u16_at(&s, 26) as usize * 4;
        let nformats = s[29] as usize;
        let big_endian = s[30] == 1;
        let min_keycode = s[34];
        let max_keycode = s[35];
        let mut p = 40 + vendor_len + pad4(vendor_len);
        let formats: Vec<(u8, u8)> = (0..nformats).map(|i| (s[p + i * 8], s[p + i * 8 + 1])).collect();
        p += nformats * 8;
        // The first screen.
        let root = u32_at(&s, p);
        let (w, h) = size.unwrap_or((u16_at(&s, p + 20), u16_at(&s, p + 22)));
        let root_visual = u32_at(&s, p + 32);
        let root_depth = s[p + 38];
        let ndepths = s[p + 39] as usize;
        let mut q = p + 40;
        let mut masks = None;
        for _ in 0..ndepths {
            let d = s[q];
            let nvis = u16_at(&s, q + 2) as usize;
            q += 8;
            for v in 0..nvis {
                let o = q + v * 24;
                if d == root_depth && u32_at(&s, o) == root_visual {
                    masks = Some([u32_at(&s, o + 8), u32_at(&s, o + 12), u32_at(&s, o + 16)]);
                }
            }
            q += nvis * 24;
        }
        let Some(m) = masks else { return err("no root visual") };
        let class_ok = m.iter().all(|&x| x != 0);
        if !class_ok {
            return err("the root visual is not TrueColor");
        }
        let bpp = formats.iter().find(|f| f.0 == root_depth).map(|f| f.1).unwrap_or(0);
        if bpp != 32 && bpp != 24 {
            return err(format!("unsupported pixel format: depth {root_depth} at {bpp} bits per pixel"));
        }
        let id = |n: u32| id_base | (n & id_mask);
        let win = id(1);
        let gc = id(2);

        // KeyPress KeyRelease Exposure StructureNotify FocusChange
        let event_mask = 0x1 | 0x2 | 0x8000 | 0x20000 | 0x200000;
        let mut out = Vec::new();
        out.extend(
            Req::new(1, 0) // CreateWindow
                .u32(win)
                .u32(root)
                .i16(0)
                .i16(0)
                .u16(w)
                .u16(h)
                .u16(0)
                .u16(1) // InputOutput
                .u32(0) // CopyFromParent visual
                .u32(0x2 | 0x800) // BackPixel, EventMask
                .u32(0)
                .u32(event_mask)
                .finish(),
        );
        let change_prop = |prop: u32, ty: u32, format: u8, data: &[u8]| {
            let units = data.len() / (format as usize / 8);
            Req::new(18, 0).u32(win).u32(prop).u32(ty).u8(format).u8(0).u8(0).u8(0).u32(units as u32).bytes(data).finish()
        };
        const STRING: u32 = 31;
        const WM_NAME: u32 = 39;
        const WM_ICON_NAME: u32 = 37;
        const WM_CLASS: u32 = 67;
        out.extend(change_prop(WM_NAME, STRING, 8, title.as_bytes()));
        out.extend(change_prop(WM_ICON_NAME, STRING, 8, title.as_bytes()));
        out.extend(change_prop(WM_CLASS, STRING, 8, b"doomrs\0doomrs\0"));
        out.extend(Req::new(55, 0).u32(gc).u32(win).u32(0x10000).u32(0).finish()); // CreateGC, no GraphicsExposures
        conn.write_all(&out)?;

        // WM_DELETE_WINDOW, so closing the window ends the game.
        let intern = |c: &mut Conn, name: &str| -> io::Result<u32> {
            c.write_all(&Req::new(16, 0).u16(name.len() as u16).u16(0).bytes(name.as_bytes()).finish())?;
            let r = read_reply(c, "InternAtom")?;
            Ok(u32_at(&r, 8))
        };
        let protocols = intern(&mut conn, "WM_PROTOCOLS")?;
        let delete = intern(&mut conn, "WM_DELETE_WINDOW")?;
        const ATOM: u32 = 4;
        conn.write_all(&change_prop(protocols, ATOM, 32, &delete.to_le_bytes()))?;
        if size.is_none() {
            let state = intern(&mut conn, "_NET_WM_STATE")?;
            let full = intern(&mut conn, "_NET_WM_STATE_FULLSCREEN")?;
            conn.write_all(&change_prop(state, ATOM, 32, &full.to_le_bytes()))?;
        }
        // Minimum size: the 320x200 screen.
        let mut hints = vec![0u8; 18 * 4];
        hints[0..4].copy_from_slice(&16u32.to_le_bytes()); // PMinSize
        hints[20..24].copy_from_slice(&(SCREENW as u32).to_le_bytes());
        hints[24..28].copy_from_slice(&(SCREENH as u32).to_le_bytes());
        const WM_NORMAL_HINTS: u32 = 40;
        const WM_SIZE_HINTS: u32 = 41;
        conn.write_all(&change_prop(WM_NORMAL_HINTS, WM_SIZE_HINTS, 32, &hints))?;

        // The keyboard map: the first keysym of every keycode.
        let count = max_keycode - min_keycode + 1;
        conn.write_all(&Req::new(101, 0).u8(min_keycode).u8(count).u16(0).finish())?;
        let r = read_reply(&mut conn, "GetKeyboardMapping")?;
        let per = r[1] as usize;
        let keymap = (0..count as usize).map(|k| if per > 0 { u32_at(&r, 32 + k * per * 4) } else { 0 }).collect();

        conn.write_all(&Req::new(8, 0).u32(win).finish())?; // MapWindow

        let reader = conn.try_clone()?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut c = reader;
            loop {
                let mut b = [0u8; 32];
                if c.read_exact(&mut b).is_err() {
                    let _ = tx.send(WinEvent::Gone);
                    return;
                }
                let ev = match b[0] & 0x7f {
                    0 => {
                        eprintln!("doomrs: X error {} (request {}.{})", b[1], b[10], u16_at(&b, 8));
                        None
                    }
                    1 | 35 => {
                        let extra = u32_at(&b, 4) as usize * 4;
                        let mut skip = vec![0u8; extra];
                        if c.read_exact(&mut skip).is_err() {
                            let _ = tx.send(WinEvent::Gone);
                            return;
                        }
                        None
                    }
                    2 => Some(WinEvent::Key(true, b[1] as u32)),
                    3 => Some(WinEvent::Key(false, b[1] as u32)),
                    10 => Some(WinEvent::FocusOut),
                    12 => Some(WinEvent::Expose),
                    22 => Some(WinEvent::Resize(u16_at(&b, 20), u16_at(&b, 22))),
                    33 if u32_at(&b, 8) == protocols && u32_at(&b, 12) == delete => Some(WinEvent::Close),
                    _ => None,
                };
                if let Some(e) = ev {
                    if tx.send(e).is_err() {
                        return;
                    }
                }
            }
        });

        let masks = [mask_shift(m[0]), mask_shift(m[1]), mask_shift(m[2])];
        Ok(Window {
            conn,
            events: rx,
            win,
            gc,
            depth: root_depth,
            bpp: bpp as usize / 8,
            big_endian,
            masks,
            max_request,
            width: w,
            height: h,
            keymap,
            min_keycode,
            last: vec![0; SCREENW * SCREENH],
            scratch: Vec::new(),
        })
    }

    /// The events that have arrived, with key codes turned into keysyms.
    pub fn poll(&mut self) -> Vec<WinEvent> {
        let mut v = Vec::new();
        while let Ok(e) = self.events.try_recv() {
            let e = match e {
                WinEvent::Key(down, code) => {
                    let i = (code as usize).wrapping_sub(self.min_keycode as usize);
                    WinEvent::Key(down, self.keymap.get(i).copied().unwrap_or(0))
                }
                WinEvent::Resize(w, h) => {
                    if (w, h) == (self.width, self.height) {
                        continue;
                    }
                    self.width = w;
                    self.height = h;
                    e
                }
                other => other,
            };
            v.push(e);
        }
        v
    }

    fn pixel(&self, rgb: [u8; 3]) -> u32 {
        let mut p = 0;
        for (c, &(shift, bits)) in rgb.iter().zip(self.masks.iter()) {
            let v = if bits >= 8 { u32::from(*c) << (bits - 8) } else { u32::from(*c) >> (8 - bits) };
            p |= v << shift;
        }
        p
    }

    /// Shows a 320x200 screen of palette indices.
    pub fn show(&mut self, screen: &[u8], pal: &[[u8; 3]; 256]) -> io::Result<()> {
        let lut: Vec<u32> = pal.iter().map(|&c| self.pixel(c)).collect();
        for (d, &s) in self.last.iter_mut().zip(screen.iter()) {
            *d = lut[s as usize];
        }
        self.redraw(false)
    }

    /// Draws the last image again, scaled by the largest whole number that
    /// fits the window and centred on black.
    pub fn redraw(&mut self, clear: bool) -> io::Result<()> {
        let (ww, wh) = (self.width as usize, self.height as usize);
        let k = (ww / SCREENW).min(wh / SCREENH).max(1);
        let (iw, ih) = ((SCREENW * k).min(ww.max(1)), (SCREENH * k).min(wh.max(1)));
        let ox = (ww.saturating_sub(SCREENW * k)) / 2;
        let oy = (wh.saturating_sub(SCREENH * k)) / 2;
        let mut out = Vec::new();
        // The black around the picture.
        let mut clear_area = |x: usize, y: usize, w: usize, h: usize| {
            if w > 0 && h > 0 {
                out.extend(Req::new(61, 0).u32(self.win).i16(x as i16).i16(y as i16).u16(w as u16).u16(h as u16).finish());
            }
        };
        if clear || ox > 0 || oy > 0 {
            clear_area(0, 0, ww, oy);
            clear_area(0, oy + ih, ww, wh.saturating_sub(oy + ih));
            clear_area(0, oy, ox, ih);
            clear_area(ox + iw, oy, ww.saturating_sub(ox + iw), ih);
        }
        self.conn.write_all(&out)?;
        let bpp = self.bpp;
        let stride = iw * bpp;
        let stride_padded = stride + pad4(stride);
        let rows_per_req = ((self.max_request - 24) / stride_padded).max(1);
        let mut y0 = 0;
        while y0 < ih {
            let rows = rows_per_req.min(ih - y0);
            let buf = &mut self.scratch;
            buf.clear();
            let len = 24 + rows * stride_padded;
            buf.reserve(len);
            buf.extend_from_slice(&[72, 2]); // PutImage ZPixmap
            buf.extend_from_slice(&((len / 4) as u16).to_le_bytes());
            buf.extend_from_slice(&self.win.to_le_bytes());
            buf.extend_from_slice(&self.gc.to_le_bytes());
            buf.extend_from_slice(&(iw as u16).to_le_bytes());
            buf.extend_from_slice(&(rows as u16).to_le_bytes());
            buf.extend_from_slice(&(ox as i16).to_le_bytes());
            buf.extend_from_slice(&((oy + y0) as i16).to_le_bytes());
            buf.extend_from_slice(&[0, self.depth, 0, 0]);
            for y in y0..y0 + rows {
                if y % k != 0 && y != y0 {
                    // The same source row as the line above.
                    let start = buf.len() - stride_padded;
                    buf.extend_from_within(start..start + stride_padded);
                    continue;
                }
                let src = &self.last[(y / k) * SCREENW..(y / k + 1) * SCREENW];
                for x in 0..iw {
                    let p = src[x / k];
                    let b = if self.big_endian { p.to_be_bytes() } else { p.to_le_bytes() };
                    if bpp == 4 {
                        buf.extend_from_slice(&b);
                    } else if self.big_endian {
                        buf.extend_from_slice(&b[1..4]);
                    } else {
                        buf.extend_from_slice(&b[0..3]);
                    }
                }
                buf.extend(std::iter::repeat(0).take(stride_padded - stride));
            }
            self.conn.write_all(buf)?;
            y0 += rows;
        }
        self.conn.flush()
    }
}

/// The Doom key for an X keysym, as doomgeneric's SDL frontend maps keys.
pub fn doom_key(sym: u32) -> Option<u8> {
    Some(match sym {
        0xff0d | 0xff8d => 13,  // Return, KP_Enter: KEY_ENTER
        0xff1b => 27,           // Escape
        0xff51 => 0xac,         // Left
        0xff52 => 0xad,         // Up
        0xff53 => 0xae,         // Right
        0xff54 => 0xaf,         // Down
        0xffe3 | 0xffe4 => 0xa3, // Control: KEY_FIRE
        0x20 => 0xa2,           // space: KEY_USE
        0xffe1 | 0xffe2 => 0x80 + 0x36, // Shift: KEY_RSHIFT
        0xffe9 | 0xffea | 0xff7e | 0xfe03 => 0x80 + 0x38, // Alt: KEY_LALT
        0xffbe..=0xffc7 => (0x80 + 0x3b + (sym - 0xffbe)) as u8, // F1..F10
        0xffc8 => 0x80 + 0x57,  // F11
        0xffc9 => 0x80 + 0x58,  // F12
        0xff09 => 9,            // Tab
        0xff08 => 0x7f,         // BackSpace: KEY_BACKSPACE
        0xff13 => 0xff,         // Pause
        0x3d | 0x2b | 0xffab => 0x3d, // = + KP_Add: KEY_EQUALS
        0x2d | 0xffad => 0x2d,  // - KP_Subtract: KEY_MINUS
        0x21..=0x7e => (sym as u8).to_ascii_lowercase(),
        _ => return None,
    })
}
