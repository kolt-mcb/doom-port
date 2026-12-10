//! Music: MUS and standard MIDI lumps read into one list of timed MIDI
//! events, played by a small two-operator FM synth of our own (the
//! original's OPL sound, roughly: a modulator bending a carrier's phase).

/// A channel message, MIDI style (channel 9 is percussion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ev {
    NoteOff(u8, u8),
    NoteOn(u8, u8, u8),
    Program(u8, u8),
    Control(u8, u8, u8),
    /// 14-bit pitch bend, 8192 = centre.
    Bend(u8, u16),
}

/// A song: events at times in microseconds from its start.
#[derive(Debug, Default)]
pub struct Song {
    pub events: Vec<(u64, Ev)>,
    pub length: u64,
}

/// Reads a MUS or MIDI lump.
pub fn parse(data: &[u8]) -> Option<Song> {
    if data.starts_with(b"MUS\x1a") {
        parse_mus(data)
    } else if data.starts_with(b"MThd") {
        parse_midi(data)
    } else {
        None
    }
}

fn parse_mus(d: &[u8]) -> Option<Song> {
    let u16le = |i: usize| -> Option<usize> { Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize) };
    let len = u16le(4)?;
    let start = u16le(6)?;
    let end = (start + len).min(d.len());
    let mut i = start;
    let mut tick: u64 = 0;
    let mut vel = [127u8; 16];
    let mut events = Vec::new();
    // MUS channel 15 is percussion (MIDI 9); MUS 9 moves to MIDI 15.
    let chan = |c: u8| match c {
        15 => 9,
        9 => 15,
        c => c,
    };
    let us = |t: u64| t * 1_000_000 / 140;
    while i < end {
        let b = d[i];
        i += 1;
        let ch = chan(b & 15);
        let mut next = || -> Option<u8> {
            let v = *d.get(i)?;
            i += 1;
            Some(v)
        };
        let ev = match (b >> 4) & 7 {
            0 => Some(Ev::NoteOff(ch, next()? & 127)),
            1 => {
                let n = next()?;
                if n & 128 != 0 {
                    vel[ch as usize] = next()? & 127;
                }
                Some(Ev::NoteOn(ch, n & 127, vel[ch as usize]))
            }
            2 => Some(Ev::Bend(ch, u16::from(next()?) * 64)),
            3 => {
                let c = match next()? {
                    10 => 120,
                    11 => 123,
                    12 => 126,
                    13 => 127,
                    14 => 121,
                    _ => 0,
                };
                (c != 0).then_some(Ev::Control(ch, c, 0))
            }
            4 => {
                let (c, v) = (next()?, next()? & 127);
                match c {
                    0 => Some(Ev::Program(ch, v)),
                    1..=9 => Some(Ev::Control(ch, [0, 0, 1, 7, 10, 11, 91, 93, 64, 67][c as usize], v)),
                    _ => None,
                }
            }
            5 => None,
            6 => break,
            _ => None,
        };
        if let Some(e) = ev {
            events.push((us(tick), e));
        }
        if b & 128 != 0 {
            let mut delay: u64 = 0;
            loop {
                let Some(&v) = d.get(i) else { break };
                i += 1;
                delay = delay * 128 + u64::from(v & 127);
                if v & 128 == 0 {
                    break;
                }
            }
            tick += delay;
        }
    }
    Some(Song { events, length: us(tick) })
}

