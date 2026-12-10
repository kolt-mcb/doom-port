//! The sound card side: a thread that mixes the sound effects (DMX lumps)
//! on the game's channels with the music and sends the result to
//! PulseAudio.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use crate::music::{Song, Synth};
use crate::pulse;

pub const RATE: u32 = 44100;
/// Mixing block: about 6 ms.
const BLOCK: usize = 256;

pub enum Msg {
    /// Start a sound on a channel: 8-bit unsigned samples at a rate, the
    /// volume (0-127) and the stereo separation (0-254, 128 = centre).
    Start { ch: usize, samples: Arc<Vec<u8>>, rate: u32, vol: i32, sep: i32 },
    Param { ch: usize, vol: i32, sep: i32 },
    Stop { ch: usize },
    Music(Option<(Song, bool)>),
    MusicVolume(i32),
    MusicPause(bool),
}

struct Sfx {
    samples: Arc<Vec<u8>>,
    /// Position in source samples, 16.16 fixed point, and its step.
    pos: u64,
    step: u64,
    left: f32,
    right: f32,
}

/// `I_SDL_UpdateSoundParams`: the left and right gains of a channel.
fn gains(vol: i32, sep: i32) -> (f32, f32) {
    let left = ((254 - sep) * vol / 127).clamp(0, 255);
    let right = (sep * vol / 127).clamp(0, 255);
    (left as f32 / 255.0, right as f32 / 255.0)
}

pub struct Audio {
    tx: Sender<Msg>,
}

impl Audio {
    /// Opens the sound output; `None` (after saying why) if there is none.
    pub fn open() -> Option<Audio> {
        let mut stream = match pulse::Stream::open(RATE, 60) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("doomrs: no sound: {e}");
                return None;
            }
        };
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || mix_loop(&mut stream, rx));
        Some(Audio { tx })
    }

    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }
}

fn mix_loop(stream: &mut pulse::Stream, rx: Receiver<Msg>) {
    let mut chans: Vec<Option<Sfx>> = Vec::new();
    let mut synth = Synth::new(RATE);
    let mut mix = vec![0f32; BLOCK * 2];
    let mut pcm = vec![0i16; BLOCK * 2];
    let credit = Arc::clone(&stream.credit);
    loop {
        let Some(bytes) = credit.take(4, (BLOCK * 4) as i64) else { return };
        let frames = bytes / 4;
        loop {
            match rx.try_recv() {
                Ok(m) => match m {
                    Msg::Start { ch, samples, rate, vol, sep } => {
                        if chans.len() <= ch {
                            chans.resize_with(ch + 1, || None);
                        }
                        let (left, right) = gains(vol, sep);
                        let step = (u64::from(rate) << 16) / u64::from(RATE);
                        chans[ch] = Some(Sfx { samples, pos: 0, step, left, right });
                    }
                    Msg::Param { ch, vol, sep } => {
                        if let Some(Some(s)) = chans.get_mut(ch) {
                            (s.left, s.right) = gains(vol, sep);
                        }
                    }
                    Msg::Stop { ch } => {
                        if let Some(c) = chans.get_mut(ch) {
                            *c = None;
                        }
                    }
                    Msg::Music(Some((song, looping))) => synth.play(song, looping),
                    Msg::Music(None) => synth.stop(),
                    Msg::MusicVolume(v) => synth.volume = v.clamp(0, 127) as f32 / 127.0,
                    Msg::MusicPause(p) => synth.paused = p,
                },
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        let out = &mut mix[..frames * 2];
        out.fill(0.0);
        for c in chans.iter_mut() {
            let Some(s) = c else { continue };
            let n = s.samples.len() as u64;
            let mut done = false;
            for f in out.chunks_exact_mut(2) {
                let i = s.pos >> 16;
                if i >= n {
                    done = true;
                    break;
                }
                let a = (f32::from(s.samples[i as usize]) - 128.0) / 128.0;
                let b = s.samples.get(i as usize + 1).map_or(a, |&x| (f32::from(x) - 128.0) / 128.0);
                let fr = (s.pos & 0xffff) as f32 / 65536.0;
                let v = a + (b - a) * fr;
                f[0] += v * s.left;
                f[1] += v * s.right;
                s.pos += s.step;
            }
            if done || s.pos >> 16 >= n {
                *c = None;
            }
        }
        synth.render(out);
        for (d, &v) in pcm.iter_mut().zip(out.iter()) {
            *d = (v * 0.8 * 32767.0).clamp(-32768.0, 32767.0) as i16;
        }
        if stream.write(&pcm[..frames * 2]).is_err() {
            return;
        }
    }
}

/// The samples of a DMX sound lump (format 3): its rate and its 8-bit
/// samples without the 16 padding bytes at each end.
pub fn dmx_samples(lump: &[u8]) -> Option<(u32, Vec<u8>)> {
    if lump.len() < 8 || u16::from_le_bytes([lump[0], lump[1]]) != 3 {
        return None;
    }
    let rate = u32::from(u16::from_le_bytes([lump[2], lump[3]]));
    let len = (u32::from_le_bytes([lump[4], lump[5], lump[6], lump[7]]) as usize).min(lump.len() - 8);
    if len <= 32 || rate == 0 {
        return None;
    }
    Some((rate, lump[8 + 16..8 + len - 16].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separation_gains() {
        assert_eq!(gains(127, 128), (126.0 / 255.0, 128.0 / 255.0));
        assert_eq!(gains(127, 0).1, 0.0);
        assert_eq!(gains(0, 128), (0.0, 0.0));
    }

    #[test]
    fn dmx_padding() {
        let mut l = vec![3, 0, 0x11, 0x2b];
        l.extend_from_slice(&40u32.to_le_bytes());
        l.extend((0..40).map(|i| i as u8));
        let (rate, s) = dmx_samples(&l).unwrap();
        assert_eq!(rate, 11025);
        assert_eq!(s, (16..24).collect::<Vec<u8>>());
    }
}
