//! Sector and line specials: p_spec.c (line triggers, sector searches,
//! donuts), p_doors.c, p_floor.c (plane movement, floors, stairs),
//! p_ceilng.c, p_plats.c, p_switch.c, p_telept.c and the triggered light
//! changes of p_lights.c.

use crate::fixed::{Fixed, FRACUNIT};
use crate::info;
use crate::level::ML_TWOSIDED;
use crate::sounds;
use crate::tables::ANGLETOFINESHIFT;
use crate::tables::{finecosine, finesine};
use crate::world::{Door, SoundOrigin, ThinkerKind, World, TICRATE};

pub const ML_SECRET: i16 = 32;

// vldoor_e
pub const VLD_NORMAL: i32 = 0;
pub const VLD_CLOSE30THENOPEN: i32 = 1;
pub const VLD_CLOSE: i32 = 2;
pub const VLD_OPEN: i32 = 3;
pub const VLD_RAISEIN5MINS: i32 = 4;
pub const VLD_BLAZERAISE: i32 = 5;
pub const VLD_BLAZEOPEN: i32 = 6;
pub const VLD_BLAZECLOSE: i32 = 7;
pub const VDOORSPEED: Fixed = FRACUNIT * 2;
pub const VDOORWAIT: i32 = 150;

// ceiling_e
pub const LOWERTOFLOOR: i32 = 0;
pub const RAISETOHIGHEST: i32 = 1;
pub const LOWERANDCRUSH: i32 = 2;
pub const CRUSHANDRAISE: i32 = 3;
pub const FASTCRUSHANDRAISE: i32 = 4;
pub const SILENTCRUSHANDRAISE: i32 = 5;
pub const CEILSPEED: Fixed = FRACUNIT;
pub const MAXCEILINGS: usize = 30;

// floor_e
pub const LOWERFLOOR: i32 = 0;
pub const LOWERFLOORTOLOWEST: i32 = 1;
pub const TURBOLOWER: i32 = 2;
pub const RAISEFLOOR: i32 = 3;
pub const RAISEFLOORTONEAREST: i32 = 4;
pub const RAISETOTEXTURE: i32 = 5;
pub const LOWERANDCHANGE: i32 = 6;
pub const RAISEFLOOR24: i32 = 7;
pub const RAISEFLOOR24ANDCHANGE: i32 = 8;
pub const RAISEFLOORCRUSH: i32 = 9;
pub const RAISEFLOORTURBO: i32 = 10;
pub const DONUTRAISE: i32 = 11;
pub const RAISEFLOOR512: i32 = 12;
pub const FLOORSPEED: Fixed = FRACUNIT;

// stair_e
pub const BUILD8: i32 = 0;
pub const TURBO16: i32 = 1;

// plat_e / plattype_e
pub const PLAT_UP: i32 = 0;
pub const PLAT_DOWN: i32 = 1;
pub const PLAT_WAITING: i32 = 2;
pub const PLAT_IN_STASIS: i32 = 3;
pub const PERPETUALRAISE: i32 = 0;
pub const DOWNWAITUPSTAY: i32 = 1;
pub const RAISEANDCHANGE: i32 = 2;
pub const RAISETONEARESTANDCHANGE: i32 = 3;
pub const BLAZEDWUS: i32 = 4;
pub const PLATWAIT: i32 = 3;
pub const PLATSPEED: Fixed = FRACUNIT;
pub const MAXPLATS: usize = 30;

pub const BUTTONTIME: i32 = 35;

/// `result_e` of `T_MovePlane`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoveResult {
    Ok,
    Crushed,
    PastDest,
}

/// `ceiling_t`; `active` is false while in stasis (`function == NULL`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ceiling {
    pub type_: i32,
    pub sector: usize,
    pub bottomheight: Fixed,
    pub topheight: Fixed,
    pub speed: Fixed,
    pub crush: bool,
    pub direction: i32,
    pub tag: i32,
    pub olddirection: i32,
    pub active: bool,
}

/// `floormove_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FloorMove {
    pub type_: i32,
    pub crush: bool,
    pub sector: usize,
    pub direction: i32,
    pub newspecial: i32,
    pub texture: i16,
    pub floordestheight: Fixed,
    pub speed: Fixed,
}

/// `plat_t`; `active` is false while in stasis (`function == NULL`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Plat {
    pub sector: usize,
    pub speed: Fixed,
    pub low: Fixed,
    pub high: Fixed,
    pub wait: i32,
    pub count: i32,
    pub status: i32,
    pub oldstatus: i32,
    pub crush: bool,
    pub tag: i32,
    pub type_: i32,
    pub active: bool,
}

/// `alphSwitchList`.
const SWITCHES: [(&[u8], &[u8], i16); 40] = [
    (b"SW1BRCOM", b"SW2BRCOM", 1),
    (b"SW1BRN1", b"SW2BRN1", 1),
    (b"SW1BRN2", b"SW2BRN2", 1),
    (b"SW1BRNGN", b"SW2BRNGN", 1),
    (b"SW1BROWN", b"SW2BROWN", 1),
    (b"SW1COMM", b"SW2COMM", 1),
    (b"SW1COMP", b"SW2COMP", 1),
    (b"SW1DIRT", b"SW2DIRT", 1),
    (b"SW1EXIT", b"SW2EXIT", 1),
    (b"SW1GRAY", b"SW2GRAY", 1),
    (b"SW1GRAY1", b"SW2GRAY1", 1),
    (b"SW1METAL", b"SW2METAL", 1),
    (b"SW1PIPE", b"SW2PIPE", 1),
    (b"SW1SLAD", b"SW2SLAD", 1),
    (b"SW1STARG", b"SW2STARG", 1),
    (b"SW1STON1", b"SW2STON1", 1),
    (b"SW1STON2", b"SW2STON2", 1),
    (b"SW1STONE", b"SW2STONE", 1),
    (b"SW1STRTN", b"SW2STRTN", 1),
    (b"SW1BLUE", b"SW2BLUE", 2),
    (b"SW1CMT", b"SW2CMT", 2),
    (b"SW1GARG", b"SW2GARG", 2),
    (b"SW1GSTON", b"SW2GSTON", 2),
    (b"SW1HOT", b"SW2HOT", 2),
    (b"SW1LION", b"SW2LION", 2),
    (b"SW1SATYR", b"SW2SATYR", 2),
    (b"SW1SKIN", b"SW2SKIN", 2),
    (b"SW1VINE", b"SW2VINE", 2),
    (b"SW1WOOD", b"SW2WOOD", 2),
    (b"SW1PANEL", b"SW2PANEL", 3),
    (b"SW1ROCK", b"SW2ROCK", 3),
    (b"SW1MET2", b"SW2MET2", 3),
    (b"SW1WDMET", b"SW2WDMET", 3),
    (b"SW1BRIK", b"SW2BRIK", 3),
    (b"SW1MOD1", b"SW2MOD1", 3),
    (b"SW1ZIM", b"SW2ZIM", 3),
    (b"SW1STON6", b"SW2STON6", 3),
    (b"SW1TEK", b"SW2TEK", 3),
    (b"SW1MARB", b"SW2MARB", 3),
    (b"SW1SKULL", b"SW2SKULL", 3),
];

/// `P_InitSwitchList`: the texture numbers, in pairs.
pub fn init_switch_list(
    rd: &crate::rdata::RenderData,
    gamemode: crate::world::GameMode,
) -> Result<Vec<i32>, crate::wad::WadError> {
    use crate::world::GameMode;
    let episode = match gamemode {
        GameMode::Registered | GameMode::Retail => 2,
        GameMode::Commercial => 3,
        _ => 1,
    };
    let mut list = Vec::new();
    for &(n1, n2, ep) in &SWITCHES {
        if ep <= episode {
            list.push(rd.texture_num_for_name(n1)?);
            list.push(rd.texture_num_for_name(n2)?);
        }
    }
    Ok(list)
}