fn parse_midi(d: &[u8]) -> Option<Song> {
    let be32 = |i: usize| -> Option<u32> { Some(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?)) };
    let hlen = be32(4)? as usize;
    let ntracks = u16::from_be_bytes([*d.get(10)?, *d.get(11)?]) as usize;
    let division = u16::from_be_bytes([*d.get(12)?, *d.get(13)?]);
    if division & 0x8000 != 0 || division == 0 {
        return None;
    }
    // (tick, order, event or tempo)
    enum Item {
        Ev(Ev),
        Tempo(u32),
    }
    let mut items: Vec<(u64, usize, Item)> = Vec::new();
    let mut p = 8 + hlen;
    for _ in 0..ntracks {
        if d.get(p..p + 4)? != b"MTrk" {
            break;
        }
        let tlen = be32(p + 4)? as usize;
        let tr = d.get(p + 8..(p + 8 + tlen).min(d.len()))?;
        p += 8 + tlen;
        let mut i = 0;
        let mut tick = 0u64;
        let mut status = 0u8;
        let vlq = |i: &mut usize| -> Option<u64> {
            let mut v = 0u64;
            loop {
                let b = *tr.get(*i)?;
                *i += 1;
                v = (v << 7) | u64::from(b & 127);
                if b & 128 == 0 {
                    return Some(v);
                }
            }
        };
        while i < tr.len() {
            let Some(dt) = vlq(&mut i) else { break };
            tick += dt;
            let Some(&b0) = tr.get(i) else { break };
            if b0 & 0x80 != 0 {
                status = b0;
                i += 1;
            }
            match status {
                0xff => {
                    let Some(&ty) = tr.get(i) else { break };
                    i += 1;
                    let Some(n) = vlq(&mut i) else { break };
                    let n = n as usize;
                    if ty == 0x51 && n == 3 && i + 3 <= tr.len() {
                        let t = (u32::from(tr[i]) << 16) | (u32::from(tr[i + 1]) << 8) | u32::from(tr[i + 2]);
                        items.push((tick, items.len(), Item::Tempo(t)));
                    }
                    i += n;
                    if ty == 0x2f {
                        break;
                    }
                    status = 0;
                }
                0xf0 | 0xf7 => {
                    let Some(n) = vlq(&mut i) else { break };
                    i += n as usize;
                    status = 0;
                }
                s if s >= 0x80 => {
                    let ch = s & 15;
                    let nargs = if matches!(s >> 4, 0xc | 0xd) { 1 } else { 2 };
                    let Some(a) = tr.get(i..i + nargs) else { break };
                    i += nargs;
                    let ev = match s >> 4 {
                        0x8 => Some(Ev::NoteOff(ch, a[0] & 127)),
                        0x9 if a[1] == 0 => Some(Ev::NoteOff(ch, a[0] & 127)),
                        0x9 => Some(Ev::NoteOn(ch, a[0] & 127, a[1] & 127)),
                        0xb => Some(Ev::Control(ch, a[0] & 127, a[1] & 127)),
                        0xc => Some(Ev::Program(ch, a[0] & 127)),
                        0xe => Some(Ev::Bend(ch, u16::from(a[0] & 127) | (u16::from(a[1] & 127) << 7))),
                        _ => None,
                    };
                    if let Some(e) = ev {
                        items.push((tick, items.len(), Item::Ev(e)));
                    }
                }
                _ => break,
            }
        }
    }
    items.sort_by_key(|x| (x.0, x.1));
    let mut events = Vec::with_capacity(items.len());
    let (mut last_tick, mut last_us, mut tempo) = (0u64, 0u64, 500_000u64);
    for (tick, _, it) in items {
        let now = last_us + (tick - last_tick) * tempo / u64::from(division);
        last_tick = tick;
        last_us = now;
        match it {
            Item::Tempo(t) => tempo = u64::from(t),
            Item::Ev(e) => events.push((now, e)),
        }
    }
    Some(Song { events, length: last_us })
}

const MAXVOICES: usize = 32;
const TAU: f32 = std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct Voice {
    on: bool,
    ch: u8,
    note: u8,
    vel: f32,
    /// Released: fading out.
    released: bool,
    env: f32,
    age: u64,
    phase: f32,
    mphase: f32,
    /// Percussion: noise state and its own pitch drop.
    drum: Option<Drum>,
    t: f32,
}

#[derive(Clone, Copy)]
struct Drum {
    tone: f32,
    noise: f32,
    decay: f32,
    seed: u32,
    lp: f32,
}

#[derive(Clone, Copy)]
struct Channel {
    program: u8,
    volume: f32,
    expression: f32,
    pan: f32,
    bend: f32,
    sustain: bool,
}

