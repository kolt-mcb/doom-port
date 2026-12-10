//! A PulseAudio playback stream spoken directly over the native protocol
//! socket: authenticate with the cookie, open one stereo s16le stream,
//! and send it audio as the server asks for it.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

const CMD_ERROR: u32 = 0;
const CMD_REPLY: u32 = 2;
const CMD_CREATE_PLAYBACK_STREAM: u32 = 3;
const CMD_AUTH: u32 = 8;
const CMD_SET_CLIENT_NAME: u32 = 9;
const CMD_REQUEST: u32 = 61;
/// The protocol version this client speaks.
const VERSION: u32 = 32;
const NO_CHANNEL: u32 = 0xffff_ffff;
const SAMPLE_S16LE: u8 = 3;

fn err<T>(msg: impl Into<String>) -> io::Result<T> {
    Err(io::Error::new(io::ErrorKind::Other, msg.into()))
}

/// A tagstruct being built.
#[derive(Default)]
struct Tags(Vec<u8>);

impl Tags {
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.push(b'L');
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(b'B');
        self.0.push(v);
        self
    }
    fn bool(&mut self, v: bool) -> &mut Self {
        self.0.push(if v { b'1' } else { b'0' });
        self
    }
    fn str(&mut self, s: Option<&str>) -> &mut Self {
        match s {
            Some(s) => {
                self.0.push(b't');
                self.0.extend_from_slice(s.as_bytes());
                self.0.push(0);
            }
            None => self.0.push(b'N'),
        }
        self
    }
    fn arbitrary(&mut self, b: &[u8]) -> &mut Self {
        self.0.push(b'x');
        self.0.extend_from_slice(&(b.len() as u32).to_be_bytes());
        self.0.extend_from_slice(b);
        self
    }
    fn proplist(&mut self, props: &[(&str, &str)]) -> &mut Self {
        self.0.push(b'P');
        for (k, v) in props {
            self.str(Some(k));
            let mut val = v.as_bytes().to_vec();
            val.push(0);
            self.u32(val.len() as u32);
            self.arbitrary(&val);
        }
        self.str(None)
    }
    fn sample_spec(&mut self, format: u8, channels: u8, rate: u32) -> &mut Self {
        self.0.push(b'a');
        self.0.push(format);
        self.0.push(channels);
        self.0.extend_from_slice(&rate.to_be_bytes());
        self
    }
    fn channel_map(&mut self, positions: &[u8]) -> &mut Self {
        self.0.push(b'm');
        self.0.push(positions.len() as u8);
        self.0.extend_from_slice(positions);
        self
    }
    fn cvolume(&mut self, vols: &[u32]) -> &mut Self {
        self.0.push(b'v');
        self.0.push(vols.len() as u8);
        for v in vols {
            self.0.extend_from_slice(&v.to_be_bytes());
        }
        self
    }
}

/// Reads `L` values from the start of a tagstruct (the command, the tag
/// and what follows), stopping at the first value of another type.
fn read_u32s(b: &[u8], max: usize) -> Vec<u32> {
    let mut v = Vec::new();
    let mut i = 0;
    while v.len() < max && i + 5 <= b.len() && b[i] == b'L' {
        v.push(u32::from_be_bytes([b[i + 1], b[i + 2], b[i + 3], b[i + 4]]));
        i += 5;
    }
    v
}

fn packet(channel: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(20 + payload.len());
    for v in [payload.len() as u32, channel, 0, 0, 0] {
        p.extend_from_slice(&v.to_be_bytes());
    }
    p.extend_from_slice(payload);
    p
}

fn read_packet(s: &mut UnixStream) -> io::Result<(u32, Vec<u8>)> {
    let mut h = [0u8; 20];
    s.read_exact(&mut h)?;
    let len = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as usize;
    let channel = u32::from_be_bytes([h[4], h[5], h[6], h[7]]);
    if len > 16 << 20 {
        return err("PulseAudio sent an oversized packet");
    }
    let mut b = vec![0u8; len];
    s.read_exact(&mut b)?;
    Ok((channel, b))
}

/// Sends a command and waits for its reply (its values after the tag).
fn call(s: &mut UnixStream, tag: u32, t: &Tags, what: &str) -> io::Result<Vec<u8>> {
    s.write_all(&packet(NO_CHANNEL, &t.0))?;
    loop {
        let (ch, b) = read_packet(s)?;
        if ch != NO_CHANNEL {
            continue;
        }
        let v = read_u32s(&b, 3);
        if v.len() < 2 || v[1] != tag {
            continue;
        }
        match v[0] {
            CMD_REPLY => return Ok(b[10..].to_vec()),
            CMD_ERROR => return err(format!("PulseAudio refused {what} (error {})", v.get(2).copied().unwrap_or(0))),
            c => return err(format!("PulseAudio answered {what} with command {c}")),
        }
    }
}

fn socket_path() -> Option<String> {
    if let Ok(s) = std::env::var("PULSE_SERVER") {
        for part in s.split_whitespace() {
            let p = part.strip_prefix("unix:").unwrap_or(part);
            if p.starts_with('/') {
                return Some(p.to_string());
            }
        }
    }
    let mut cands = Vec::new();
    if let Ok(d) = std::env::var("XDG_RUNTIME_DIR") {
        cands.push(format!("{d}/pulse/native"));
    }
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        if let Some(uid) = st.lines().find_map(|l| l.strip_prefix("Uid:")).and_then(|l| l.split_whitespace().next()) {
            cands.push(format!("/run/user/{uid}/pulse/native"));
        }
    }
    cands.push("/var/run/pulse/native".to_string());
    cands.into_iter().find(|p| std::path::Path::new(p).exists())
}

