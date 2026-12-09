//! The sound effects system: s_sound.c, i_sound.c's volume checks, and the
//! harness's logging sound device (ref/harness/dg_harness.c).
//!
//! The device writes `S start|param|stop` lines to `SoundSystem::out` in
//! the order the original's device calls happen; a started sound "plays"
//! until the virtual clock reaches its end (`start + samples*1000/rate`).

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::sounds::{NUMSFX, S_SFX};
use crate::tables::{finesine, ANGLETOFINESHIFT};
use crate::world::*;

const S_CLIPPING_DIST: Fixed = 1200 * FRACUNIT;
const S_CLOSE_DIST: Fixed = 200 * FRACUNIT;
const S_ATTENUATOR: Fixed = (S_CLIPPING_DIST - S_CLOSE_DIST) >> FRACBITS;
const S_STEREO_SWING: Fixed = 96 * FRACUNIT;
const NORM_SEP: i32 = 128;
/// The harness device's channel table size (`NCH`).
const NCH: usize = 16;

/// `channel_t`.
#[derive(Clone, Copy, Debug)]
pub struct Channel {
    /// `sfxinfo` (index into `S_SFX`), `None` when the channel is free.
    pub sfx: Option<usize>,
    pub origin: SoundOrigin,
    pub handle: i32,
}

impl Default for Channel {
    fn default() -> Self {
        Channel { sfx: None, origin: SoundOrigin::None, handle: 0 }
    }
}

/// Channels, the virtual clock and the device log.
#[derive(Clone, Debug)]
pub struct SoundSystem {
    /// `snd_channels` channels.
    pub channels: Vec<Channel>,
    /// `snd_SfxVolume`.
    pub sfx_volume: i32,
    /// The virtual clock in ms (`vclock` of the harness).
    pub vclock: u32,
    /// The device's `chan_end`.
    chan_end: [u32; NCH],
    /// How long each sfx plays, from its `DS` lump (ms).
    pub sfx_len_ms: Vec<u32>,
    /// Lines the device and the music device wrote, in order.
    pub out: Vec<String>,
}

impl Default for SoundSystem {
    fn default() -> Self {
        SoundSystem {
            channels: vec![Channel::default(); 8],
            sfx_volume: 8 * 8,
            vclock: 1000,
            chan_end: [0; NCH],
            sfx_len_ms: vec![0; NUMSFX],
            out: Vec::new(),
        }
    }
}

impl SoundSystem {
    /// The play length of every sfx: its `DS<name>` lump's sample count
    /// and rate (a missing or short lump plays 0 ms).
    pub fn init_lengths(&mut self, wad: &mut crate::wad::Wad) {
        for (i, s) in S_SFX.iter().enumerate() {
            let name = format!("ds{}", s.name);
            let lump = wad.check_num_for_name(name.as_bytes());
            let mut len = 0u32;
            if lump >= 0 && wad.lump_length(lump as u32).unwrap_or(0) >= 8 {
                if let Ok(d) = wad.cache_lump_num(lump) {
                    let rate = u32::from(d[2]) | (u32::from(d[3]) << 8);
                    let samples = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
                    if rate != 0 {
                        len = ((u64::from(samples) * 1000) / u64::from(rate)) as u32;
                    }
                }
            }
            self.sfx_len_ms[i] = len;
        }
    }

    /// `snd_start` of the harness device.
    fn dev_start(&mut self, sfx: usize, ch: i32, vol: i32, sep: i32) -> i32 {
        self.out.push(format!("S start {} {} {} {}", S_SFX[sfx].name, ch, vol, sep));
        if (0..NCH as i32).contains(&ch) {
            self.chan_end[ch as usize] = self.vclock.wrapping_add(self.sfx_len_ms[sfx]);
        }
        ch
    }

    fn dev_params(&mut self, ch: i32, vol: i32, sep: i32) {
        self.out.push(format!("S param {ch} {vol} {sep}"));
    }

    fn dev_stop(&mut self, ch: i32) {
        self.out.push(format!("S stop {ch}"));
        if (0..NCH as i32).contains(&ch) {
            self.chan_end[ch as usize] = 0;
        }
    }

    fn dev_playing(&self, ch: i32) -> bool {
        (0..NCH as i32).contains(&ch) && self.vclock < self.chan_end[ch as usize]
    }