impl Default for Channel {
    fn default() -> Self {
        Channel { program: 0, volume: 100.0 / 127.0, expression: 1.0, pan: 0.5, bend: 0.0, sustain: false }
    }
}

/// The sound of a General MIDI program: modulator ratio, modulation index,
/// attack, decay to sustain level, sustain level, release (seconds).
fn patch(program: u8) -> (f32, f32, f32, f32, f32, f32) {
    match program / 8 {
        0 => (1.0, 1.2, 0.002, 0.6, 0.3, 0.25),  // piano
        1 => (3.5, 0.8, 0.002, 0.4, 0.0, 0.2),   // chromatic percussion
        2 => (1.0, 0.6, 0.01, 0.1, 0.9, 0.1),    // organ
        3 => (1.0, 1.8, 0.002, 0.5, 0.35, 0.15), // guitar
        4 => (1.0, 1.5, 0.004, 0.3, 0.6, 0.1),   // bass
        5 | 6 => (1.0, 0.9, 0.05, 0.2, 0.8, 0.25), // strings, ensemble
        7 | 8 => (1.0, 1.3, 0.02, 0.2, 0.8, 0.12), // brass, reed
        9 => (2.0, 0.4, 0.03, 0.2, 0.8, 0.15),   // pipe
        10 => (1.0, 2.5, 0.005, 0.3, 0.7, 0.1),  // synth lead
        11 => (0.5, 1.0, 0.1, 0.3, 0.8, 0.4),    // synth pad
        _ => (1.4, 1.6, 0.005, 0.4, 0.4, 0.2),
    }
}

pub struct Synth {
    rate: f32,
    song: Option<Song>,
    looping: bool,
    pos: usize,
    /// Song time in microseconds.
    now: f64,
    pub paused: bool,
    pub volume: f32,
    voices: [Voice; MAXVOICES],
    channels: [Channel; 16],
    clock: u64,
}

impl Synth {
    pub fn new(rate: u32) -> Synth {
        let v = Voice {
            on: false,
            ch: 0,
            note: 0,
            vel: 0.0,
            released: false,
            env: 0.0,
            age: 0,
            phase: 0.0,
            mphase: 0.0,
            drum: None,
            t: 0.0,
        };
        Synth {
            rate: rate as f32,
            song: None,
            looping: false,
            pos: 0,
            now: 0.0,
            paused: false,
            volume: 1.0,
            voices: [v; MAXVOICES],
            channels: [Channel::default(); 16],
            clock: 0,
        }
    }

    pub fn play(&mut self, song: Song, looping: bool) {
        self.stop();
        self.song = Some(song);
        self.looping = looping;
        self.pos = 0;
        self.now = 0.0;
        self.paused = false;
        self.channels = [Channel::default(); 16];
    }

    pub fn stop(&mut self) {
        self.song = None;
        for v in self.voices.iter_mut() {
            v.on = false;
        }
    }

    fn note_on(&mut self, ch: u8, note: u8, vel: u8) {
        if vel == 0 {
            return self.note_off(ch, note);
        }
        self.clock += 1;
        let slot = self
            .voices
            .iter()
            .position(|v| !v.on)
            .or_else(|| self.voices.iter().enumerate().filter(|(_, v)| v.released).min_by_key(|(_, v)| v.age).map(|(i, _)| i))
            .or_else(|| self.voices.iter().enumerate().min_by_key(|(_, v)| v.age).map(|(i, _)| i))
            .unwrap_or(0);
        let drum = (ch == 9).then(|| {
            // A few families of the General MIDI drum map.
            let (tone, noise, decay) = match note {
                35 | 36 => (60.0, 0.15, 0.25),            // kick
                38 | 40 => (190.0, 0.8, 0.18),            // snare
                37 | 39 => (300.0, 0.7, 0.1),             // stick, clap
                41 | 43 | 45 | 47 | 48 | 50 => (90.0 + (note as f32 - 41.0) * 12.0, 0.3, 0.3), // toms
                42 | 44 => (0.0, 1.0, 0.05),              // closed hi-hat
                46 => (0.0, 1.0, 0.3),                    // open hi-hat
                49 | 52 | 55 | 57 => (0.0, 1.0, 0.9),     // crash
                51 | 53 | 59 => (0.0, 0.9, 0.5),          // ride
                _ => (400.0, 0.6, 0.15),
            };
            Drum { tone, noise, decay, seed: 0x1234_5678 ^ u32::from(note) * 7919, lp: 0.0 }
        });
        self.voices[slot] = Voice {
            on: true,
            ch,
            note,
            vel: f32::from(vel) / 127.0,
            released: false,
            env: 0.0,
            age: self.clock,
            phase: 0.0,
            mphase: 0.0,
            drum,
            t: 0.0,
        };
    }

