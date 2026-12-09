//! Lifts and platforms: p_plats.c.

use crate::fixed::{Fixed, FRACUNIT};
use crate::floor::{CRUSHED, PASTDEST};
use crate::sounds;
use crate::spec::MAXPLATS;
use crate::world::*;

/// `plat_e`.
pub const UP: i32 = 0;
pub const DOWN: i32 = 1;
pub const WAITING: i32 = 2;
pub const IN_STASIS: i32 = 3;

/// `plattype_e`.
pub const PERPETUAL_RAISE: i32 = 0;
pub const DOWN_WAIT_UP_STAY: i32 = 1;
pub const RAISE_AND_CHANGE: i32 = 2;
pub const RAISE_TO_NEAREST_AND_CHANGE: i32 = 3;
pub const BLAZE_DWUS: i32 = 4;

pub const PLATWAIT: i32 = 3;
pub const PLATSPEED: Fixed = FRACUNIT;

impl World {
    fn plat(&self, id: usize) -> Plat {
        match self.thinkers[id].kind {
            ThinkerKind::Plat(p) => p,
            _ => panic!("thinker {id} is not a plat"),
        }
    }

    fn plat_mut(&mut self, id: usize) -> &mut Plat {
        match &mut self.thinkers[id].kind {
            ThinkerKind::Plat(p) => p,
            _ => panic!("thinker {id} is not a plat"),
        }
    }

