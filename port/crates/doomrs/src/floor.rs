//! Moving floors and stairs: p_floor.c.

use crate::fixed::{Fixed, FRACUNIT};
use crate::level::ML_TWOSIDED;
use crate::sounds;
use crate::world::*;

/// `result_e`.
pub const OK: i32 = 0;
pub const CRUSHED: i32 = 1;
pub const PASTDEST: i32 = 2;

/// `floor_e`.
pub const LOWER_FLOOR: i32 = 0;
pub const LOWER_FLOOR_TO_LOWEST: i32 = 1;
pub const TURBO_LOWER: i32 = 2;
pub const RAISE_FLOOR: i32 = 3;
pub const RAISE_FLOOR_TO_NEAREST: i32 = 4;
pub const RAISE_TO_TEXTURE: i32 = 5;
pub const LOWER_AND_CHANGE: i32 = 6;
pub const RAISE_FLOOR24: i32 = 7;
pub const RAISE_FLOOR24_AND_CHANGE: i32 = 8;
pub const RAISE_FLOOR_CRUSH: i32 = 9;
pub const RAISE_FLOOR_TURBO: i32 = 10;
pub const DONUT_RAISE: i32 = 11;
pub const RAISE_FLOOR512: i32 = 12;

/// `stair_e`.
pub const BUILD8: i32 = 0;
pub const TURBO16: i32 = 1;

pub const FLOORSPEED: Fixed = FRACUNIT;

