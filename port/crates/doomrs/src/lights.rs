//! Light thinkers: p_lights.c.

use crate::world::*;

impl World {
    /// `P_SpawnFireFlicker`.
    pub(crate) fn spawn_fire_flicker(&mut self, sec: usize) {
        // Note that we are resetting sector attributes.
        // Nothing special about it during gameplay.
        self.level.sectors[sec].special = 0;
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let minlight = self.find_min_surrounding_light(sec, maxlight) + 16;
        self.add_thinker(ThinkerKind::FireFlicker(FireFlicker { sector: sec, count: 4, maxlight, minlight }));
    }

    /// `T_FireFlicker`.
    pub(crate) fn t_fire_flicker(&mut self, id: usize) {
        let ThinkerKind::FireFlicker(mut f) = self.thinkers[id].kind else { return };
        f.count -= 1;
        if f.count == 0 {
            let amount = (self.rnd.p_random() & 3) * 16;
            let s = &mut self.level.sectors[f.sector];
            if i32::from(s.lightlevel) - amount < f.minlight {
                s.lightlevel = f.minlight as i16;
            } else {
                s.lightlevel = (f.maxlight - amount) as i16;
            }
            f.count = 4;
        }
        self.thinkers[id].kind = ThinkerKind::FireFlicker(f);
    }

    /// `P_SpawnLightFlash`.
    pub(crate) fn spawn_light_flash(&mut self, sec: usize) {
        // nothing special about it during gameplay
        self.level.sectors[sec].special = 0;
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let minlight = self.find_min_surrounding_light(sec, maxlight);
        let id = self.add_thinker(ThinkerKind::LightFlash(LightFlash {
            sector: sec,
            count: 0,
            maxlight,
            minlight,
            maxtime: 64,
            mintime: 7,
        }));
        let count = (self.rnd.p_random() & 64) + 1;
        if let ThinkerKind::LightFlash(f) = &mut self.thinkers[id].kind {
            f.count = count;
        }
    }

    /// `T_LightFlash`.
    pub(crate) fn t_light_flash(&mut self, id: usize) {
        let ThinkerKind::LightFlash(mut f) = self.thinkers[id].kind else { return };
        f.count -= 1;
        if f.count == 0 {
            if i32::from(self.level.sectors[f.sector].lightlevel) == f.maxlight {
                self.level.sectors[f.sector].lightlevel = f.minlight as i16;
                f.count = (self.rnd.p_random() & f.mintime) + 1;
            } else {
                self.level.sectors[f.sector].lightlevel = f.maxlight as i16;
                f.count = (self.rnd.p_random() & f.maxtime) + 1;
            }
        }
        self.thinkers[id].kind = ThinkerKind::LightFlash(f);
    }

    /// `P_SpawnStrobeFlash`.
    pub(crate) fn spawn_strobe_flash(&mut self, sec: usize, fast_or_slow: i32, in_sync: bool) {
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let mut minlight = self.find_min_surrounding_light(sec, maxlight);
        if minlight == maxlight {
            minlight = 0;
        }
        // nothing special about it during gameplay
        self.level.sectors[sec].special = 0;
        let id = self.add_thinker(ThinkerKind::Strobe(Strobe {
            sector: sec,
            count: 0,
            minlight,
            maxlight,
            darktime: fast_or_slow,
            brighttime: STROBEBRIGHT,
        }));
        let count = if !in_sync { (self.rnd.p_random() & 7) + 1 } else { 1 };
        if let ThinkerKind::Strobe(f) = &mut self.thinkers[id].kind {
            f.count = count;
        }
    }

    /// `T_StrobeFlash`.
    pub(crate) fn t_strobe_flash(&mut self, id: usize) {
        let ThinkerKind::Strobe(mut f) = self.thinkers[id].kind else { return };
        f.count -= 1;
        if f.count == 0 {
            let s = &mut self.level.sectors[f.sector];
            if i32::from(s.lightlevel) == f.minlight {
                s.lightlevel = f.maxlight as i16;
                f.count = f.brighttime;
            } else {
                s.lightlevel = f.minlight as i16;
                f.count = f.darktime;
            }
        }
        self.thinkers[id].kind = ThinkerKind::Strobe(f);
    }

    /// `P_SpawnGlowingLight`.
    pub(crate) fn spawn_glowing_light(&mut self, sec: usize) {
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let minlight = self.find_min_surrounding_light(sec, maxlight);
        self.add_thinker(ThinkerKind::Glow(Glow { sector: sec, minlight, maxlight, direction: -1 }));
        self.level.sectors[sec].special = 0;
    }

    /// `T_Glow`.
    pub(crate) fn t_glow(&mut self, id: usize) {
        let ThinkerKind::Glow(mut g) = self.thinkers[id].kind else { return };
        let s = &mut self.level.sectors[g.sector];
        match g.direction {
            -1 => {
                // DOWN
                s.lightlevel = s.lightlevel.wrapping_sub(GLOWSPEED);
                if i32::from(s.lightlevel) <= g.minlight {
                    s.lightlevel = s.lightlevel.wrapping_add(GLOWSPEED);
                    g.direction = 1;
                }
            }
            1 => {
                // UP
                s.lightlevel = s.lightlevel.wrapping_add(GLOWSPEED);
                if i32::from(s.lightlevel) >= g.maxlight {
                    s.lightlevel = s.lightlevel.wrapping_sub(GLOWSPEED);
                    g.direction = -1;
                }
            }
            _ => {}
        }
        self.thinkers[id].kind = ThinkerKind::Glow(g);
    }

    /// `EV_StartLightStrobing` for a line with tag `tag`.
    pub fn ev_start_light_strobing(&mut self, tag: i16) {
        let mut secnum = -1;
        loop {
            secnum = self.find_sector_from_tag(tag, secnum);
            if secnum < 0 {
                break;
            }
            let sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            self.spawn_strobe_flash(sec, SLOWDARK, false);
        }
    }

    /// `EV_TurnTagLightsOff` for a line with tag `tag`.
    pub fn ev_turn_tag_lights_off(&mut self, tag: i16) {
        for j in 0..self.level.sectors.len() {
            if self.level.sectors[j].tag == tag {
                let mut min = i32::from(self.level.sectors[j].lightlevel);
                for &l in &self.level.sectors[j].lines {
                    let Some(tsec) = self.level.next_sector(l, j) else { continue };
                    let ll = i32::from(self.level.sectors[tsec].lightlevel);
                    if ll < min {
                        min = ll;
                    }
                }
                self.level.sectors[j].lightlevel = min as i16;
            }
        }
    }

    /// `EV_LightTurnOn` for a line with tag `tag`. `bright` 0 means the
    /// brightest neighbour (and, as in the original, the value found then
    /// carries over to the next tagged sectors).
    pub fn ev_light_turn_on(&mut self, tag: i16, mut bright: i32) {
        for i in 0..self.level.sectors.len() {
            if self.level.sectors[i].tag == tag {
                // bright = 0 means to search
                // for highest light level
                // surrounding sector
                if bright == 0 {
                    for &l in &self.level.sectors[i].lines {
                        let Some(temp) = self.level.next_sector(l, i) else { continue };
                        let ll = i32::from(self.level.sectors[temp].lightlevel);
                        if ll > bright {
                            bright = ll;
                        }
                    }
                }
                self.level.sectors[i].lightlevel = bright as i16;
            }
        }
    }
}
