//! Sound effects as the play code hears them: the channels of s_sound.c
//! (`S_StartSound`, `S_StopSound`, `S_UpdateSounds`) and the harness's
//! logging sound device (ref/harness/dg_harness.c), whose lines go to
//! `World::out` in the order the calls happen.

use std::fmt::Write as _;

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::sounds::S_SFX;
use crate::tables::{finesine, ANGLETOFINESHIFT};
use crate::world::{SoundOrigin, World};

const S_CLIPPING_DIST: Fixed = 1200 * FRACUNIT;
const S_CLOSE_DIST: Fixed = 200 * FRACUNIT;
const S_ATTENUATOR: i32 = (S_CLIPPING_DIST - S_CLOSE_DIST) >> FRACBITS;
const S_STEREO_SWING: Fixed = 96 * FRACUNIT;
const NORM_SEP: i32 = 128;
const NCH: usize = 16;

/// `channel_t`.
#[derive(Clone, Copy, Debug)]
pub struct Channel {
    pub sfx: Option<usize>,
    pub origin: SoundOrigin,
    pub handle: i32,
}

/// The channels and the harness's sound device.
#[derive(Clone, Debug)]
pub struct SoundState {
    pub channels: Vec<Channel>,
    pub snd_sfx_volume: i32,
    /// Play time in ms of each sfx's DS lump.
    pub sfx_len: Vec<u32>,
    /// `chan_end` of the device.
    pub chan_end: [u32; NCH],
}

impl Default for SoundState {
    fn default() -> Self {
        SoundState {
            channels: vec![Channel { sfx: None, origin: SoundOrigin::None, handle: 0 }; 8],
            snd_sfx_volume: 64,
            sfx_len: vec![0; S_SFX.len()],
            chan_end: [0; NCH],
        }
    }
}

impl World {
    fn emit(&mut self, s: &str) {
        self.out.extend_from_slice(s.as_bytes());
    }

    /// The (x, y) an origin is heard at.
    fn origin_xy(&self, o: SoundOrigin) -> Option<(Fixed, Fixed)> {
        match o {
            SoundOrigin::None => None,
            SoundOrigin::Mobj(id) => {
                let m = self.mo(id);
                Some((m.x, m.y))
            }
            SoundOrigin::Sector(s) => Some(self.level.sectors[s].soundorg),
            // `&buttonlist[i].soundorg` read as a mobj: its x is the next
            // button's btimer and its y that button's padding.
            SoundOrigin::Button(i) => Some((self.buttonlist.get(i + 1).map_or(0, |b| b.btimer), 0)),
        }
    }

    fn device_playing(&self, ch: i32) -> bool {
        (0..NCH as i32).contains(&ch) && self.vclock < self.snd.chan_end[ch as usize]
    }

    /// `S_StopChannel`.
    pub fn stop_channel(&mut self, cnum: usize) {
        if self.snd.channels[cnum].sfx.is_some() {
            let h = self.snd.channels[cnum].handle;
            if self.device_playing(h) {
                let mut s = String::new();
                let _ = writeln!(s, "S stop {h}");
                self.emit(&s);
                if (0..NCH as i32).contains(&h) {
                    self.snd.chan_end[h as usize] = 0;
                }
            }
            self.snd.channels[cnum].sfx = None;
        }
    }

    /// The channel loop of `S_Start`.
    pub fn stop_all_channels(&mut self) {
        for c in 0..self.snd.channels.len() {
            if self.snd.channels[c].sfx.is_some() {
                self.stop_channel(c);
            }
        }
    }

    /// `S_StopSound`.
    pub fn stop_sound(&mut self, origin: SoundOrigin) {
        for c in 0..self.snd.channels.len() {
            if self.snd.channels[c].sfx.is_some() && self.snd.channels[c].origin == origin {
                self.stop_channel(c);
                break;
            }
        }
    }

    /// `S_AdjustSoundParams`.
    fn adjust_sound_params(&self, listener: usize, source: (Fixed, Fixed), vol: &mut i32, sep: &mut i32) -> bool {
        let l = self.mo(listener);
        let adx = l.x.wrapping_sub(source.0).wrapping_abs();
        let ady = l.y.wrapping_sub(source.1).wrapping_abs();
        let mut approx_dist = adx.wrapping_add(ady).wrapping_sub((if adx < ady { adx } else { ady }) >> 1);
        if self.gamemap != 8 && approx_dist > S_CLIPPING_DIST {
            return false;
        }
        let mut angle = point_to_angle2(l.x, l.y, source.0, source.1);
        if angle > l.angle {
            angle = angle.wrapping_sub(l.angle);
        } else {
            angle = angle.wrapping_add(0xffff_ffffu32.wrapping_sub(l.angle));
        }
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        *sep = 128 - (fixed_mul(S_STEREO_SWING, finesine(a)) >> FRACBITS);
        let v = self.snd.snd_sfx_volume;
        if approx_dist < S_CLOSE_DIST {
            *vol = v;
        } else if self.gamemap == 8 {
            if approx_dist > S_CLIPPING_DIST {
                approx_dist = S_CLIPPING_DIST;
            }
            *vol = 15 + ((v - 15) * ((S_CLIPPING_DIST - approx_dist) >> FRACBITS)) / S_ATTENUATOR;
        } else {
            *vol = (v * ((S_CLIPPING_DIST - approx_dist) >> FRACBITS)) / S_ATTENUATOR;
        }
        *vol > 0
    }