    fn note_off(&mut self, ch: u8, note: u8) {
        if self.channels[ch as usize].sustain {
            return;
        }
        for v in self.voices.iter_mut() {
            if v.on && v.ch == ch && v.note == note && v.drum.is_none() {
                v.released = true;
            }
        }
    }

    fn apply(&mut self, e: Ev) {
        match e {
            Ev::NoteOn(c, n, v) => self.note_on(c, n, v),
            Ev::NoteOff(c, n) => self.note_off(c, n),
            Ev::Program(c, p) => self.channels[c as usize].program = p,
            Ev::Bend(c, b) => self.channels[c as usize].bend = (f32::from(b) - 8192.0) / 8192.0 * 2.0,
            Ev::Control(c, n, v) => {
                let ch = &mut self.channels[c as usize];
                let f = f32::from(v) / 127.0;
                match n {
                    7 => ch.volume = f,
                    10 => ch.pan = f,
                    11 => ch.expression = f,
                    64 => {
                        ch.sustain = v >= 64;
                        if !ch.sustain {
                            for vo in self.voices.iter_mut() {
                                if vo.on && vo.ch == c && vo.drum.is_none() {
                                    vo.released = true;
                                }
                            }
                        }
                    }
                    120 | 123 => {
                        for vo in self.voices.iter_mut() {
                            if vo.ch == c {
                                if n == 120 {
                                    vo.on = false;
                                } else {
                                    vo.released = true;
                                }
                            }
                        }
                    }
                    121 => {
                        let p = ch.program;
                        *ch = Channel { program: p, ..Channel::default() };
                    }
                    _ => {}
                }
            }
        }
    }