impl World {
    // ------------------------------------------------------------ searches

    fn line_tag(&self, line: usize) -> i16 {
        self.level.lines[line].tag
    }

    /// `P_FindSectorFromLineTag`.
    pub fn find_sector_from_line_tag(&self, line: usize, start: i32) -> i32 {
        let tag = self.line_tag(line);
        let mut i = (start + 1) as usize;
        while i < self.level.sectors.len() {
            if self.level.sectors[i].tag == tag {
                return i as i32;
            }
            i += 1;
        }
        -1
    }

    fn next_sector_of(&self, line: usize, sec: usize) -> Option<usize> {
        self.level.next_sector(line, sec)
    }

    /// `P_FindLowestFloorSurrounding`.
    pub fn find_lowest_floor_surrounding(&self, sec: usize) -> Fixed {
        let mut floor = self.level.sectors[sec].floorheight;
        for &l in &self.level.sectors[sec].lines {
            if let Some(o) = self.next_sector_of(l, sec) {
                if self.level.sectors[o].floorheight < floor {
                    floor = self.level.sectors[o].floorheight;
                }
            }
        }
        floor
    }

    /// `P_FindHighestFloorSurrounding`.
    pub fn find_highest_floor_surrounding(&self, sec: usize) -> Fixed {
        let mut floor = -500 * FRACUNIT;
        for &l in &self.level.sectors[sec].lines {
            if let Some(o) = self.next_sector_of(l, sec) {
                if self.level.sectors[o].floorheight > floor {
                    floor = self.level.sectors[o].floorheight;
                }
            }
        }
        floor
    }

    /// `P_FindNextHighestFloor`.
    pub fn find_next_highest_floor(&mut self, sec: usize, currentheight: i32) -> Fixed {
        let mut height = currentheight;
        let mut list: Vec<Fixed> = Vec::new();
        for li in 0..self.level.sectors[sec].lines.len() {
            let l = self.level.sectors[sec].lines[li];
            if let Some(o) = self.next_sector_of(l, sec) {
                let fh = self.level.sectors[o].floorheight;
                if fh > height {
                    if list.len() == 21 {
                        height = fh;
                    } else if list.len() == 22 {
                        self.missing("Sector with more than 22 adjoining sectors. Vanilla will crash here");
                    }
                    list.push(fh);
                }
            }
        }
        if list.is_empty() {
            return currentheight;
        }
        let mut min = list[0];
        for &h in &list[1..] {
            if h < min {
                min = h;
            }
        }
        min
    }

    /// `P_FindLowestCeilingSurrounding`.
    pub fn find_lowest_ceiling_surrounding_(&self, sec: usize) -> Fixed {
        let mut height = i32::MAX;
        for &l in &self.level.sectors[sec].lines {
            if let Some(o) = self.next_sector_of(l, sec) {
                if self.level.sectors[o].ceilingheight < height {
                    height = self.level.sectors[o].ceilingheight;
                }
            }
        }
        height
    }

    /// `P_FindHighestCeilingSurrounding`.
    pub fn find_highest_ceiling_surrounding(&self, sec: usize) -> Fixed {
        let mut height = 0;
        for &l in &self.level.sectors[sec].lines {
            if let Some(o) = self.next_sector_of(l, sec) {
                if self.level.sectors[o].ceilingheight > height {
                    height = self.level.sectors[o].ceilingheight;
                }
            }
        }
        height
    }

    fn sorg(sec: usize) -> SoundOrigin {
        SoundOrigin::Sector(sec)
    }

    // ------------------------------------------------------------ planes