    /// `S_StopChannel`.
    pub fn stop_channel(&mut self, cnum: usize) {
        if self.channels[cnum].sfx.is_some() {
            // stop the sound playing
            let h = self.channels[cnum].handle;
            if self.dev_playing(h) {
                self.dev_stop(h);
            }
            self.channels[cnum].sfx = None;
        }
    }

    /// The music device's `M ...` line.
    pub fn music_line(&mut self, line: String) {
        self.out.push(line);
    }
}

/// `CheckVolumeSeparation` of i_sound.c.
fn check_volume_separation(vol: &mut i32, sep: &mut i32) {
    *sep = (*sep).clamp(0, 254);
    *vol = (*vol).clamp(0, 127);
}

impl World {
    /// The x, y of a sound origin.
    fn origin_xy(&self, o: SoundOrigin) -> (Fixed, Fixed) {
        match o {
            SoundOrigin::None => (0, 0),
            SoundOrigin::Mobj(id) => {
                let m = self.mo(id);
                (m.x, m.y)
            }
            SoundOrigin::Sector(s) => self.level.sectors[s].soundorg,
            // P_UpdateSpecials passes &buttonlist[b].soundorg, the address
            // of the pointer field, as the origin. Read as a mobj (64-bit
            // layout), x is the next button's btimer and y its padding.
            SoundOrigin::Button(b) => match self.buttonlist.get(b + 1) {
                Some(next) => (next.btimer, 0),
                None => (0, 0),
            },
        }
    }

    fn listener(&self) -> SoundOrigin {
        match self.players[self.consoleplayer].mo {
            Some(m) => SoundOrigin::Mobj(m),
            None => SoundOrigin::None,
        }
    }

    /// `S_AdjustSoundParams`: `None` when not audible.
    fn adjust_sound_params(&self, listener: usize, source: SoundOrigin, vol: &mut i32, sep: &mut i32) -> bool {
        let l = self.mo(listener);
        let (sx, sy) = self.origin_xy(source);
        let snd_vol = self.snd.sfx_volume;
        // calculate the distance to sound origin and clip it if necessary
        let adx = l.x.wrapping_sub(sx).wrapping_abs();
        let ady = l.y.wrapping_sub(sy).wrapping_abs();
        // From _GG1_ p.428. Appox. eucledian distance fast.
        let mut approx_dist = adx.wrapping_add(ady).wrapping_sub(adx.min(ady) >> 1);
        if self.gamemap != 8 && approx_dist > S_CLIPPING_DIST {
            return false;
        }
        // angle of source to listener
        let mut angle = point_to_angle2(l.x, l.y, sx, sy);
        if angle > l.angle {
            angle = angle.wrapping_sub(l.angle);
        } else {
            angle = angle.wrapping_add(0xffff_ffffu32.wrapping_sub(l.angle));
        }
        let angle = (angle >> ANGLETOFINESHIFT) as usize;
        // stereo separation
        *sep = 128 - (fixed_mul(S_STEREO_SWING, finesine(angle)) >> FRACBITS);
        // volume calculation
        if approx_dist < S_CLOSE_DIST {
            *vol = snd_vol;
        } else if self.gamemap == 8 {
            if approx_dist > S_CLIPPING_DIST {
                approx_dist = S_CLIPPING_DIST;
            }
            *vol = 15 + ((snd_vol - 15).wrapping_mul((S_CLIPPING_DIST - approx_dist) >> FRACBITS)) / S_ATTENUATOR;
        } else {
            // distance effect
            *vol = snd_vol.wrapping_mul((S_CLIPPING_DIST - approx_dist) >> FRACBITS) / S_ATTENUATOR;
        }
        *vol > 0
    }