    /// `T_PlatRaise`.
    pub fn t_plat_raise(&mut self, id: usize) {
        let mut p = self.plat(id);
        let org = SoundOrigin::Sector(p.sector);
        let mut removed = false;
        match p.status {
            UP => {
                let res = self.t_move_plane(p.sector, p.speed, p.high, p.crush, 0, 1);
                if (p.type_ == RAISE_AND_CHANGE || p.type_ == RAISE_TO_NEAREST_AND_CHANGE) && self.leveltime & 7 == 0 {
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                if res == CRUSHED && !p.crush {
                    p.count = p.wait;
                    p.status = DOWN;
                    self.start_sound(org, sounds::SFX_PSTART);
                } else if res == PASTDEST {
                    p.count = p.wait;
                    p.status = WAITING;
                    self.start_sound(org, sounds::SFX_PSTOP);
                    match p.type_ {
                        BLAZE_DWUS | DOWN_WAIT_UP_STAY | RAISE_AND_CHANGE | RAISE_TO_NEAREST_AND_CHANGE => {
                            *self.plat_mut(id) = p;
                            self.remove_active_plat(id);
                            removed = true;
                        }
                        _ => {}
                    }
                }
            }
            DOWN => {
                let res = self.t_move_plane(p.sector, p.speed, p.low, false, 0, -1);
                if res == PASTDEST {
                    p.count = p.wait;
                    p.status = WAITING;
                    self.start_sound(org, sounds::SFX_PSTOP);
                }
            }
            WAITING => {
                p.count = p.count.wrapping_sub(1);
                if p.count == 0 {
                    if self.level.sectors[p.sector].floorheight == p.low {
                        p.status = UP;
                    } else {
                        p.status = DOWN;
                    }
                    self.start_sound(org, sounds::SFX_PSTART);
                }
            }
            _ => {} // in_stasis
        }
        if !removed {
            *self.plat_mut(id) = p;
        }
    }

    /// `EV_DoPlat`: `line` is the activating line (its tag and front side
    /// are used).
    pub fn ev_do_plat(&mut self, line: usize, type_: i32, amount: i32) -> bool {
        let mut secnum = -1;
        let mut rtn = false;
        let tag = self.level.lines[line].tag;
        //	Activate all <type> plats that are in_stasis
        if type_ == PERPETUAL_RAISE {
            self.activate_in_stasis(i32::from(tag));
        }
        loop {
            secnum = self.find_sector_from_tag(tag, secnum);
            if secnum < 0 {
                break;
            }
            let sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            // Find lowest & highest floors around sector
            rtn = true;
            let mut p = Plat { thinking: true, type_, sector: sec, crush: false, tag: i32::from(tag), ..Plat::default() };
            let id = self.add_thinker(ThinkerKind::Plat(p));
            self.level.sectors[sec].specialdata = Some(id);
            let org = SoundOrigin::Sector(sec);
            let fh = self.level.sectors[sec].floorheight;
            match type_ {
                RAISE_TO_NEAREST_AND_CHANGE => {
                    p.speed = PLATSPEED / 2;
                    if let Some(s) = self.line_side(line, 0) {
                        let front = self.level.sides[s].sector;
                        self.level.sectors[sec].floorpic = self.level.sectors[front].floorpic;
                    }
                    p.high = self.find_next_highest_floor(sec, fh);
                    p.wait = 0;
                    p.status = UP;
                    // NO MORE DAMAGE, IF APPLICABLE
                    self.level.sectors[sec].special = 0;
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                RAISE_AND_CHANGE => {
                    p.speed = PLATSPEED / 2;
                    if let Some(s) = self.line_side(line, 0) {
                        let front = self.level.sides[s].sector;
                        self.level.sectors[sec].floorpic = self.level.sectors[front].floorpic;
                    }
                    p.high = fh.wrapping_add(amount.wrapping_mul(FRACUNIT));
                    p.wait = 0;
                    p.status = UP;
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                DOWN_WAIT_UP_STAY | BLAZE_DWUS => {
                    p.speed = if type_ == BLAZE_DWUS { PLATSPEED * 8 } else { PLATSPEED * 4 };
                    p.low = self.find_lowest_floor_surrounding(sec);
                    if p.low > fh {
                        p.low = fh;
                    }
                    p.high = fh;
                    p.wait = TICRATE * PLATWAIT;
                    p.status = DOWN;
                    self.start_sound(org, sounds::SFX_PSTART);
                }
                PERPETUAL_RAISE => {
                    p.speed = PLATSPEED;
                    p.low = self.find_lowest_floor_surrounding(sec);
                    if p.low > fh {
                        p.low = fh;
                    }
                    p.high = self.find_highest_floor_surrounding(sec);
                    if p.high < fh {
                        p.high = fh;
                    }
                    p.wait = TICRATE * PLATWAIT;
                    p.status = self.rnd.p_random() & 1;
                    self.start_sound(org, sounds::SFX_PSTART);
                }
                _ => {}
            }
            self.thinkers[id].kind = ThinkerKind::Plat(p);
            self.add_active_plat(id);
        }
        rtn
    }

    /// `P_ActivateInStasis`.
    pub fn activate_in_stasis(&mut self, tag: i32) {
        for i in 0..MAXPLATS {
            let Some(id) = self.sv.activeplats[i] else { continue };
            let p = self.plat_mut(id);
            if p.tag == tag && p.status == IN_STASIS {
                p.status = p.oldstatus;
                p.thinking = true;
            }
        }
    }

    /// `EV_StopPlat` for a line with tag `tag`.
    pub fn ev_stop_plat(&mut self, tag: i16) {
        for j in 0..MAXPLATS {
            let Some(id) = self.sv.activeplats[j] else { continue };
            let p = self.plat_mut(id);
            if p.status != IN_STASIS && p.tag == i32::from(tag) {
                p.oldstatus = p.status;
                p.status = IN_STASIS;
                p.thinking = false;
            }
        }
    }

    /// `P_AddActivePlat`.
    pub fn add_active_plat(&mut self, id: usize) {
        if let Some(slot) = self.sv.activeplats.iter_mut().find(|s| s.is_none()) {
            *slot = Some(id);
            return;
        }
        self.missing("P_AddActivePlat: no more plats!");
    }

    /// `P_RemoveActivePlat`.
    pub fn remove_active_plat(&mut self, id: usize) {
        for i in 0..MAXPLATS {
            if self.sv.activeplats[i] == Some(id) {
                let sec = self.plat(id).sector;
                self.level.sectors[sec].specialdata = None;
                self.remove_thinker(id);
                self.sv.activeplats[i] = None;
                return;
            }
        }
        self.missing("P_RemoveActivePlat: can't find plat!");
    }
}