    /// `T_MovePlane`.
    pub fn move_plane(&mut self, sector: usize, speed: Fixed, dest: Fixed, crush: bool, floor_or_ceiling: i32, direction: i32) -> MoveResult {
        let s = |w: &World| (w.level.sectors[sector].floorheight, w.level.sectors[sector].ceilingheight);
        match (floor_or_ceiling, direction) {
            (0, -1) => {
                let (fh, _) = s(self);
                if fh.wrapping_sub(speed) < dest {
                    let lastpos = fh;
                    self.level.sectors[sector].floorheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].floorheight = lastpos;
                        self.change_sector(sector, crush);
                    }
                    return MoveResult::PastDest;
                }
                let lastpos = fh;
                self.level.sectors[sector].floorheight = fh.wrapping_sub(speed);
                if self.change_sector(sector, crush) {
                    self.level.sectors[sector].floorheight = lastpos;
                    self.change_sector(sector, crush);
                    return MoveResult::Crushed;
                }
            }
            (0, 1) => {
                let (fh, _) = s(self);
                if fh.wrapping_add(speed) > dest {
                    let lastpos = fh;
                    self.level.sectors[sector].floorheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].floorheight = lastpos;
                        self.change_sector(sector, crush);
                    }
                    return MoveResult::PastDest;
                }
                let lastpos = fh;
                self.level.sectors[sector].floorheight = fh.wrapping_add(speed);
                if self.change_sector(sector, crush) {
                    if crush {
                        return MoveResult::Crushed;
                    }
                    self.level.sectors[sector].floorheight = lastpos;
                    self.change_sector(sector, crush);
                    return MoveResult::Crushed;
                }
            }
            (1, -1) => {
                let (_, ch) = s(self);
                if ch.wrapping_sub(speed) < dest {
                    let lastpos = ch;
                    self.level.sectors[sector].ceilingheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].ceilingheight = lastpos;
                        self.change_sector(sector, crush);
                    }
                    return MoveResult::PastDest;
                }
                let lastpos = ch;
                self.level.sectors[sector].ceilingheight = ch.wrapping_sub(speed);
                if self.change_sector(sector, crush) {
                    if crush {
                        return MoveResult::Crushed;
                    }
                    self.level.sectors[sector].ceilingheight = lastpos;
                    self.change_sector(sector, crush);
                    return MoveResult::Crushed;
                }
            }
            (1, 1) => {
                let (_, ch) = s(self);
                if ch.wrapping_add(speed) > dest {
                    let lastpos = ch;
                    self.level.sectors[sector].ceilingheight = dest;
                    if self.change_sector(sector, crush) {
                        self.level.sectors[sector].ceilingheight = lastpos;
                        self.change_sector(sector, crush);
                    }
                    return MoveResult::PastDest;
                }
                self.level.sectors[sector].ceilingheight = ch.wrapping_add(speed);
                self.change_sector(sector, crush);
            }
            _ => {}
        }
        MoveResult::Ok
    }

    // ------------------------------------------------------------ doors

    /// `T_VerticalDoor`.
    pub fn t_vertical_door(&mut self, id: usize) {
        let ThinkerKind::Door(mut d) = self.thinkers[id].kind else { return };
        let org = Self::sorg(d.sector);
        match d.direction {
            0 => {
                d.topcountdown -= 1;
                if d.topcountdown == 0 {
                    match d.type_ {
                        VLD_BLAZERAISE => {
                            d.direction = -1;
                            self.set_door(id, d);
                            self.start_sound(org, sounds::SFX_BDCLS);
                        }
                        VLD_NORMAL => {
                            d.direction = -1;
                            self.set_door(id, d);
                            self.start_sound(org, sounds::SFX_DORCLS);
                        }
                        VLD_CLOSE30THENOPEN => {
                            d.direction = 1;
                            self.set_door(id, d);
                            self.start_sound(org, sounds::SFX_DOROPN);
                        }
                        _ => {}
                    }
                }
            }
            2 => {
                d.topcountdown -= 1;
                if d.topcountdown == 0 && d.type_ == VLD_RAISEIN5MINS {
                    d.direction = 1;
                    d.type_ = VLD_NORMAL;
                    self.set_door(id, d);
                    self.start_sound(org, sounds::SFX_DOROPN);
                }
            }
            -1 => {
                let floor = self.level.sectors[d.sector].floorheight;
                let res = self.move_plane(d.sector, d.speed, floor, false, 1, d.direction);
                if res == MoveResult::PastDest {
                    match d.type_ {
                        VLD_BLAZERAISE | VLD_BLAZECLOSE => {
                            self.level.sectors[d.sector].specialdata = None;
                            self.remove_thinker(id);
                            self.start_sound(org, sounds::SFX_BDCLS);
                        }
                        VLD_NORMAL | VLD_CLOSE => {
                            self.level.sectors[d.sector].specialdata = None;
                            self.remove_thinker(id);
                        }
                        VLD_CLOSE30THENOPEN => {
                            d.direction = 0;
                            d.topcountdown = TICRATE * 30;
                        }
                        _ => {}
                    }
                } else if res == MoveResult::Crushed {
                    match d.type_ {
                        VLD_BLAZECLOSE | VLD_CLOSE => {}
                        _ => {
                            d.direction = 1;
                            self.set_door(id, d);
                            self.start_sound(org, sounds::SFX_DOROPN);
                        }
                    }
                }
            }
            1 => {
                let res = self.move_plane(d.sector, d.speed, d.topheight, false, 1, d.direction);
                if res == MoveResult::PastDest {
                    match d.type_ {
                        VLD_BLAZERAISE | VLD_NORMAL => {
                            d.direction = 0;
                            d.topcountdown = d.topwait;
                        }
                        VLD_CLOSE30THENOPEN | VLD_BLAZEOPEN | VLD_OPEN => {
                            self.level.sectors[d.sector].specialdata = None;
                            self.remove_thinker(id);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        self.set_door(id, d);
    }

    fn set_door(&mut self, id: usize, d: Door) {
        if let ThinkerKind::Door(cur) = &mut self.thinkers[id].kind {
            *cur = d;
        }
    }

    /// `EV_DoLockedDoor`.
    pub fn ev_do_locked_door(&mut self, line: usize, type_: i32, thing: usize) -> i32 {
        let Some(pn) = self.mo(thing).player else { return 0 };
        let p = &self.players[pn];
        let (need, msg) = match self.level.lines[line].special {
            99 | 133 => ([0usize, 3], "You need a blue key to activate this object"),
            134 | 135 => ([2, 5], "You need a red key to activate this object"),
            136 | 137 => ([1, 4], "You need a yellow key to activate this object"),
            _ => return self.ev_do_door(line, type_),
        };
        if p.cards[need[0]] == 0 && p.cards[need[1]] == 0 {
            self.players[pn].message = Some(msg.to_string());
            self.start_sound(SoundOrigin::None, sounds::SFX_OOF);
            return 0;
        }
        self.ev_do_door(line, type_)
    }

    /// `EV_DoDoor`.
    pub fn ev_do_door(&mut self, line: usize, type_: i32) -> i32 {
        let mut secnum = -1;
        let mut rtn = 0;
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            rtn = 1;
            let mut d = Door { type_, sector: sec, topwait: VDOORWAIT, speed: VDOORSPEED, ..Door::default() };
            let id = self.add_thinker(ThinkerKind::Door(d));
            self.level.sectors[sec].specialdata = Some(id);
            let org = Self::sorg(sec);
            let ceil = self.level.sectors[sec].ceilingheight;
            match type_ {
                VLD_BLAZECLOSE => {
                    d.topheight = self.find_lowest_ceiling_surrounding_(sec).wrapping_sub(4 * FRACUNIT);
                    d.direction = -1;
                    d.speed = VDOORSPEED * 4;
                    self.set_door(id, d);
                    self.start_sound(org, sounds::SFX_BDCLS);
                }
                VLD_CLOSE => {
                    d.topheight = self.find_lowest_ceiling_surrounding_(sec).wrapping_sub(4 * FRACUNIT);
                    d.direction = -1;
                    self.set_door(id, d);
                    self.start_sound(org, sounds::SFX_DORCLS);
                }
                VLD_CLOSE30THENOPEN => {
                    d.topheight = ceil;
                    d.direction = -1;
                    self.set_door(id, d);
                    self.start_sound(org, sounds::SFX_DORCLS);
                }
                VLD_BLAZERAISE | VLD_BLAZEOPEN => {
                    d.direction = 1;
                    d.topheight = self.find_lowest_ceiling_surrounding_(sec).wrapping_sub(4 * FRACUNIT);
                    d.speed = VDOORSPEED * 4;
                    self.set_door(id, d);
                    if d.topheight != ceil {
                        self.start_sound(org, sounds::SFX_BDOPN);
                    }
                }
                VLD_NORMAL | VLD_OPEN => {
                    d.direction = 1;
                    d.topheight = self.find_lowest_ceiling_surrounding_(sec).wrapping_sub(4 * FRACUNIT);
                    self.set_door(id, d);
                    if d.topheight != ceil {
                        self.start_sound(org, sounds::SFX_DOROPN);
                    }
                }
                _ => {}
            }
        }
        rtn
    }

    /// `EV_VerticalDoor`.
    pub fn ev_vertical_door(&mut self, line: usize, thing: usize) {
        let player = self.mo(thing).player;
        let special = self.level.lines[line].special;
        let locked = match special {
            26 | 32 => Some(([0usize, 3], "You need a blue key to open this door")),
            27 | 34 => Some(([1, 4], "You need a yellow key to open this door")),
            28 | 33 => Some(([2, 5], "You need a red key to open this door")),
            _ => None,
        };
        if let Some((need, msg)) = locked {
            let Some(pn) = player else { return };
            let p = &self.players[pn];
            if p.cards[need[0]] == 0 && p.cards[need[1]] == 0 {
                self.players[pn].message = Some(msg.to_string());
                self.start_sound(SoundOrigin::None, sounds::SFX_OOF);
                return;
            }
        }
        let side1 = self.level.lines[line].sidenum[1];
        if side1 < 0 {
            self.missing("EV_VerticalDoor: one-sided line");
            return;
        }
        let sec = self.level.sides[side1 as usize].sector;
        if let Some(sd) = self.level.sectors[sec].specialdata {
            if matches!(special, 1 | 26 | 27 | 28 | 117) {
                match &mut self.thinkers[sd].kind {
                    ThinkerKind::Door(door) => {
                        if door.direction == -1 {
                            door.direction = 1;
                        } else {
                            if player.is_none() {
                                return;
                            }
                            door.direction = -1;
                        }
                    }
                    ThinkerKind::Plat(plat) => {
                        // door->direction is plat->count in the plat struct.
                        if plat.count == -1 {
                            plat.count = 1;
                        } else {
                            if player.is_none() {
                                return;
                            }
                            plat.wait = -1;
                        }
                    }
                    _ => self.missing("EV_VerticalDoor: special data is not a door or plat"),
                }
                return;
            }
        }
        let org = Self::sorg(sec);
        match special {
            117 | 118 => self.start_sound(org, sounds::SFX_BDOPN),
            _ => self.start_sound(org, sounds::SFX_DOROPN),
        }
        let mut d = Door { sector: sec, direction: 1, speed: VDOORSPEED, topwait: VDOORWAIT, ..Door::default() };
        match special {
            1 | 26 | 27 | 28 => d.type_ = VLD_NORMAL,
            31..=34 => {
                d.type_ = VLD_OPEN;
                self.level.lines[line].special = 0;
            }
            117 => {
                d.type_ = VLD_BLAZERAISE;
                d.speed = VDOORSPEED * 4;
            }
            118 => {
                d.type_ = VLD_BLAZEOPEN;
                self.level.lines[line].special = 0;
                d.speed = VDOORSPEED * 4;
            }
            _ => {}
        }
        d.topheight = self.find_lowest_ceiling_surrounding_(sec).wrapping_sub(4 * FRACUNIT);
        let id = self.add_thinker(ThinkerKind::Door(d));
        self.level.sectors[sec].specialdata = Some(id);
    }

    // ------------------------------------------------------------ floors

    /// `T_MoveFloor`.
    pub fn t_move_floor(&mut self, id: usize) {
        let ThinkerKind::Floor(f) = self.thinkers[id].kind else { return };
        let res = self.move_plane(f.sector, f.speed, f.floordestheight, f.crush, 0, f.direction);
        let org = Self::sorg(f.sector);
        if self.leveltime & 7 == 0 {
            self.start_sound(org, sounds::SFX_STNMOV);
        }
        if res == MoveResult::PastDest {
            self.level.sectors[f.sector].specialdata = None;
            if (f.direction == 1 && f.type_ == DONUTRAISE) || (f.direction == -1 && f.type_ == LOWERANDCHANGE) {
                self.level.sectors[f.sector].special = f.newspecial as i16;
                self.level.sectors[f.sector].floorpic = f.texture;
            }
            self.remove_thinker(id);
            self.start_sound(org, sounds::SFX_PSTOP);
        }
    }

    fn new_floor(&mut self, sec: usize, f: FloorMove) -> usize {
        let id = self.add_thinker(ThinkerKind::Floor(f));
        self.level.sectors[sec].specialdata = Some(id);
        id
    }

    fn set_floor(&mut self, id: usize, f: FloorMove) {
        if let ThinkerKind::Floor(cur) = &mut self.thinkers[id].kind {
            *cur = f;
        }
    }

    fn side_of(&self, sec: usize, i: usize, side: usize) -> usize {
        let l = self.level.sectors[sec].lines[i];
        self.level.lines[l].sidenum[side] as u16 as usize
    }

    /// `EV_DoFloor`.
    pub fn ev_do_floor(&mut self, line: usize, floortype: i32) -> i32 {
        let mut secnum = -1;
        let mut rtn = 0;
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let mut sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            rtn = 1;
            let mut f = FloorMove { type_: floortype, ..FloorMove::default() };
            let id = self.new_floor(sec, f);
            let fh = self.level.sectors[sec].floorheight;
            match floortype {
                LOWERFLOOR => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_highest_floor_surrounding(sec);
                }
                LOWERFLOORTOLOWEST => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_lowest_floor_surrounding(sec);
                }
                TURBOLOWER => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED * 4;
                    f.floordestheight = self.find_highest_floor_surrounding(sec);
                    if f.floordestheight != fh {
                        f.floordestheight = f.floordestheight.wrapping_add(8 * FRACUNIT);
                    }
                }
                RAISEFLOORCRUSH | RAISEFLOOR => {
                    if floortype == RAISEFLOORCRUSH {
                        f.crush = true;
                    }
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_lowest_ceiling_surrounding_(sec);
                    let ch = self.level.sectors[sec].ceilingheight;
                    if f.floordestheight > ch {
                        f.floordestheight = ch;
                    }
                    f.floordestheight = f.floordestheight.wrapping_sub((8 * FRACUNIT) * i32::from(floortype == RAISEFLOORCRUSH));
                }
                RAISEFLOORTURBO => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED * 4;
                    f.floordestheight = self.find_next_highest_floor(sec, fh);
                }
                RAISEFLOORTONEAREST => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_next_highest_floor(sec, fh);
                }
                RAISEFLOOR24 => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = fh.wrapping_add(24 * FRACUNIT);
                }
                RAISEFLOOR512 => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = fh.wrapping_add(512 * FRACUNIT);
                }
                RAISEFLOOR24ANDCHANGE => {
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = fh.wrapping_add(24 * FRACUNIT);
                    if let Some(fs) = self.level.lines[line].frontsector {
                        self.level.sectors[sec].floorpic = self.level.sectors[fs].floorpic;
                        self.level.sectors[sec].special = self.level.sectors[fs].special;
                    }
                }
                RAISETOTEXTURE => {
                    let mut minsize = i32::MAX;
                    f.direction = 1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    for i in 0..self.level.sectors[sec].lines.len() {
                        let l = self.level.sectors[sec].lines[i];
                        if self.level.lines[l].flags & ML_TWOSIDED != 0 {
                            for side in 0..2 {
                                let sd = self.side_of(sec, i, side);
                                let bt = self.level.sides[sd].bottomtexture;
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
                LOWERANDCHANGE => {
                    f.direction = -1;
                    f.sector = sec;
                    f.speed = FLOORSPEED;
                    f.floordestheight = self.find_lowest_floor_surrounding(sec);
                    f.texture = self.level.sectors[sec].floorpic;
                    let orig = sec;
                    for i in 0..self.level.sectors[orig].lines.len() {
                        let l = self.level.sectors[orig].lines[i];
                        if self.level.lines[l].flags & ML_TWOSIDED != 0 {
                            let s0 = self.side_of(orig, i, 0);
                            let other = if self.level.sides[s0].sector == orig {
                                self.level.sides[self.side_of(orig, i, 1)].sector
                            } else {
                                self.level.sides[s0].sector
                            };
                            sec = other;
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
            self.set_floor(id, f);
        }
        rtn
    }

    /// `EV_BuildStairs`.
    pub fn ev_build_stairs(&mut self, line: usize, type_: i32) -> i32 {
        let mut secnum = -1;
        let mut rtn = 0;
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let mut sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            rtn = 1;
            let (speed, stairsize) = if type_ == BUILD8 { (FLOORSPEED / 4, 8 * FRACUNIT) } else { (FLOORSPEED * 4, 16 * FRACUNIT) };
            let mut height = self.level.sectors[sec].floorheight.wrapping_add(stairsize);
            let f = FloorMove { direction: 1, sector: sec, speed, floordestheight: height, ..FloorMove::default() };
            self.new_floor(sec, f);
            let texture = self.level.sectors[sec].floorpic;
            loop {
                let mut ok = false;
                for i in 0..self.level.sectors[sec].lines.len() {
                    let l = self.level.sectors[sec].lines[i];
                    let ld = &self.level.lines[l];
                    if ld.flags & ML_TWOSIDED == 0 {
                        continue;
                    }
                    let Some(fs) = ld.frontsector else { continue };
                    if secnum as usize != fs {
                        continue;
                    }
                    let Some(ts) = ld.backsector else { continue };
                    if self.level.sectors[ts].floorpic != texture {
                        continue;
                    }
                    height = height.wrapping_add(stairsize);
                    if self.level.sectors[ts].specialdata.is_some() {
                        continue;
                    }
                    sec = ts;
                    secnum = ts as i32;
                    let f = FloorMove { direction: 1, sector: sec, speed, floordestheight: height, ..FloorMove::default() };
                    self.new_floor(sec, f);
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

    /// `EV_DoDonut`.
    pub fn ev_do_donut(&mut self, line: usize) -> i32 {
        let mut secnum = -1;
        let mut rtn = 0;
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let s1 = secnum as usize;
            if self.level.sectors[s1].specialdata.is_some() {
                continue;
            }
            rtn = 1;
            let Some(&l0) = self.level.sectors[s1].lines.first() else { break };
            let Some(s2) = self.next_sector_of(l0, s1) else { break };
            for i in 0..self.level.sectors[s2].lines.len() {
                let l = self.level.sectors[s2].lines[i];
                let s3 = self.level.lines[l].backsector;
                if s3 == Some(s1) {
                    continue;
                }
                let Some(s3) = s3 else {
                    self.missing("EV_DoDonut: NULL back sector");
                    break;
                };
                let (h3, p3) = (self.level.sectors[s3].floorheight, self.level.sectors[s3].floorpic);
                let f = FloorMove {
                    type_: DONUTRAISE,
                    crush: false,
                    direction: 1,
                    sector: s2,
                    speed: FLOORSPEED / 2,
                    texture: p3,
                    newspecial: 0,
                    floordestheight: h3,
                };
                self.new_floor(s2, f);
                let f = FloorMove {
                    type_: LOWERFLOOR,
                    crush: false,
                    direction: -1,
                    sector: s1,
                    speed: FLOORSPEED / 2,
                    floordestheight: h3,
                    ..FloorMove::default()
                };
                self.new_floor(s1, f);
                break;
            }
        }
        rtn
    }

    // ------------------------------------------------------------ ceilings

    /// `T_MoveCeiling`.
    pub fn t_move_ceiling(&mut self, id: usize) {
        let ThinkerKind::Ceiling(mut c) = self.thinkers[id].kind else { return };
        let org = Self::sorg(c.sector);
        match c.direction {
            1 => {
                let res = self.move_plane(c.sector, c.speed, c.topheight, false, 1, c.direction);
                if self.leveltime & 7 == 0 && c.type_ != SILENTCRUSHANDRAISE {
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                if res == MoveResult::PastDest {
                    match c.type_ {
                        RAISETOHIGHEST => {
                            self.remove_active_ceiling(id);
                            return;
                        }
                        SILENTCRUSHANDRAISE | FASTCRUSHANDRAISE | CRUSHANDRAISE => {
                            if c.type_ == SILENTCRUSHANDRAISE {
                                self.start_sound(org, sounds::SFX_PSTOP);
                            }
                            c.direction = -1;
                        }
                        _ => {}
                    }
                }
            }
            -1 => {
                let res = self.move_plane(c.sector, c.speed, c.bottomheight, c.crush, 1, c.direction);
                if self.leveltime & 7 == 0 && c.type_ != SILENTCRUSHANDRAISE {
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                if res == MoveResult::PastDest {
                    match c.type_ {
                        SILENTCRUSHANDRAISE | CRUSHANDRAISE | FASTCRUSHANDRAISE => {
                            if c.type_ == SILENTCRUSHANDRAISE {
                                self.start_sound(org, sounds::SFX_PSTOP);
                            }
                            if c.type_ != FASTCRUSHANDRAISE {
                                c.speed = CEILSPEED;
                            }
                            c.direction = 1;
                        }
                        LOWERANDCRUSH | LOWERTOFLOOR => {
                            self.remove_active_ceiling(id);
                            return;
                        }
                        _ => {}
                    }
                } else if res == MoveResult::Crushed && matches!(c.type_, SILENTCRUSHANDRAISE | CRUSHANDRAISE | LOWERANDCRUSH) {
                    c.speed = CEILSPEED / 8;
                }
            }
            _ => {}
        }
        if let ThinkerKind::Ceiling(cur) = &mut self.thinkers[id].kind {
            *cur = c;
        }
    }

    /// `EV_DoCeiling`.
    pub fn ev_do_ceiling(&mut self, line: usize, type_: i32) -> i32 {
        let mut secnum = -1;
        let mut rtn = 0;
        if matches!(type_, FASTCRUSHANDRAISE | SILENTCRUSHANDRAISE | CRUSHANDRAISE) {
            self.activate_in_stasis_ceiling(line);
        }
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            rtn = 1;
            let s = self.level.sectors[sec].clone();
            let mut c = Ceiling { sector: sec, crush: false, active: true, ..Ceiling::default() };
            match type_ {
                FASTCRUSHANDRAISE => {
                    c.crush = true;
                    c.topheight = s.ceilingheight;
                    c.bottomheight = s.floorheight.wrapping_add(8 * FRACUNIT);
                    c.direction = -1;
                    c.speed = CEILSPEED * 2;
                }
                SILENTCRUSHANDRAISE | CRUSHANDRAISE | LOWERANDCRUSH | LOWERTOFLOOR => {
                    if type_ == SILENTCRUSHANDRAISE || type_ == CRUSHANDRAISE {
                        c.crush = true;
                        c.topheight = s.ceilingheight;
                    }
                    c.bottomheight = s.floorheight;
                    if type_ != LOWERTOFLOOR {
                        c.bottomheight = c.bottomheight.wrapping_add(8 * FRACUNIT);
                    }
                    c.direction = -1;
                    c.speed = CEILSPEED;
                }
                RAISETOHIGHEST => {
                    c.topheight = self.find_highest_ceiling_surrounding(sec);
                    c.direction = 1;
                    c.speed = CEILSPEED;
                }
                _ => {}
            }
            c.tag = i32::from(s.tag);
            c.type_ = type_;
            let id = self.add_thinker(ThinkerKind::Ceiling(c));
            self.level.sectors[sec].specialdata = Some(id);
            if let Some(slot) = self.activeceilings.iter_mut().find(|x| x.is_none()) {
                *slot = Some(id);
            }
        }
        rtn
    }

    fn remove_active_ceiling(&mut self, id: usize) {
        for i in 0..MAXCEILINGS {
            if self.activeceilings[i] == Some(id) {
                if let ThinkerKind::Ceiling(c) = self.thinkers[id].kind {
                    self.level.sectors[c.sector].specialdata = None;
                }
                self.remove_thinker(id);
                self.activeceilings[i] = None;
                break;
            }
        }
    }

    /// `P_ActivateInStasisCeiling`.
    pub fn activate_in_stasis_ceiling(&mut self, line: usize) {
        let tag = i32::from(self.line_tag(line));
        for i in 0..MAXCEILINGS {
            if let Some(id) = self.activeceilings[i] {
                if let ThinkerKind::Ceiling(c) = &mut self.thinkers[id].kind {
                    if c.tag == tag && c.direction == 0 {
                        c.direction = c.olddirection;
                        c.active = true;
                    }
                }
            }
        }
    }

    /// `EV_CeilingCrushStop`.
    pub fn ev_ceiling_crush_stop(&mut self, line: usize) -> i32 {
        let tag = i32::from(self.line_tag(line));
        let mut rtn = 0;
        for i in 0..MAXCEILINGS {
            if let Some(id) = self.activeceilings[i] {
                if let ThinkerKind::Ceiling(c) = &mut self.thinkers[id].kind {
                    if c.tag == tag && c.direction != 0 {
                        c.olddirection = c.direction;
                        c.active = false;
                        c.direction = 0;
                        rtn = 1;
                    }
                }
            }
        }
        rtn
    }

    // ------------------------------------------------------------ plats

    /// `T_PlatRaise`.
    pub fn t_plat_raise(&mut self, id: usize) {
        let ThinkerKind::Plat(mut p) = self.thinkers[id].kind else { return };
        let org = Self::sorg(p.sector);
        match p.status {
            PLAT_UP => {
                let res = self.move_plane(p.sector, p.speed, p.high, p.crush, 0, 1);
                if (p.type_ == RAISEANDCHANGE || p.type_ == RAISETONEARESTANDCHANGE) && self.leveltime & 7 == 0 {
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                if res == MoveResult::Crushed && !p.crush {
                    p.count = p.wait;
                    p.status = PLAT_DOWN;
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_PSTART);
                } else if res == MoveResult::PastDest {
                    p.count = p.wait;
                    p.status = PLAT_WAITING;
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_PSTOP);
                    if matches!(p.type_, BLAZEDWUS | DOWNWAITUPSTAY | RAISEANDCHANGE | RAISETONEARESTANDCHANGE) {
                        self.remove_active_plat(id);
                    }
                    return;
                }
            }
            PLAT_DOWN => {
                let res = self.move_plane(p.sector, p.speed, p.low, false, 0, -1);
                if res == MoveResult::PastDest {
                    p.count = p.wait;
                    p.status = PLAT_WAITING;
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_PSTOP);
                }
            }
            PLAT_WAITING => {
                p.count -= 1;
                if p.count == 0 {
                    p.status = if self.level.sectors[p.sector].floorheight == p.low { PLAT_UP } else { PLAT_DOWN };
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_PSTART);
                }
            }
            _ => {}
        }
        self.set_plat(id, p);
    }

    fn set_plat(&mut self, id: usize, p: Plat) {
        if let ThinkerKind::Plat(cur) = &mut self.thinkers[id].kind {
            *cur = p;
        }
    }

    /// `EV_DoPlat`.
    pub fn ev_do_plat(&mut self, line: usize, type_: i32, amount: i32) -> i32 {
        let mut secnum = -1;
        let mut rtn = 0;
        if type_ == PERPETUALRAISE {
            let tag = i32::from(self.line_tag(line));
            self.activate_in_stasis(tag);
        }
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            rtn = 1;
            let mut p = Plat { type_, sector: sec, crush: false, tag: i32::from(self.line_tag(line)), active: true, ..Plat::default() };
            let id = self.add_thinker(ThinkerKind::Plat(p));
            self.level.sectors[sec].specialdata = Some(id);
            let org = Self::sorg(sec);
            let fh = self.level.sectors[sec].floorheight;
            let front_floorpic = || {};
            let _ = front_floorpic;
            match type_ {
                RAISETONEARESTANDCHANGE | RAISEANDCHANGE => {
                    p.speed = PLATSPEED / 2;
                    let s0 = self.level.lines[line].sidenum[0] as u16 as usize;
                    let fsec = self.level.sides[s0].sector;
                    self.level.sectors[sec].floorpic = self.level.sectors[fsec].floorpic;
                    if type_ == RAISETONEARESTANDCHANGE {
                        p.high = self.find_next_highest_floor(sec, fh);
                    } else {
                        p.high = fh.wrapping_add(amount * FRACUNIT);
                    }
                    p.wait = 0;
                    p.status = PLAT_UP;
                    if type_ == RAISETONEARESTANDCHANGE {
                        self.level.sectors[sec].special = 0;
                    }
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_STNMOV);
                }
                DOWNWAITUPSTAY | BLAZEDWUS => {
                    p.speed = if type_ == BLAZEDWUS { PLATSPEED * 8 } else { PLATSPEED * 4 };
                    p.low = self.find_lowest_floor_surrounding(sec);
                    if p.low > fh {
                        p.low = fh;
                    }
                    p.high = fh;
                    p.wait = TICRATE * PLATWAIT;
                    p.status = PLAT_DOWN;
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_PSTART);
                }
                PERPETUALRAISE => {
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
                    self.set_plat(id, p);
                    self.start_sound(org, sounds::SFX_PSTART);
                }
                _ => {}
            }
            match self.activeplats.iter_mut().find(|x| x.is_none()) {
                Some(slot) => *slot = Some(id),
                None => self.missing("P_AddActivePlat: no more plats!"),
            }
        }
        rtn
    }

    /// `P_ActivateInStasis`.
    pub fn activate_in_stasis(&mut self, tag: i32) {
        for i in 0..MAXPLATS {
            if let Some(id) = self.activeplats[i] {
                if let ThinkerKind::Plat(p) = &mut self.thinkers[id].kind {
                    if p.tag == tag && p.status == PLAT_IN_STASIS {
                        p.status = p.oldstatus;
                        p.active = true;
                    }
                }
            }
        }
    }

    /// `EV_StopPlat`.
    pub fn ev_stop_plat(&mut self, line: usize) {
        let tag = i32::from(self.line_tag(line));
        for j in 0..MAXPLATS {
            if let Some(id) = self.activeplats[j] {
                if let ThinkerKind::Plat(p) = &mut self.thinkers[id].kind {
                    if p.status != PLAT_IN_STASIS && p.tag == tag {
                        p.oldstatus = p.status;
                        p.status = PLAT_IN_STASIS;
                        p.active = false;
                    }
                }
            }
        }
    }

    fn remove_active_plat(&mut self, id: usize) {
        for i in 0..MAXPLATS {
            if self.activeplats[i] == Some(id) {
                if let ThinkerKind::Plat(p) = self.thinkers[id].kind {
                    self.level.sectors[p.sector].specialdata = None;
                }
                self.remove_thinker(id);
                self.activeplats[i] = None;
                return;
            }
        }
        self.missing("P_RemoveActivePlat: can't find plat!");
    }

    // ------------------------------------------------------------ lights

    /// `EV_StartLightStrobing`.
    pub fn ev_start_light_strobing(&mut self, line: usize) {
        let mut secnum = -1;
        loop {
            secnum = self.find_sector_from_line_tag(line, secnum);
            if secnum < 0 {
                break;
            }
            let sec = secnum as usize;
            if self.level.sectors[sec].specialdata.is_some() {
                continue;
            }
            self.spawn_strobe_flash_pub(sec, 35, false);
        }
    }

    /// `EV_TurnTagLightsOff`.
    pub fn ev_turn_tag_lights_off(&mut self, line: usize) {
        let tag = self.line_tag(line);
        for j in 0..self.level.sectors.len() {
            if self.level.sectors[j].tag == tag {
                let mut min = self.level.sectors[j].lightlevel;
                for &l in &self.level.sectors[j].lines {
                    if let Some(t) = self.level.next_sector(l, j) {
                        if self.level.sectors[t].lightlevel < min {
                            min = self.level.sectors[t].lightlevel;
                        }
                    }
                }
                self.level.sectors[j].lightlevel = min;
            }
        }
    }

    /// `EV_LightTurnOn`.
    pub fn ev_light_turn_on(&mut self, line: usize, mut bright: i32) {
        let tag = self.line_tag(line);
        for i in 0..self.level.sectors.len() {
            if self.level.sectors[i].tag == tag {
                if bright == 0 {
                    for &l in &self.level.sectors[i].lines {
                        if let Some(t) = self.level.next_sector(l, i) {
                            if i32::from(self.level.sectors[t].lightlevel) > bright {
                                bright = i32::from(self.level.sectors[t].lightlevel);
                            }
                        }
                    }
                }
                self.level.sectors[i].lightlevel = bright as i16;
            }
        }
    }

    // ------------------------------------------------------------ teleport

    /// `EV_Teleport`.
    pub fn ev_teleport(&mut self, line: usize, side: i32, thing: usize) -> i32 {
        if self.mo(thing).flags & info::MF_MISSILE != 0 {
            return 0;
        }
        if side == 1 {
            return 0;
        }
        let tag = self.line_tag(line);
        for i in 0..self.level.sectors.len() {
            if self.level.sectors[i].tag != tag {
                continue;
            }
            for id in 0..self.thinkers.len() {
                let t = &self.thinkers[id];
                if t.freed || t.removed {
                    continue;
                }
                let ThinkerKind::Mobj(m) = &t.kind else { continue };
                if m.type_ != info::MT_TELEPORTMAN {
                    continue;
                }
                if self.level.subsectors[m.subsector].sector != i {
                    continue;
                }
                let (mx, my, mangle) = (m.x, m.y, m.angle);
                let (oldx, oldy, oldz) = {
                    let t = self.mo(thing);
                    (t.x, t.y, t.z)
                };
                if !self.teleport_move(thing, mx, my) {
                    return 0;
                }
                if self.gameversion != crate::world::GameVersion::Final {
                    let fz = self.mo(thing).floorz;
                    self.mo_mut(thing).z = fz;
                }
                if let Some(pn) = self.mo(thing).player {
                    let z = self.mo(thing).z;
                    self.players[pn].viewz = z.wrapping_add(self.players[pn].viewheight);
                }
                let fog = self.spawn_mobj(oldx, oldy, oldz, info::MT_TFOG);
                self.start_sound(SoundOrigin::Mobj(fog), sounds::SFX_TELEPT);
                let an = (mangle >> ANGLETOFINESHIFT) as usize;
                let z = self.mo(thing).z;
                let fog = self.spawn_mobj(
                    mx.wrapping_add(20i32.wrapping_mul(finecosine(an))),
                    my.wrapping_add(20i32.wrapping_mul(finesine(an))),
                    z,
                    info::MT_TFOG,
                );
                self.start_sound(SoundOrigin::Mobj(fog), sounds::SFX_TELEPT);
                let is_player = self.mo(thing).player.is_some();
                let t = self.mo_mut(thing);
                if is_player {
                    t.reactiontime = 18;
                }
                t.angle = mangle;
                t.momx = 0;
                t.momy = 0;
                t.momz = 0;
                return 1;
            }
        }
        0
    }

    // ------------------------------------------------------------ switches

    fn start_button(&mut self, line: usize, w: i32, texture: i32, time: i32) {
        for b in &self.buttonlist {
            if b.btimer != 0 && b.line == Some(line) {
                return;
            }
        }
        let fs = self.level.lines[line].frontsector;
        for b in self.buttonlist.iter_mut() {
            if b.btimer == 0 {
                b.line = Some(line);
                b.where_ = w;
                b.btexture = texture;
                b.btimer = time;
                b.soundorg = fs;
                return;
            }
        }
        self.missing("P_StartButton: no button slots left!");
    }

    /// `P_ChangeSwitchTexture`.
    pub fn change_switch_texture(&mut self, line: usize, use_again: bool) {
        if !use_again {
            self.level.lines[line].special = 0;
        }
        let s0 = self.level.lines[line].sidenum[0] as u16 as usize;
        let side = self.level.sides[s0];
        let (textop, texmid, texbot) = (i32::from(side.toptexture), i32::from(side.midtexture), i32::from(side.bottomtexture));
        let sound = if self.level.lines[line].special == 11 { sounds::SFX_SWTCHX } else { sounds::SFX_SWTCHN };
        // S_StartSound(buttonlist->soundorg, ...): button slot 0's origin.
        let org = match self.buttonlist[0].soundorg {
            Some(s) => SoundOrigin::Sector(s),
            None => SoundOrigin::None,
        };
        for i in 0..self.switchlist.len() {
            let sw = self.switchlist[i];
            let other = self.switchlist[i ^ 1] as i16;
            if sw == textop {
                self.start_sound(org, sound);
                self.level.sides[s0].toptexture = other;
                if use_again {
                    self.start_button(line, 0, sw, BUTTONTIME);
                }
                return;
            } else if sw == texmid {
                self.start_sound(org, sound);
                self.level.sides[s0].midtexture = other;
                if use_again {
                    self.start_button(line, 1, sw, BUTTONTIME);
                }
                return;
            } else if sw == texbot {
                self.start_sound(org, sound);
                self.level.sides[s0].bottomtexture = other;
                if use_again {
                    self.start_button(line, 2, sw, BUTTONTIME);
                }
                return;
            }
        }
    }

    /// `P_UseSpecialLine`.
    pub fn use_special_line(&mut self, thing: usize, line: usize, side: i32) -> bool {
        let special = self.level.lines[line].special;
        if side != 0 && special != 124 {
            return false;
        }
        if self.mo(thing).player.is_none() {
            if self.level.lines[line].flags & ML_SECRET != 0 {
                return false;
            }
            if !matches!(special, 1 | 32 | 33 | 34) {
                return false;
            }
        }
        macro_rules! sw {
            ($e:expr, $again:expr) => {
                if $e != 0 {
                    self.change_switch_texture(line, $again);
                }
            };
        }
        match special {
            1 | 26 | 27 | 28 | 31 | 32 | 33 | 34 | 117 | 118 => self.ev_vertical_door(line, thing),
            7 => sw!(self.ev_build_stairs(line, BUILD8), false),
            9 => sw!(self.ev_do_donut(line), false),
            11 => {
                self.change_switch_texture(line, false);
                self.exit_level(false);
            }
            14 => sw!(self.ev_do_plat(line, RAISEANDCHANGE, 32), false),
            15 => sw!(self.ev_do_plat(line, RAISEANDCHANGE, 24), false),
            18 => sw!(self.ev_do_floor(line, RAISEFLOORTONEAREST), false),
            20 => sw!(self.ev_do_plat(line, RAISETONEARESTANDCHANGE, 0), false),
            21 => sw!(self.ev_do_plat(line, DOWNWAITUPSTAY, 0), false),
            23 => sw!(self.ev_do_floor(line, LOWERFLOORTOLOWEST), false),
            29 => sw!(self.ev_do_door(line, VLD_NORMAL), false),
            41 => sw!(self.ev_do_ceiling(line, LOWERTOFLOOR), false),
            71 => sw!(self.ev_do_floor(line, TURBOLOWER), false),
            49 => sw!(self.ev_do_ceiling(line, CRUSHANDRAISE), false),
            50 => sw!(self.ev_do_door(line, VLD_CLOSE), false),
            51 => {
                self.change_switch_texture(line, false);
                self.exit_level(true);
            }
            55 => sw!(self.ev_do_floor(line, RAISEFLOORCRUSH), false),
            101 => sw!(self.ev_do_floor(line, RAISEFLOOR), false),
            102 => sw!(self.ev_do_floor(line, LOWERFLOOR), false),
            103 => sw!(self.ev_do_door(line, VLD_OPEN), false),
            111 => sw!(self.ev_do_door(line, VLD_BLAZERAISE), false),
            112 => sw!(self.ev_do_door(line, VLD_BLAZEOPEN), false),
            113 => sw!(self.ev_do_door(line, VLD_BLAZECLOSE), false),
            122 => sw!(self.ev_do_plat(line, BLAZEDWUS, 0), false),
            127 => sw!(self.ev_build_stairs(line, TURBO16), false),
            131 => sw!(self.ev_do_floor(line, RAISEFLOORTURBO), false),
            133 | 135 | 137 => sw!(self.ev_do_locked_door(line, VLD_BLAZEOPEN, thing), false),
            140 => sw!(self.ev_do_floor(line, RAISEFLOOR512), false),
            42 => sw!(self.ev_do_door(line, VLD_CLOSE), true),
            43 => sw!(self.ev_do_ceiling(line, LOWERTOFLOOR), true),
            45 => sw!(self.ev_do_floor(line, LOWERFLOOR), true),
            60 => sw!(self.ev_do_floor(line, LOWERFLOORTOLOWEST), true),
            61 => sw!(self.ev_do_door(line, VLD_OPEN), true),
            62 => sw!(self.ev_do_plat(line, DOWNWAITUPSTAY, 1), true),
            63 => sw!(self.ev_do_door(line, VLD_NORMAL), true),
            64 => sw!(self.ev_do_floor(line, RAISEFLOOR), true),
            66 => sw!(self.ev_do_plat(line, RAISEANDCHANGE, 24), true),
            67 => sw!(self.ev_do_plat(line, RAISEANDCHANGE, 32), true),
            65 => sw!(self.ev_do_floor(line, RAISEFLOORCRUSH), true),
            68 => sw!(self.ev_do_plat(line, RAISETONEARESTANDCHANGE, 0), true),
            69 => sw!(self.ev_do_floor(line, RAISEFLOORTONEAREST), true),
            70 => sw!(self.ev_do_floor(line, TURBOLOWER), true),
            114 => sw!(self.ev_do_door(line, VLD_BLAZERAISE), true),
            115 => sw!(self.ev_do_door(line, VLD_BLAZEOPEN), true),
            116 => sw!(self.ev_do_door(line, VLD_BLAZECLOSE), true),
            123 => sw!(self.ev_do_plat(line, BLAZEDWUS, 0), true),
            132 => sw!(self.ev_do_floor(line, RAISEFLOORTURBO), true),
            99 | 134 | 136 => sw!(self.ev_do_locked_door(line, VLD_BLAZEOPEN, thing), true),
            138 => {
                self.ev_light_turn_on(line, 255);
                self.change_switch_texture(line, true);
            }
            139 => {
                self.ev_light_turn_on(line, 35);
                self.change_switch_texture(line, true);
            }
            _ => {}
        }
        true
    }

    /// `P_ShootSpecialLine`.
    pub fn shoot_special_line(&mut self, thing: usize, line: usize) {
        let special = self.level.lines[line].special;
        if self.mo(thing).player.is_none() && special != 46 {
            return;
        }
        match special {
            24 => {
                self.ev_do_floor(line, RAISEFLOOR);
                self.change_switch_texture(line, false);
            }
            46 => {
                self.ev_do_door(line, VLD_OPEN);
                self.change_switch_texture(line, true);
            }
            47 => {
                self.ev_do_plat(line, RAISETONEARESTANDCHANGE, 0);
                self.change_switch_texture(line, false);
            }
            _ => {}
        }
    }

    /// `P_CrossSpecialLine`.
    pub fn cross_special_line(&mut self, line: usize, side: i32, thing: usize) {
        let t = self.mo(thing);
        if t.player.is_none() {
            if matches!(
                t.type_,
                info::MT_ROCKET | info::MT_PLASMA | info::MT_BFG | info::MT_TROOPSHOT | info::MT_HEADSHOT | info::MT_BRUISERSHOT
            ) {
                return;
            }
            if !matches!(self.level.lines[line].special, 39 | 97 | 125 | 126 | 4 | 10 | 88) {
                return;
            }
        }
        let is_player = self.mo(thing).player.is_some();
        let once = |w: &mut World| w.level.lines[line].special = 0;
        match self.level.lines[line].special {
            2 => {
                self.ev_do_door(line, VLD_OPEN);
                once(self);
            }
            3 => {
                self.ev_do_door(line, VLD_CLOSE);
                once(self);
            }
            4 => {
                self.ev_do_door(line, VLD_NORMAL);
                once(self);
            }
            5 => {
                self.ev_do_floor(line, RAISEFLOOR);
                once(self);
            }
            6 => {
                self.ev_do_ceiling(line, FASTCRUSHANDRAISE);
                once(self);
            }
            8 => {
                self.ev_build_stairs(line, BUILD8);
                once(self);
            }
            10 => {
                self.ev_do_plat(line, DOWNWAITUPSTAY, 0);
                once(self);
            }
            12 => {
                self.ev_light_turn_on(line, 0);
                once(self);
            }
            13 => {
                self.ev_light_turn_on(line, 255);
                once(self);
            }
            16 => {
                self.ev_do_door(line, VLD_CLOSE30THENOPEN);
                once(self);
            }
            17 => {
                self.ev_start_light_strobing(line);
                once(self);
            }
            19 => {
                self.ev_do_floor(line, LOWERFLOOR);
                once(self);
            }
            22 => {
                self.ev_do_plat(line, RAISETONEARESTANDCHANGE, 0);
                once(self);
            }
            25 => {
                self.ev_do_ceiling(line, CRUSHANDRAISE);
                once(self);
            }
            30 => {
                self.ev_do_floor(line, RAISETOTEXTURE);
                once(self);
            }
            35 => {
                self.ev_light_turn_on(line, 35);
                once(self);
            }
            36 => {
                self.ev_do_floor(line, TURBOLOWER);
                once(self);
            }
            37 => {
                self.ev_do_floor(line, LOWERANDCHANGE);
                once(self);
            }
            38 => {
                self.ev_do_floor(line, LOWERFLOORTOLOWEST);
                once(self);
            }
            39 => {
                self.ev_teleport(line, side, thing);
                once(self);
            }
            40 => {
                self.ev_do_ceiling(line, RAISETOHIGHEST);
                self.ev_do_floor(line, LOWERFLOORTOLOWEST);
                once(self);
            }
            44 => {
                self.ev_do_ceiling(line, LOWERANDCRUSH);
                once(self);
            }
            52 => self.exit_level(false),
            53 => {
                self.ev_do_plat(line, PERPETUALRAISE, 0);
                once(self);
            }
            54 => {
                self.ev_stop_plat(line);
                once(self);
            }
            56 => {
                self.ev_do_floor(line, RAISEFLOORCRUSH);
                once(self);
            }
            57 => {
                self.ev_ceiling_crush_stop(line);
                once(self);
            }
            58 => {
                self.ev_do_floor(line, RAISEFLOOR24);
                once(self);
            }
            59 => {
                self.ev_do_floor(line, RAISEFLOOR24ANDCHANGE);
                once(self);
            }
            104 => {
                self.ev_turn_tag_lights_off(line);
                once(self);
            }
            108 => {
                self.ev_do_door(line, VLD_BLAZERAISE);
                once(self);
            }
            109 => {
                self.ev_do_door(line, VLD_BLAZEOPEN);
                once(self);
            }
            100 => {
                self.ev_build_stairs(line, TURBO16);
                once(self);
            }
            110 => {
                self.ev_do_door(line, VLD_BLAZECLOSE);
                once(self);
            }
            119 => {
                self.ev_do_floor(line, RAISEFLOORTONEAREST);
                once(self);
            }
            121 => {
                self.ev_do_plat(line, BLAZEDWUS, 0);
                once(self);
            }
            124 => self.exit_level(true),
            125 => {
                if !is_player {
                    self.ev_teleport(line, side, thing);
                    once(self);
                }
            }
            130 => {
                self.ev_do_floor(line, RAISEFLOORTURBO);
                once(self);
            }
            141 => {
                self.ev_do_ceiling(line, SILENTCRUSHANDRAISE);
                once(self);
            }
            72 => {
                self.ev_do_ceiling(line, LOWERANDCRUSH);
            }
            73 => {
                self.ev_do_ceiling(line, CRUSHANDRAISE);
            }
            74 => {
                self.ev_ceiling_crush_stop(line);
            }
            75 => {
                self.ev_do_door(line, VLD_CLOSE);
            }
            76 => {
                self.ev_do_door(line, VLD_CLOSE30THENOPEN);
            }
            77 => {
                self.ev_do_ceiling(line, FASTCRUSHANDRAISE);
            }
            79 => self.ev_light_turn_on(line, 35),
            80 => self.ev_light_turn_on(line, 0),
            81 => self.ev_light_turn_on(line, 255),
            82 => {
                self.ev_do_floor(line, LOWERFLOORTOLOWEST);
            }
            83 => {
                self.ev_do_floor(line, LOWERFLOOR);
            }
            84 => {
                self.ev_do_floor(line, LOWERANDCHANGE);
            }
            86 => {
                self.ev_do_door(line, VLD_OPEN);
            }
            87 => {
                self.ev_do_plat(line, PERPETUALRAISE, 0);
            }
            88 => {
                self.ev_do_plat(line, DOWNWAITUPSTAY, 0);
            }
            89 => self.ev_stop_plat(line),
            90 => {
                self.ev_do_door(line, VLD_NORMAL);
            }
            91 => {
                self.ev_do_floor(line, RAISEFLOOR);
            }
            92 => {
                self.ev_do_floor(line, RAISEFLOOR24);
            }
            93 => {
                self.ev_do_floor(line, RAISEFLOOR24ANDCHANGE);
            }
            94 => {
                self.ev_do_floor(line, RAISEFLOORCRUSH);
            }
            95 => {
                self.ev_do_plat(line, RAISETONEARESTANDCHANGE, 0);
            }
            96 => {
                self.ev_do_floor(line, RAISETOTEXTURE);
            }
            97 => {
                self.ev_teleport(line, side, thing);
            }
            98 => {
                self.ev_do_floor(line, TURBOLOWER);
            }
            105 => {
                self.ev_do_door(line, VLD_BLAZERAISE);
            }
            106 => {
                self.ev_do_door(line, VLD_BLAZEOPEN);
            }
            107 => {
                self.ev_do_door(line, VLD_BLAZECLOSE);
            }
            120 => {
                self.ev_do_plat(line, BLAZEDWUS, 0);
            }
            126 => {
                if !is_player {
                    self.ev_teleport(line, side, thing);
                }
            }
            128 => {
                self.ev_do_floor(line, RAISEFLOORTONEAREST);
            }
            129 => {
                self.ev_do_floor(line, RAISEFLOORTURBO);
            }
            _ => {}
        }
    }

    /// `G_ExitLevel` / `G_SecretExitLevel`: the game acts on it at the
    /// next `G_Ticker`.
    pub fn exit_level(&mut self, secret: bool) {
        self.exit_request = Some(secret);
    }
}