    /// `S_StartSound`.
    pub fn start_sound(&mut self, origin: SoundOrigin, sfx_id: i32) {
        let mut volume = self.snd.sfx_volume;
        let mut sep;
        // check for bogus sound #
        if sfx_id < 1 || sfx_id > NUMSFX as i32 {
            self.missing(&format!("Bad sfx #: {sfx_id}"));
            return;
        }
        let sfx = sfx_id as usize;
        let info = &S_SFX[sfx];
        // Initialize sound parameters
        if info.link >= 0 {
            volume += info.volume;
            if volume < 1 {
                return;
            }
            if volume > self.snd.sfx_volume {
                volume = self.snd.sfx_volume;
            }
        }
        // Check to see if it is audible, and if not, modify the params
        let listener = self.players[self.consoleplayer].mo;
        if origin != SoundOrigin::None && Some(origin) != listener.map(SoundOrigin::Mobj) {
            let l = listener.expect("console player has a mobj");
            sep = 0;
            let rc = self.adjust_sound_params(l, origin, &mut volume, &mut sep);
            let (ox, oy) = self.origin_xy(origin);
            let lm = self.mo(l);
            if ox == lm.x && oy == lm.y {
                sep = NORM_SEP;
            }
            if !rc {
                return;
            }
        } else {
            sep = NORM_SEP;
        }
        // kill old sound
        self.stop_sound(origin);
        // try to find a channel
        let Some(cnum) = self.get_channel(origin, sfx) else { return };
        check_volume_separation(&mut volume, &mut sep);
        let h = self.snd.dev_start(sfx, cnum as i32, volume, sep);
        self.snd.channels[cnum].handle = h;
    }

    /// `S_StopSound`.
    pub fn stop_sound(&mut self, origin: SoundOrigin) {
        for cnum in 0..self.snd.channels.len() {
            let c = self.snd.channels[cnum];
            if c.sfx.is_some() && c.origin == origin {
                self.snd.stop_channel(cnum);
                break;
            }
        }
    }

    /// `S_GetChannel`: `None` if no channel is available.
    fn get_channel(&mut self, origin: SoundOrigin, sfx: usize) -> Option<usize> {
        let n = self.snd.channels.len();
        // Find an open channel
        let mut cnum = 0;
        while cnum < n {
            let c = self.snd.channels[cnum];
            if c.sfx.is_none() {
                break;
            } else if origin != SoundOrigin::None && c.origin == origin {
                self.snd.stop_channel(cnum);
                break;
            }
            cnum += 1;
        }
        // None available
        if cnum == n {
            // Look for lower priority
            cnum = 0;
            while cnum < n {
                let csfx = self.snd.channels[cnum].sfx.expect("all channels are busy");
                if S_SFX[csfx].priority >= S_SFX[sfx].priority {
                    break;
                }
                cnum += 1;
            }
            if cnum == n {
                // FUCK!  No lower priority.  Sorry, Charlie.
                return None;
            }
            // Otherwise, kick out lower priority.
            self.snd.stop_channel(cnum);
        }
        let c = &mut self.snd.channels[cnum];
        // channel is decided to be cnum.
        c.sfx = Some(sfx);
        c.origin = origin;
        Some(cnum)
    }

    /// `S_Start`'s first half: kill all playing sounds at start of level.
    pub fn stop_all_channels(&mut self) {
        for cnum in 0..self.snd.channels.len() {
            if self.snd.channels[cnum].sfx.is_some() {
                self.snd.stop_channel(cnum);
            }
        }
    }

    /// `S_UpdateSounds(players[consoleplayer].mo)`.
    pub fn update_sounds(&mut self) {
        let listener = self.listener();
        for cnum in 0..self.snd.channels.len() {
            let c = self.snd.channels[cnum];
            let Some(sfx) = c.sfx else { continue };
            if self.snd.dev_playing(c.handle) {
                // initialize parameters
                let mut volume = self.snd.sfx_volume;
                let mut sep = NORM_SEP;
                let info = &S_SFX[sfx];
                if info.link >= 0 {
                    volume += info.volume;
                    if volume < 1 {
                        self.snd.stop_channel(cnum);
                        continue;
                    } else if volume > self.snd.sfx_volume {
                        volume = self.snd.sfx_volume;
                    }
                }
                // check non-local sounds for distance clipping
                //  or modify their params
                if c.origin != SoundOrigin::None && listener != c.origin {
                    let SoundOrigin::Mobj(l) = listener else {
                        self.missing("S_UpdateSounds without a listener");
                        return;
                    };
                    let audible = self.adjust_sound_params(l, c.origin, &mut volume, &mut sep);
                    if !audible {
                        self.snd.stop_channel(cnum);
                    } else {
                        check_volume_separation(&mut volume, &mut sep);
                        self.snd.dev_params(c.handle, volume, sep);
                    }
                }
            } else {
                // if channel is allocated but sound has stopped, free it
                self.snd.stop_channel(cnum);
            }
        }
    }
}