impl World {
    /// `T_MovePlane`: moves a sector's floor (`floor_or_ceiling` 0) or
    /// ceiling (1). Returns `OK`, `CRUSHED` or `PASTDEST`.
    pub fn t_move_plane(
        &mut self,
        sector: usize,
        speed: Fixed,
        dest: Fixed,
        crush: bool,
        floor_or_ceiling: i32,
        direction: i32,
    ) -> i32 {
        match (floor_or_ceiling, direction) {
            (0, -1) => {
                // FLOOR DOWN
                let fh = self.level.sectors[sector].floorheight;
                if fh.wrapping_sub(speed) < dest {
                    let lastpos = fh;
                    self.level.sectors[sector].floorheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].floorheight = lastpos;
                        self.change_sector(sector, crush);
                        //return crushed;
                    }
                    return PASTDEST;
                } else {
                    let lastpos = fh;
                    self.level.sectors[sector].floorheight = fh.wrapping_sub(speed);
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].floorheight = lastpos;
                        self.change_sector(sector, crush);
                        return CRUSHED;
                    }
                }
            }
            (0, 1) => {
                // FLOOR UP
                let fh = self.level.sectors[sector].floorheight;
                if fh.wrapping_add(speed) > dest {
                    let lastpos = fh;
                    self.level.sectors[sector].floorheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].floorheight = lastpos;
                        self.change_sector(sector, crush);
                        //return crushed;
                    }
                    return PASTDEST;
                } else {
                    // COULD GET CRUSHED
                    let lastpos = fh;
                    self.level.sectors[sector].floorheight = fh.wrapping_add(speed);
                    if self.change_sector(sector, crush) {
                        if crush {
                            return CRUSHED;
                        }
                        self.level.sectors[sector].floorheight = lastpos;
                        self.change_sector(sector, crush);
                        return CRUSHED;
                    }
                }
            }
            (1, -1) => {
                // CEILING DOWN
                let ch = self.level.sectors[sector].ceilingheight;
                if ch.wrapping_sub(speed) < dest {
                    let lastpos = ch;
                    self.level.sectors[sector].ceilingheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].ceilingheight = lastpos;
                        self.change_sector(sector, crush);
                        //return crushed;
                    }
                    return PASTDEST;
                } else {
                    // COULD GET CRUSHED
                    let lastpos = ch;
                    self.level.sectors[sector].ceilingheight = ch.wrapping_sub(speed);
                    if self.change_sector(sector, crush) {
                        if crush {
                            return CRUSHED;
                        }
                        self.level.sectors[sector].ceilingheight = lastpos;
                        self.change_sector(sector, crush);
                        return CRUSHED;
                    }
                }
            }
            (1, 1) => {
                // CEILING UP
                let ch = self.level.sectors[sector].ceilingheight;
                if ch.wrapping_add(speed) > dest {
                    let lastpos = ch;
                    self.level.sectors[sector].ceilingheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].ceilingheight = lastpos;
                        self.change_sector(sector, crush);
                        //return crushed;
                    }
                    return PASTDEST;
                } else {
                    self.level.sectors[sector].ceilingheight = ch.wrapping_add(speed);
                    self.change_sector(sector, crush);
                }
            }
            _ => {}
        }
        OK
    }

    /// `T_MoveFloor`.
    pub fn t_move_floor(&mut self, id: usize) {
        let ThinkerKind::Floor(f) = self.thinkers[id].kind else { return };
        let res = self.t_move_plane(f.sector, f.speed, f.floordestheight, f.crush, 0, f.direction);
        let org = SoundOrigin::Sector(f.sector);
        if self.leveltime & 7 == 0 {
            self.start_sound(org, sounds::SFX_STNMOV);
        }
        if res == PASTDEST {
            let s = &mut self.level.sectors[f.sector];
            s.specialdata = None;
            if (f.direction == 1 && f.type_ == DONUT_RAISE) || (f.direction == -1 && f.type_ == LOWER_AND_CHANGE) {
                s.special = f.newspecial as i16;
                s.floorpic = f.texture;
            }
            self.remove_thinker(id);
            self.start_sound(org, sounds::SFX_PSTOP);
        }
    }

    /// `EV_DoFloor` for a line with tag `tag` (`line` is the activating
    /// line, needed by `raiseFloor24AndChange`).
    pub fn ev_do_floor(&mut self, line: Option<usize>, tag: i16, floortype: i32) -> bool {
        let mut secnum = -1;
        let mut rtn = false;
        loop {
            secnum = self.find_sector_from_tag(tag, secnum);
            if secnum < 0 {
                break;
            }
            let mut sec = secnum as usize;
            // ALREADY MOVING?  IF SO, KEEP GOING...
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            // new floor thinker
            rtn = true;
            let mut f = FloorMove { type_: floortype, crush: false, ..FloorMove::default() };
            let id = self.add_thinker(ThinkerKind::Floor(f));
            self.level.sectors[sec].specialdata = Some(id);
            let fh = self.level.sectors[sec].floorheight;
            match floortype {
                LOWER_FLOOR => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_highest_floor_surrounding(sec);
                }
                LOWER_FLOOR_TO_LOWEST => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_lowest_floor_surrounding(sec);
                }
                TURBO_LOWER => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED * 4;
                    f.floordestheight = self.find_highest_floor_surrounding(sec);
                    if f.floordestheight != fh {
                        f.floordestheight = f.floordestheight.wrapping_add(8 * FRACUNIT);
                    }
                }
                RAISE_FLOOR_CRUSH | RAISE_FLOOR => {
                    if floortype == RAISE_FLOOR_CRUSH {
                        f.crush = true;
                    }
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_lowest_ceiling_surrounding(sec);
                    let ch = self.level.sectors[sec].ceilingheight;
                    if f.floordestheight > ch {
                        f.floordestheight = ch;
                    }
                    if floortype == RAISE_FLOOR_CRUSH {
                        f.floordestheight = f.floordestheight.wrapping_sub(8 * FRACUNIT);
                    }
                }
                RAISE_FLOOR_TURBO => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED * 4;
                    f.floordestheight = self.find_next_highest_floor(sec, fh);
                }
                RAISE_FLOOR_TO_NEAREST => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_next_highest_floor(sec, fh);
                }
                RAISE_FLOOR24 => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = fh.wrapping_add(24 * FRACUNIT);
                }
                RAISE_FLOOR512 => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = fh.wrapping_add(512 * FRACUNIT);
                }
                RAISE_FLOOR24_AND_CHANGE => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = fh.wrapping_add(24 * FRACUNIT);
                    match line.and_then(|l| self.level.lines[l].frontsector) {
                        Some(front) => {
                            let (pic, special) =
                                (self.level.sectors[front].floorpic, self.level.sectors[front].special);
                            self.level.sectors[sec].floorpic = pic;
                            self.level.sectors[sec].special = special;
                        }
                        None => self.missing("EV_DoFloor: raiseFloor24AndChange without a front sector"),
                    }
                }
                RAISE_TO_TEXTURE => {
                    let mut minsize = i32::MAX;
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    for i in 0..self.level.sectors[sec].lines.len() {
                        if self.two_sided(sec, i) {
                            for side in 0..2 {
                                let Some(s) = self.get_side(sec, i, side) else { continue };
                                let bt = self.level.sides[s].bottomtexture;
                                if bt >= 0 {
                                    let h = self.textureheight.get(bt as usize).copied().unwrap_or(0);
                                    if h < minsize {
                                        minsize = h;
                                    }
                                }
                            }
                        }
                    }
                    f.floordestheight = fh.wrapping_add(minsize);
                }
                LOWER_AND_CHANGE => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_lowest_floor_surrounding(sec);
                    f.texture = self.level.sectors[sec].floorpic;
                    let sn = secnum as usize;
                    // The loop bound reads `sec`, which the body changes.
                    let mut i = 0;
                    while i < self.level.sectors[sec].lines.len() {
                        let cur = i;
                        i += 1;
                        let i = cur;
                        if i >= self.level.sectors[sn].lines.len() {
                            self.missing("EV_DoFloor: lowerAndChange reads past a sector's lines");
                            break;
                        }
                        if self.two_sided(sn, i) {
                            let Some(s0) = self.get_side(sn, i, 0) else { continue };
                            let other = if self.level.sides[s0].sector == sn {
                                self.get_sector(sn, i, 1)
                            } else {
                                self.get_sector(sn, i, 0)
                            };
                            let Some(o) = other else { continue };
                            sec = o;
                            if self.level.sectors[sec].floorheight == f.floordestheight {
                                f.texture = self.level.sectors[sec].floorpic;
                                f.newspecial = i32::from(self.level.sectors[sec].special);
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
            self.thinkers[id].kind = ThinkerKind::Floor(f);
        }
        rtn
    }

    /// `EV_BuildStairs` for a line with tag `tag`.
    pub fn ev_build_stairs(&mut self, tag: i16, type_: i32) -> bool {
        let mut secnum = -1;
        let mut rtn = false;
        let mut stairsize: Fixed = 0;
        let mut speed: Fixed = 0;
        loop {
            secnum = self.find_sector_from_tag(tag, secnum);
            if secnum < 0 {
                break;
            }
            let mut sec = secnum as usize;
            // ALREADY MOVING?  IF SO, KEEP GOING...
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            // new floor thinker
            rtn = true;
            match type_ {
                BUILD8 => {
                    speed = FLOORSPEED / 4;
                    stairsize = 8 * FRACUNIT;
                }
                TURBO16 => {
                    speed = FLOORSPEED * 4;
                    stairsize = 16 * FRACUNIT;
                }
                _ => {}
            }
            let mut height = self.level.sectors[sec].floorheight.wrapping_add(stairsize);
            let id = self.add_thinker(ThinkerKind::Floor(FloorMove {
                direction: 1,
                sector: sec,
                speed,
                floordestheight: height,
                ..FloorMove::default()
            }));
            self.level.sectors[sec].specialdata = Some(id);
            let texture = self.level.sectors[sec].floorpic;
            // Find next sector to raise
            // 1.	Find 2-sided line with same sector side[0]
            // 2.	Other side is the next sector to raise
            loop {
                let mut ok = false;
                for i in 0..self.level.sectors[sec].lines.len() {
                    let l = self.level.sectors[sec].lines[i];
                    if self.level.lines[l].flags & ML_TWOSIDED == 0 {
                        continue;
                    }
                    let newsecnum = self.level.lines[l].frontsector.map_or(-1, |s| s as i32);
                    if secnum != newsecnum {
                        continue;
                    }
                    let Some(tsec) = self.level.lines[l].backsector else {
                        self.missing("EV_BuildStairs: two-sided line without a back sector");
                        return rtn;
                    };
                    if self.level.sectors[tsec].floorpic != texture {
                        continue;
                    }
                    height = height.wrapping_add(stairsize);
                    if self.level.sectors[tsec].specialdata.is_some() {
                        continue;
                    }
                    sec = tsec;
                    secnum = tsec as i32;
                    let id = self.add_thinker(ThinkerKind::Floor(FloorMove {
                        direction: 1,
                        sector: sec,
                        speed,
                        floordestheight: height,
                        ..FloorMove::default()
                    }));
                    self.level.sectors[sec].specialdata = Some(id);
                    ok = true;
                    break;
                }
                if !ok {
                    break;
                }
            }
        }
        rtn
    }
}