    /// `S_GetChannel`.
    fn get_channel(&mut self, origin: SoundOrigin, sfx: usize) -> i32 {
        let n = self.snd.channels.len();
        let mut cnum = 0;
        while cnum < n {
            let c = self.snd.channels[cnum];
            if c.sfx.is_none() {
                break;
            } else if origin != SoundOrigin::None && c.origin == origin {
                self.stop_channel(cnum);
                break;
            }
            cnum += 1;
        }
        if cnum == n {
            cnum = 0;
            while cnum < n {
                let s = self.snd.channels[cnum].sfx.unwrap_or(0);
                if S_SFX[s].priority >= S_SFX[sfx].priority {
                    break;
                }
                cnum += 1;
            }
            if cnum == n {
                return -1;
            }
            self.stop_channel(cnum);
        }
        self.snd.channels[cnum].sfx = Some(sfx);
        self.snd.channels[cnum].origin = origin;
        cnum as i32
    }

    /// `S_StartSound`.
    pub fn start_sound(&mut self, origin: SoundOrigin, sfx_id: i32) {
        let mut volume = self.snd.snd_sfx_volume;
        if sfx_id < 1 || sfx_id > S_SFX.len() as i32 {
            self.missing(&format!("Bad sfx #: {sfx_id}"));
            return;
        }
        let sfx = sfx_id as usize;
        if sfx >= S_SFX.len() {
            self.missing(&format!("Bad sfx #: {sfx_id}"));
            return;
        }
        let s = S_SFX[sfx];
        if s.link != -1 {
            volume += s.volume;
            if volume < 1 {
                return;
            }
            if volume > self.snd.snd_sfx_volume {
                volume = self.snd.snd_sfx_volume;
            }
        }
        let mut sep = NORM_SEP;
        let listener = self.players[self.consoleplayer].mo;
        let is_listener = matches!(origin, SoundOrigin::Mobj(id) if Some(id) == listener);
        if origin != SoundOrigin::None && !is_listener {
            let Some(l) = listener else {
                self.missing("sound without a listener");
                return;
            };
            let Some(pos) = self.origin_xy(origin) else { return };
            let rc = self.adjust_sound_params(l, pos, &mut volume, &mut sep);
            let lm = self.mo(l);
            if pos.0 == lm.x && pos.1 == lm.y {
                sep = NORM_SEP;
            }
            if !rc {
                return;
            }
        }
        self.stop_sound(origin);
        let cnum = self.get_channel(origin, sfx);
        if cnum < 0 {
            return;
        }
        let (vol, sep) = (volume.clamp(0, 127), sep.clamp(0, 254));
        let mut line = String::new();
        let _ = writeln!(line, "S start {} {} {} {}", s.name, cnum, vol, sep);
        self.emit(&line);
        if (0..NCH as i32).contains(&cnum) {
            self.snd.chan_end[cnum as usize] = self.vclock.wrapping_add(self.snd.sfx_len[sfx]);
        }
        self.snd.channels[cnum as usize].handle = cnum;
    }

    /// `S_UpdateSounds`.
    pub fn update_sounds(&mut self, listener: Option<usize>) {
        for cnum in 0..self.snd.channels.len() {
            let c = self.snd.channels[cnum];
            let Some(sfx) = c.sfx else { continue };
            if self.device_playing(c.handle) {
                let mut volume = self.snd.snd_sfx_volume;
                let mut sep = NORM_SEP;
                let s = S_SFX[sfx];
                if s.link != -1 {
                    volume += s.volume;
                    if volume < 1 {
                        self.stop_channel(cnum);
                        continue;
                    } else if volume > self.snd.snd_sfx_volume {
                        volume = self.snd.snd_sfx_volume;
                    }
                }
                let is_listener = matches!(c.origin, SoundOrigin::Mobj(id) if Some(id) == listener);
                if c.origin != SoundOrigin::None && !is_listener {
                    let Some(l) = listener else { continue };
                    let Some(pos) = self.origin_xy(c.origin) else { continue };
                    if !self.adjust_sound_params(l, pos, &mut volume, &mut sep) {
                        self.stop_channel(cnum);
                    } else {
                        let mut line = String::new();
                        let _ = writeln!(line, "S param {} {} {}", c.handle, volume.clamp(0, 127), sep.clamp(0, 254));
                        self.emit(&line);
                    }
                }
            } else {
                self.stop_channel(cnum);
            }
        }
    }
}