fn cookie() -> Vec<u8> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("PULSE_COOKIE") {
        paths.push(std::path::PathBuf::from(p));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    if let Some(c) = config {
        paths.push(c.join("pulse").join("cookie"));
    }
    if let Some(h) = std::env::var_os("HOME") {
        paths.push(std::path::PathBuf::from(h).join(".pulse-cookie"));
    }
    for p in paths {
        if let Ok(c) = std::fs::read(p) {
            if c.len() == 256 {
                return c;
            }
        }
    }
    vec![0; 256]
}

/// How many bytes the server has asked for and not yet been sent.
pub struct Credit {
    bytes: Mutex<(i64, bool)>,
    cv: Condvar,
}

impl Credit {
    /// Waits until the server wants at least `min` bytes (or the
    /// connection is gone) and returns how many it wants, at most `max`.
    pub fn take(&self, min: i64, max: i64) -> Option<usize> {
        let mut g = self.bytes.lock().ok()?;
        while g.0 < min && !g.1 {
            g = self.cv.wait(g).ok()?;
        }
        if g.1 {
            return None;
        }
        let n = g.0.min(max);
        g.0 -= n;
        Some(n as usize)
    }
}

pub struct Stream {
    sock: UnixStream,
    channel: u32,
    pub credit: Arc<Credit>,
}

impl Stream {
    /// Connects and opens a stereo s16le playback stream at `rate` Hz
    /// with about `latency_ms` of buffering.
    pub fn open(rate: u32, latency_ms: u32) -> io::Result<Stream> {
        let Some(path) = socket_path() else { return err("no PulseAudio socket found") };
        let mut s = UnixStream::connect(&path).map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
        let mut t = Tags::default();
        t.u32(CMD_AUTH).u32(1).u32(VERSION).arbitrary(&cookie());
        let r = call(&mut s, 1, &t, "the cookie")?;
        let server = read_u32s(&r, 1).first().copied().unwrap_or(0) & 0xffff;
        let v = server.min(VERSION);
        if v < 13 {
            return err(format!("PulseAudio protocol version {server} is too old"));
        }
        let mut t = Tags::default();
        t.u32(CMD_SET_CLIENT_NAME).u32(2).proplist(&[("application.name", "doomrs"), ("application.id", "doomrs")]);
        call(&mut s, 2, &t, "the client name")?;

        let frame = 4u32;
        let tlength = rate * frame * latency_ms / 1000;
        let mut t = Tags::default();
        t.u32(CMD_CREATE_PLAYBACK_STREAM).u32(3);
        t.sample_spec(SAMPLE_S16LE, 2, rate).channel_map(&[1, 2]);
        t.u32(0xffff_ffff).str(None); // the default sink
        t.u32(0xffff_ffff); // maxlength
        t.bool(false); // corked
        t.u32(tlength).u32(0xffff_ffff).u32(0xffff_ffff); // tlength, prebuf, minreq
        t.u32(0); // sync id
        t.cvolume(&[0x10000, 0x10000]);
        // no_remap no_remix fix_format fix_rate fix_channels no_move variable_rate
        for _ in 0..7 {
            t.bool(false);
        }
        t.bool(false).bool(true); // start muted, adjust latency
        t.proplist(&[("media.name", "doomrs"), ("media.role", "game"), ("application.name", "doomrs")]);
        if v >= 14 {
            t.bool(false).bool(false); // volume set, early requests
        }
        if v >= 15 {
            t.bool(false).bool(false).bool(false); // muted set, dont inhibit auto suspend, fail on suspend
        }
        if v >= 17 {
            t.bool(false); // relative volume
        }
        if v >= 18 {
            t.bool(false); // passthrough
        }
        if v >= 21 {
            t.u8(0); // no format list: the sample spec above
        }
        let r = call(&mut s, 3, &t, "the playback stream")?;
        let vals = read_u32s(&r, 3);
        if vals.len() < 3 {
            return err("short reply to the playback stream");
        }
        let (channel, missing) = (vals[0], vals[2]);
        let credit = Arc::new(Credit { bytes: Mutex::new((i64::from(missing), false)), cv: Condvar::new() });
        let mut reader = s.try_clone()?;
        let c2 = Arc::clone(&credit);
        thread::spawn(move || {
            loop {
                match read_packet(&mut reader) {
                    Ok((NO_CHANNEL, b)) => {
                        let v = read_u32s(&b, 4);
                        if v.len() == 4 && v[0] == CMD_REQUEST && v[2] == channel {
                            if let Ok(mut g) = c2.bytes.lock() {
                                g.0 += i64::from(v[3]);
                            }
                            c2.cv.notify_all();
                        }
                    }
                    Ok(_) => {}
                    Err(_) => {
                        if let Ok(mut g) = c2.bytes.lock() {
                            g.1 = true;
                        }
                        c2.cv.notify_all();
                        return;
                    }
                }
            }
        });
        Ok(Stream { sock: s, channel, credit })
    }

    /// Sends interleaved stereo samples.
    pub fn write(&mut self, samples: &[i16]) -> io::Result<()> {
        let mut b = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            b.extend_from_slice(&s.to_le_bytes());
        }
        self.sock.write_all(&packet(self.channel, &b))
    }
}
