//! Moving ceilings and crushers: p_ceilng.c.

use crate::fixed::{Fixed, FRACUNIT};
use crate::floor::{CRUSHED, PASTDEST};
use crate::sounds;
use crate::spec::MAXCEILINGS;
use crate::world::*;

/// `ceiling_e`.
pub const LOWER_TO_FLOOR: i32 = 0;
pub const RAISE_TO_HIGHEST: i32 = 1;
pub const LOWER_AND_CRUSH: i32 = 2;
pub const CRUSH_AND_RAISE: i32 = 3;
pub const FAST_CRUSH_AND_RAISE: i32 = 4;
pub const SILENT_CRUSH_AND_RAISE: i32 = 5;

pub const CEILSPEED: Fixed = FRACUNIT;

impl World {
    fn ceiling(&self, id: usize) -> Ceiling {
        match self.thinkers[id].kind {
            ThinkerKind::Ceiling(c) => c,
            _ => panic!("thinker {id} is not a ceiling"),
        }
    }

    fn ceiling_mut(&mut self, id: usize) -> &mut Ceiling {
        match &mut self.thinkers[id].kind {
            ThinkerKind::Ceiling(c) => c,
            _ => panic!("thinker {id} is not a ceiling"),
        }
    }

    /// `T_MoveCeiling`.
    pub fn t_move_ceiling(&mut self, id: usize) {
        let mut c = self.ceiling(id);
        let org = SoundOrigin::Sector(c.sector);
        let mut removed = false;
        match c.direction {
            0 => {} // IN STASIS
            1 => {
                // UP
                let res = self.t_move_plane(c.sector, c.speed, c.topheight, false, 1, c.direction);
                if self.leveltime & 7 == 0 && c.type_ != SILENT_CRUSH_AND_RAISE {
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                if res == PASTDEST {
                    match c.type_ {
                        RAISE_TO_HIGHEST => {
                            self.remove_active_ceiling(id);
                            removed = true;
                        }
                        SILENT_CRUSH_AND_RAISE | FAST_CRUSH_AND_RAISE | CRUSH_AND_RAISE => {
                            if c.type_ == SILENT_CRUSH_AND_RAISE {
                                self.start_sound(org, sounds::SFX_PSTOP);
                            }
                            c.direction = -1;
                        }
                        _ => {}
                    }
                }
            }
            -1 => {
                // DOWN
                let res = self.t_move_plane(c.sector, c.speed, c.bottomheight, c.crush, 1, c.direction);
                if self.leveltime & 7 == 0 && c.type_ != SILENT_CRUSH_AND_RAISE {
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                if res == PASTDEST {
                    match c.type_ {
                        SILENT_CRUSH_AND_RAISE | CRUSH_AND_RAISE | FAST_CRUSH_AND_RAISE => {
                            if c.type_ == SILENT_CRUSH_AND_RAISE {
                                self.start_sound(org, sounds::SFX_PSTOP);
                            }
                            if c.type_ != FAST_CRUSH_AND_RAISE {
                                c.speed = CEILSPEED;
                            }
                            c.direction = 1;
                        }
                        LOWER_AND_CRUSH | LOWER_TO_FLOOR => {
                            self.remove_active_ceiling(id);
                            removed = true;
                        }
                        _ => {}
                    }
                } else if res == CRUSHED {
                    match c.type_ {
                        SILENT_CRUSH_AND_RAISE | CRUSH_AND_RAISE | LOWER_AND_CRUSH => {
                            c.speed = CEILSPEED / 8;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // A removed ceiling keeps the fields it had when removed (the
        // original frees it; nothing reads it again).
        if !removed {
            *self.ceiling_mut(id) = c;
        }
    }

    /// `EV_DoCeiling` for a line with tag `tag`.
    pub fn ev_do_ceiling(&mut self, tag: i16, type_: i32) -> bool {
        let mut secnum = -1;
        let mut rtn = false;
        //	Reactivate in-stasis ceilings...for certain types.
        if matches!(type_, FAST_CRUSH_AND_RAISE | SILENT_CRUSH_AND_RAISE | CRUSH_AND_RAISE) {
            self.activate_in_stasis_ceiling(tag);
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
            // new door thinker
            rtn = true;
            let mut c = Ceiling { thinking: true, sector: sec, crush: false, ..Ceiling::default() };
            let id = self.add_thinker(ThinkerKind::Ceiling(c));
            self.level.sectors[sec].specialdata = Some(id);
            let (fh, ch) = (self.level.sectors[sec].floorheight, self.level.sectors[sec].ceilingheight);
            match type_ {
                FAST_CRUSH_AND_RAISE => {
                    c.crush = true;
                    c.topheight = ch;
                    c.bottomheight = fh.wrapping_add(8 * FRACUNIT);
                    c.direction = -1;
                    c.speed = CEILSPEED * 2;
                }
                SILENT_CRUSH_AND_RAISE | CRUSH_AND_RAISE | LOWER_AND_CRUSH | LOWER_TO_FLOOR => {
                    if type_ == SILENT_CRUSH_AND_RAISE || type_ == CRUSH_AND_RAISE {
                        c.crush = true;
                        c.topheight = ch;
                    }
                    c.bottomheight = fh;
                    if type_ != LOWER_TO_FLOOR {
                        c.bottomheight = c.bottomheight.wrapping_add(8 * FRACUNIT);
                    }
                    c.direction = -1;
                    c.speed = CEILSPEED;
                }
                RAISE_TO_HIGHEST => {
                    c.topheight = self.find_highest_ceiling_surrounding(sec);
                    c.direction = 1;
                    c.speed = CEILSPEED;
                }
                _ => {}
            }
            c.tag = i32::from(self.level.sectors[sec].tag);
            c.type_ = type_;
            self.thinkers[id].kind = ThinkerKind::Ceiling(c);
            self.add_active_ceiling(id);
        }
        rtn
    }

    /// `P_AddActiveCeiling`.
    pub fn add_active_ceiling(&mut self, id: usize) {
        if let Some(slot) = self.sv.activeceilings.iter_mut().find(|s| s.is_none()) {
            *slot = Some(id);
        }
    }

    /// `P_RemoveActiveCeiling`.
    pub fn remove_active_ceiling(&mut self, id: usize) {
        for i in 0..MAXCEILINGS {
            if self.sv.activeceilings[i] == Some(id) {
                let sec = self.ceiling(id).sector;
                self.level.sectors[sec].specialdata = None;
                self.remove_thinker(id);
                self.sv.activeceilings[i] = None;
                break;
            }
        }
    }

    /// `P_ActivateInStasisCeiling` for a line with tag `tag`.
    pub fn activate_in_stasis_ceiling(&mut self, tag: i16) {
        for i in 0..MAXCEILINGS {
            let Some(id) = self.sv.activeceilings[i] else { continue };
            let c = self.ceiling_mut(id);
            if c.tag == i32::from(tag) && c.direction == 0 {
                c.direction = c.olddirection;
                c.thinking = true;
            }
        }
    }

    /// `EV_CeilingCrushStop` for a line with tag `tag`.
    pub fn ev_ceiling_crush_stop(&mut self, tag: i16) -> bool {
        let mut rtn = false;
        for i in 0..MAXCEILINGS {
            let Some(id) = self.sv.activeceilings[i] else { continue };
            let c = self.ceiling_mut(id);
            if c.tag == i32::from(tag) && c.direction != 0 {
                c.olddirection = c.direction;
                c.thinking = false;
                c.direction = 0; // in-stasis
                rtn = true;
            }
        }
        rtn
    }
}