    /// Adds `out.len() / 2` stereo frames of music to `out`.
    pub fn render(&mut self, out: &mut [f32]) {
        if self.song.is_none() || self.paused {
            return;
        }
        let dt_us = 1_000_000.0 / f64::from(self.rate);
        let dt = 1.0 / self.rate;
        for frame in out.chunks_exact_mut(2) {
            // Events due by now.
            loop {
                let Some(song) = self.song.as_ref() else { return };
                if self.pos < song.events.len() {
                    let (t, e) = song.events[self.pos];
                    if t as f64 > self.now {
                        break;
                    }
                    self.pos += 1;
                    self.apply(e);
                } else if self.now >= song.length as f64 {
                    // A song with no delays at all cannot loop: it would
                    // replay its events forever without time moving on.
                    if self.looping && song.length > 0 {
                        self.pos = 0;
                        self.now = 0.0;
                        for v in self.voices.iter_mut() {
                            v.released = true;
                        }
                    } else {
                        self.song = None;
                        return;
                    }
                } else {
                    break;
                }
            }
            self.now += dt_us;
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for v in self.voices.iter_mut() {
                if !v.on {
                    continue;
                }
                let ch = self.channels[v.ch as usize];
                let s = if let Some(d) = v.drum.as_mut() {
                    v.t += dt;
                    let env = (-v.t / d.decay * 4.0).exp();
                    if v.t > d.decay * 2.0 {
                        v.on = false;
                        continue;
                    }
                    d.seed ^= d.seed << 13;
                    d.seed ^= d.seed >> 17;
                    d.seed ^= d.seed << 5;
                    let n = (d.seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                    // Hi-hats and cymbals: bright noise; drums: darker.
                    let k = if d.tone == 0.0 { 0.9 } else { 0.25 };
                    d.lp += (n - d.lp) * k;
                    let noise = if d.tone == 0.0 { n - d.lp * 0.5 } else { d.lp };
                    let f = d.tone * (1.0 + 1.5 * (-v.t * 30.0).exp());
                    v.phase = (v.phase + f * dt).fract();
                    env * (noise * d.noise + (v.phase * TAU).sin() * (1.0 - d.noise))
                } else {
                    let (ratio, index, attack, decay, sustain, release) = patch(ch.program);
                    if v.released {
                        v.env -= dt / release;
                        if v.env <= 0.0 {
                            v.on = false;
                            continue;
                        }
                    } else if v.t < attack {
                        v.env = v.t / attack;
                    } else {
                        let x = ((v.t - attack) / decay).min(1.0);
                        v.env = 1.0 + (sustain.max(0.05) - 1.0) * x;
                        if sustain == 0.0 && v.t > attack + decay * 3.0 {
                            v.released = true;
                        }
                    }
                    v.t += dt;
                    let f = 440.0 * ((f32::from(v.note) - 69.0 + ch.bend) / 12.0).exp2();
                    v.phase = (v.phase + f * dt).fract();
                    v.mphase = (v.mphase + f * ratio * dt).fract();
                    let m = (v.mphase * TAU).sin() * index * (0.4 + 0.6 * v.env);
                    v.env * (v.phase * TAU + m).sin()
                };
                let a = s * v.vel * ch.volume * ch.expression * 0.22;
                l += a * (1.0 - ch.pan).sqrt();
                r += a * ch.pan.sqrt();
            }
            frame[0] += l * self.volume;
            frame[1] += r * self.volume;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mus_events_and_timing() {
        // Header, then: play note 60 vol 100 on MUS channel 0, delay 140
        // ticks (1 s), release note 60, score end.
        let mut d = b"MUS\x1a".to_vec();
        let score = [0x90u8, 0x80 | 60, 100, 0x81, 0x0c, 0x00, 60, 0x60];
        d.extend_from_slice(&(score.len() as u16).to_le_bytes());
        d.extend_from_slice(&16u16.to_le_bytes());
        d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]);
        d.extend_from_slice(&score);
        let s = parse(&d).unwrap();
        assert_eq!(s.events, vec![(0, Ev::NoteOn(0, 60, 100)), (1_000_000, Ev::NoteOff(0, 60))]);
        assert_eq!(s.length, 1_000_000);
    }

    #[test]
    fn midi_tempo() {
        // One track, 96 ticks per quarter, tempo 250000 us per quarter,
        // note on at 0 and off at 96 ticks (0.25 s).
        let mut tr = vec![0x00, 0xff, 0x51, 0x03, 0x03, 0xd0, 0x90];
        tr.extend_from_slice(&[0x00, 0x90, 64, 90, 0x60, 0x80, 64, 0, 0x00, 0xff, 0x2f, 0x00]);
        let mut d = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk".to_vec();
        d.extend_from_slice(&(tr.len() as u32).to_be_bytes());
        d.extend_from_slice(&tr);
        let s = parse(&d).unwrap();
        assert_eq!(s.events, vec![(0, Ev::NoteOn(0, 64, 90)), (250_000, Ev::NoteOff(0, 64))]);
    }

    #[test]
    fn synth_makes_sound() {
        let mut sy = Synth::new(44100);
        sy.play(Song { events: vec![(0, Ev::NoteOn(0, 69, 127))], length: 2_000_000 }, false);
        let mut buf = vec![0.0f32; 2 * 4410];
        sy.render(&mut buf);
        let rms = (buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32).sqrt();
        assert!(rms > 0.01, "rms {rms}");
    }

    #[test]
    fn zero_length_looping_song_stops() {
        let mut sy = Synth::new(44100);
        sy.play(Song { events: vec![(0, Ev::NoteOn(0, 69, 127))], length: 0 }, true);
        let mut buf = vec![0.0f32; 2 * 441];
        sy.render(&mut buf);
        assert!(sy.song.is_none());
    }
}
