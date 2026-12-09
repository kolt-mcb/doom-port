//! Sector and line specials: p_spec.c.
//!
//! The texture and flat animations of `P_UpdateSpecials` (`anims`) only
//! change the renderer's translation tables, which nothing the simulation
//! or the harness reads, so they are not here.

use crate::fixed::{Fixed, FRACUNIT};
use crate::info;
use crate::level::ML_TWOSIDED;
use crate::sounds;
use crate::world::*;

pub const MAXCEILINGS: usize = 30;
pub const MAXPLATS: usize = 30;
pub const MAXSWITCHES: usize = 50;

/// The globals of p_spec.c, p_ceilng.c, p_plats.c and p_switch.c.
#[derive(Clone, Debug)]
pub struct SpecVars {
    /// `activeceilings[]`: thinker ids.
    pub activeceilings: [Option<usize>; MAXCEILINGS],
    /// `activeplats[]`: thinker ids.
    pub activeplats: [Option<usize>; MAXPLATS],
    /// `switchlist[]` (texture numbers, pairs; ends with -1).
    pub switchlist: Vec<i32>,
    /// `numswitches`.
    pub numswitches: i32,
    /// `buttonlist[i].soundorg`: the sector whose `soundorg` the button
    /// points at (`&line->frontsector->soundorg`), or none (NULL).
    pub button_soundorg: [Option<usize>; MAXBUTTONS],
}

impl Default for SpecVars {
    fn default() -> Self {
        SpecVars {
            activeceilings: [None; MAXCEILINGS],
            activeplats: [None; MAXPLATS],
            switchlist: Vec::new(),
            numswitches: 0,
            button_soundorg: [None; MAXBUTTONS],
        }
    }
}

impl World {
    // ------------------------------------------------------------ utilities

    /// The `sides[]` index of side `n` of `line` (the C indexes with the
    /// signed short as is).
    pub(crate) fn line_side(&mut self, line: usize, n: usize) -> Option<usize> {
        let s = self.level.lines[line].sidenum[n];
        if s < 0 {
            self.missing("reading sides[-1]");
            return None;
        }
        Some(s as usize)
    }

    /// `getSide(currentSector, line, side)`.
    pub(crate) fn get_side(&mut self, sec: usize, i: usize, side: usize) -> Option<usize> {
        let line = self.level.sectors[sec].lines[i];
        self.line_side(line, side)
    }

    /// `getSector(currentSector, line, side)`.
    pub(crate) fn get_sector(&mut self, sec: usize, i: usize, side: usize) -> Option<usize> {
        self.get_side(sec, i, side).map(|s| self.level.sides[s].sector)
    }

    /// `twoSided(sector, line)`.
    pub(crate) fn two_sided(&self, sec: usize, i: usize) -> bool {
        let line = self.level.sectors[sec].lines[i];
        self.level.lines[line].flags & ML_TWOSIDED != 0
    }

    /// `P_FindLowestFloorSurrounding`.
    pub(crate) fn find_lowest_floor_surrounding(&self, sec: usize) -> Fixed {
        let mut floor = self.level.sectors[sec].floorheight;
        for &line in &self.level.sectors[sec].lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            if self.level.sectors[other].floorheight < floor {
                floor = self.level.sectors[other].floorheight;
            }
        }
        floor
    }

    /// `P_FindHighestFloorSurrounding`.
    pub(crate) fn find_highest_floor_surrounding(&self, sec: usize) -> Fixed {
        let mut floor = -500 * FRACUNIT;
        for &line in &self.level.sectors[sec].lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            if self.level.sectors[other].floorheight > floor {
                floor = self.level.sectors[other].floorheight;
            }
        }
        floor
    }

    /// `P_FindNextHighestFloor`, with the original's overflow of its
    /// 20-entry height list.
    pub(crate) fn find_next_highest_floor(&mut self, sec: usize, currentheight: i32) -> Fixed {
        const MAX_ADJOINING_SECTORS: usize = 20;
        let mut height = currentheight;
        let mut heightlist: Vec<Fixed> = Vec::new();
        let lines = self.level.sectors[sec].lines.clone();
        for line in lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            let fh = self.level.sectors[other].floorheight;
            if fh > height {
                // Emulation of memory (stack) overflow
                if heightlist.len() == MAX_ADJOINING_SECTORS + 1 {
                    height = fh;
                } else if heightlist.len() == MAX_ADJOINING_SECTORS + 2 {
                    // Fatal overflow: game crashes at 22 textures
                    self.missing("Sector with more than 22 adjoining sectors. Vanilla will crash here");
                    return currentheight;
                }
                heightlist.push(fh);
            }
        }
        // Find lowest height in list
        if heightlist.is_empty() {
            return currentheight;
        }
        let mut min = heightlist[0];
        for &h in &heightlist[1..] {
            if h < min {
                min = h;
            }
        }
        min
    }

    /// `P_FindLowestCeilingSurrounding`.
    pub(crate) fn find_lowest_ceiling_surrounding(&self, sec: usize) -> Fixed {
        let mut height = i32::MAX;
        for &line in &self.level.sectors[sec].lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            if self.level.sectors[other].ceilingheight < height {
                height = self.level.sectors[other].ceilingheight;
            }
        }
        height
    }

    /// `P_FindHighestCeilingSurrounding`.
    pub(crate) fn find_highest_ceiling_surrounding(&self, sec: usize) -> Fixed {
        let mut height = 0;
        for &line in &self.level.sectors[sec].lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            if self.level.sectors[other].ceilingheight > height {
                height = self.level.sectors[other].ceilingheight;
            }
        }
        height
    }

    /// `P_FindSectorFromLineTag` for a line with tag `tag`: the next sector
    /// after `start` with that tag, or -1.
    pub fn find_sector_from_tag(&self, tag: i16, start: i32) -> i32 {
        let n = self.level.sectors.len() as i32;
        let mut i = start + 1;
        while i < n {
            if self.level.sectors[i as usize].tag == tag {
                return i;
            }
            i += 1;
        }
        -1
    }

    /// `P_FindMinSurroundingLight`.
    pub(crate) fn find_min_surrounding_light(&self, sec: usize, max: i32) -> i32 {
        let mut min = max;
        for &line in &self.level.sectors[sec].lines {
            let Some(check) = self.level.next_sector(line, sec) else { continue };
            let l = i32::from(self.level.sectors[check].lightlevel);
            if l < min {
                min = l;
            }
        }
        min
    }

    // ------------------------------------------------------------ events

    /// `P_CrossSpecialLine`.
    pub fn cross_special_line(&mut self, linenum: usize, side: i32, thing: usize) {
        let line = linenum;
        let is_player = self.mo(thing).player.is_some();
        let special = self.level.lines[line].special;
        //	Triggers that other things can activate
        if !is_player {
            // Things that should NOT trigger specials...
            match self.mo(thing).type_ {
                info::MT_ROCKET
                | info::MT_PLASMA
                | info::MT_BFG
                | info::MT_TROOPSHOT
                | info::MT_HEADSHOT
                | info::MT_BRUISERSHOT => return,
                _ => {}
            }
            let ok = matches!(special, 39 | 97 | 125 | 126 | 4 | 10 | 88);
            if !ok {
                return;
            }
        }
        let tag = self.level.lines[line].tag;
        let l = Some(line);
        let clear = |w: &mut World| w.level.lines[line].special = 0;
        // Note: could use some const's here.
        match special {
            // TRIGGERS.
            // All from here to RETRIGGERS.
            2 => {
                self.ev_do_door(tag, VLD_OPEN);
                clear(self);
            }
            3 => {
                self.ev_do_door(tag, VLD_CLOSE);
                clear(self);
            }
            4 => {
                self.ev_do_door(tag, VLD_NORMAL);
                clear(self);
            }
            5 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR);
                clear(self);
            }
            6 => {
                self.ev_do_ceiling(tag, crate::ceiling::FAST_CRUSH_AND_RAISE);
                clear(self);
            }
            8 => {
                self.ev_build_stairs(tag, crate::floor::BUILD8);
                clear(self);
            }
            10 => {
                self.ev_do_plat(line, crate::plats::DOWN_WAIT_UP_STAY, 0);
                clear(self);
            }
            12 => {
                self.ev_light_turn_on(tag, 0);
                clear(self);
            }
            13 => {
                self.ev_light_turn_on(tag, 255);
                clear(self);
            }
            16 => {
                self.ev_do_door(tag, VLD_CLOSE30THENOPEN);
                clear(self);
            }
            17 => {
                self.ev_start_light_strobing(tag);
                clear(self);
            }
            19 => {
                self.ev_do_floor(l, tag, crate::floor::LOWER_FLOOR);
                clear(self);
            }
            22 => {
                self.ev_do_plat(line, crate::plats::RAISE_TO_NEAREST_AND_CHANGE, 0);
                clear(self);
            }
            25 => {
                self.ev_do_ceiling(tag, crate::ceiling::CRUSH_AND_RAISE);
                clear(self);
            }
            30 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_TO_TEXTURE);
                clear(self);
            }
            35 => {
                self.ev_light_turn_on(tag, 35);
                clear(self);
            }
            36 => {
                self.ev_do_floor(l, tag, crate::floor::TURBO_LOWER);
                clear(self);
            }
            37 => {
                self.ev_do_floor(l, tag, crate::floor::LOWER_AND_CHANGE);
                clear(self);
            }
            38 => {
                self.ev_do_floor(l, tag, crate::floor::LOWER_FLOOR_TO_LOWEST);
                clear(self);
            }
            39 => {
                // TELEPORT!
                self.ev_teleport(line, side, thing);
                clear(self);
            }
            40 => {
                // RaiseCeilingLowerFloor
                self.ev_do_ceiling(tag, crate::ceiling::RAISE_TO_HIGHEST);
                self.ev_do_floor(l, tag, crate::floor::LOWER_FLOOR_TO_LOWEST);
                clear(self);
            }
            44 => {
                self.ev_do_ceiling(tag, crate::ceiling::LOWER_AND_CRUSH);
                clear(self);
            }
            52 => {
                // EXIT!
                self.exit_level();
            }
            53 => {
                self.ev_do_plat(line, crate::plats::PERPETUAL_RAISE, 0);
                clear(self);
            }
            54 => {
                self.ev_stop_plat(tag);
                clear(self);
            }
            56 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR_CRUSH);
                clear(self);
            }
            57 => {
                self.ev_ceiling_crush_stop(tag);
                clear(self);
            }
            58 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR24);
                clear(self);
            }
            59 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR24_AND_CHANGE);
                clear(self);
            }
            104 => {
                self.ev_turn_tag_lights_off(tag);
                clear(self);
            }
            108 => {
                self.ev_do_door(tag, VLD_BLAZERAISE);
                clear(self);
            }
            109 => {
                self.ev_do_door(tag, VLD_BLAZEOPEN);
                clear(self);
            }
            100 => {
                self.ev_build_stairs(tag, crate::floor::TURBO16);
                clear(self);
            }
            110 => {
                self.ev_do_door(tag, VLD_BLAZECLOSE);
                clear(self);
            }
            119 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR_TO_NEAREST);
                clear(self);
            }
            121 => {
                self.ev_do_plat(line, crate::plats::BLAZE_DWUS, 0);
                clear(self);
            }
            124 => {
                // Secret EXIT
                self.secret_exit_level();
            }
            125 => {
                // TELEPORT MonsterONLY
                if !is_player {
                    self.ev_teleport(line, side, thing);
                    clear(self);
                }
            }
            130 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR_TURBO);
                clear(self);
            }
            141 => {
                self.ev_do_ceiling(tag, crate::ceiling::SILENT_CRUSH_AND_RAISE);
                clear(self);
            }
            // RETRIGGERS.  All from here till end.
            72 => {
                self.ev_do_ceiling(tag, crate::ceiling::LOWER_AND_CRUSH);
            }
            73 => {
                self.ev_do_ceiling(tag, crate::ceiling::CRUSH_AND_RAISE);
            }
            74 => {
                self.ev_ceiling_crush_stop(tag);
            }
            75 => {
                self.ev_do_door(tag, VLD_CLOSE);
            }
            76 => {
                self.ev_do_door(tag, VLD_CLOSE30THENOPEN);
            }
            77 => {
                self.ev_do_ceiling(tag, crate::ceiling::FAST_CRUSH_AND_RAISE);
            }
            79 => {
                self.ev_light_turn_on(tag, 35);
            }
            80 => {
                self.ev_light_turn_on(tag, 0);
            }
            81 => {
                self.ev_light_turn_on(tag, 255);
            }
            82 => {
                self.ev_do_floor(l, tag, crate::floor::LOWER_FLOOR_TO_LOWEST);
            }
            83 => {
                self.ev_do_floor(l, tag, crate::floor::LOWER_FLOOR);
            }
            84 => {
                self.ev_do_floor(l, tag, crate::floor::LOWER_AND_CHANGE);
            }
            86 => {
                self.ev_do_door(tag, VLD_OPEN);
            }
            87 => {
                self.ev_do_plat(line, crate::plats::PERPETUAL_RAISE, 0);
            }
            88 => {
                self.ev_do_plat(line, crate::plats::DOWN_WAIT_UP_STAY, 0);
            }
            89 => {
                self.ev_stop_plat(tag);
            }
            90 => {
                self.ev_do_door(tag, VLD_NORMAL);
            }
            91 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR);
            }
            92 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR24);
            }
            93 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR24_AND_CHANGE);
            }
            94 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR_CRUSH);
            }
            95 => {
                self.ev_do_plat(line, crate::plats::RAISE_TO_NEAREST_AND_CHANGE, 0);
            }
            96 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_TO_TEXTURE);
            }
            97 => {
                self.ev_teleport(line, side, thing);
            }
            98 => {
                self.ev_do_floor(l, tag, crate::floor::TURBO_LOWER);
            }
            105 => {
                self.ev_do_door(tag, VLD_BLAZERAISE);
            }
            106 => {
                self.ev_do_door(tag, VLD_BLAZEOPEN);
            }
            107 => {
                self.ev_do_door(tag, VLD_BLAZECLOSE);
            }
            120 => {
                self.ev_do_plat(line, crate::plats::BLAZE_DWUS, 0);
            }
            126 => {
                if !is_player {
                    self.ev_teleport(line, side, thing);
                }
            }
            128 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR_TO_NEAREST);
            }
            129 => {
                self.ev_do_floor(l, tag, crate::floor::RAISE_FLOOR_TURBO);
            }
            _ => {}
        }
    }

    /// `P_ShootSpecialLine`.
    pub fn shoot_special_line(&mut self, thing: usize, linenum: usize) {
        let line = linenum;
        let special = self.level.lines[line].special;
        //	Impacts that other things can activate.
        if self.mo(thing).player.is_none() && special != 46 {
            return;
        }
        let tag = self.level.lines[line].tag;
        match special {
            24 => {
                // RAISE FLOOR
                self.ev_do_floor(Some(line), tag, crate::floor::RAISE_FLOOR);
                self.change_switch_texture(line, false);
            }
            46 => {
                // OPEN DOOR
                self.ev_do_door(tag, VLD_OPEN);
                self.change_switch_texture(line, true);
            }
            47 => {
                // RAISE FLOOR NEAR AND CHANGE
                self.ev_do_plat(line, crate::plats::RAISE_TO_NEAREST_AND_CHANGE, 0);
                self.change_switch_texture(line, false);
            }
            _ => {}
        }
    }

    /// `P_PlayerInSpecialSector`.
    pub(crate) fn player_in_special_sector(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        let sec = self.level.subsectors[self.mo(mo).subsector].sector;
        // Falling, not all the way down yet?
        if self.mo(mo).z != self.level.sectors[sec].floorheight {
            return;
        }
        let ironfeet = self.players[pn].powers[PW_IRONFEET] != 0;
        let lt = self.leveltime;
        // Has hitten ground.
        match self.level.sectors[sec].special {
            5 => {
                // HELLSLIME DAMAGE
                if !ironfeet && lt & 0x1f == 0 {
                    self.damage_mobj(mo, None, None, 10);
                }
            }
            7 => {
                // NUKAGE DAMAGE
                if !ironfeet && lt & 0x1f == 0 {
                    self.damage_mobj(mo, None, None, 5);
                }
            }
            16 | 4 => {
                // SUPER HELLSLIME DAMAGE / STROBE HURT
                if (!ironfeet || self.rnd.p_random() < 5) && lt & 0x1f == 0 {
                    self.damage_mobj(mo, None, None, 20);
                }
            }
            9 => {
                // SECRET SECTOR
                self.players[pn].secretcount += 1;
                self.level.sectors[sec].special = 0;
            }
            11 => {
                // EXIT SUPER DAMAGE! (for E1M8 finale)
                self.players[pn].cheats &= !CF_GODMODE;
                if lt & 0x1f == 0 {
                    self.damage_mobj(mo, None, None, 20);
                }
                if self.players[pn].health <= 10 {
                    self.exit_level();
                }
            }
            s => self.missing(&format!("P_PlayerInSpecialSector: unknown special {s}")),
        }
    }

    // ------------------------------------------------------------ specials

    /// `P_SpawnSpecials`.
    pub fn spawn_specials(&mut self) {
        // levelTimer: no deathmatch time limit here.
        //  Init special SECTORs.
        for i in 0..self.level.sectors.len() {
            let special = self.level.sectors[i].special;
            match special {
                1 => self.spawn_light_flash(i),
                2 => self.spawn_strobe_flash(i, FASTDARK, false),
                3 => self.spawn_strobe_flash(i, SLOWDARK, false),
                4 => {
                    // STROBE FAST/DEATH SLIME
                    self.spawn_strobe_flash(i, FASTDARK, false);
                    self.level.sectors[i].special = 4;
                }
                8 => self.spawn_glowing_light(i),
                9 => self.totalsecret += 1,
                10 => self.spawn_door_close_in_30(i),
                12 => self.spawn_strobe_flash(i, SLOWDARK, true),
                13 => self.spawn_strobe_flash(i, FASTDARK, true),
                14 => self.spawn_door_raise_in_5_mins(i),
                17 => self.spawn_fire_flicker(i),
                _ => {}
            }
        }
        //  Init line EFFECTs
        self.linespeciallist.clear();
        for i in 0..self.level.lines.len() {
            if self.level.lines[i].special == 48 {
                if self.linespeciallist.len() >= MAXLINEANIMS {
                    self.missing("Too many scrolling wall linedefs! (Vanilla limit is 64)");
                    break;
                }
                self.linespeciallist.push(i);
            }
        }
        //  Init other misc stuff
        self.sv.activeceilings = [None; MAXCEILINGS];
        self.sv.activeplats = [None; MAXPLATS];
        self.buttonlist = [Button::default(); MAXBUTTONS];
        self.sv.button_soundorg = [None; MAXBUTTONS];
    }

    /// `P_UpdateSpecials` (the texture and flat animations only change the
    /// renderer's translation tables; see the module comment).
    pub fn update_specials(&mut self) {
        //  ANIMATE LINE SPECIALS
        for k in 0..self.linespeciallist.len() {
            let line = self.linespeciallist[k];
            if self.level.lines[line].special == 48 {
                // EFFECT FIRSTCOL SCROLL +
                let Some(s) = self.line_side(line, 0) else { continue };
                let side = &mut self.level.sides[s];
                side.textureoffset = side.textureoffset.wrapping_add(FRACUNIT);
            }
        }
        //  DO BUTTONS
        for i in 0..MAXBUTTONS {
            if self.buttonlist[i].btimer != 0 {
                self.buttonlist[i].btimer -= 1;
                if self.buttonlist[i].btimer == 0 {
                    let b = self.buttonlist[i];
                    if let Some(line) = b.line {
                        if let Some(s) = self.line_side(line, 0) {
                            let t = b.btexture as i16;
                            let side = &mut self.level.sides[s];
                            match b.where_ {
                                crate::switch::TOP => side.toptexture = t,
                                crate::switch::MIDDLE => side.midtexture = t,
                                crate::switch::BOTTOM => side.bottomtexture = t,
                                _ => {}
                            }
                        }
                    }
                    // The original passes &buttonlist[i].soundorg: the
                    // address of the pointer field itself.
                    self.start_sound(SoundOrigin::Button(i), sounds::SFX_SWTCHN);
                    self.buttonlist[i] = Button::default();
                    self.sv.button_soundorg[i] = None;
                }
            }
        }
    }

    /// `P_RespawnSpecials`: only respawns items in deathmatch 2.
    pub(crate) fn respawn_specials(&mut self) {
        if self.deathmatch != 2 {
            return;
        }
        self.missing("P_RespawnSpecials");
    }

    /// `EV_DoDonut`.
    pub fn ev_do_donut(&mut self, tag: i16) -> bool {
        use crate::floor::{DONUT_RAISE, FLOORSPEED, LOWER_FLOOR};
        let mut secnum = -1;
        let mut rtn = false;
        loop {
            secnum = self.find_sector_from_tag(tag, secnum);
            if secnum < 0 {
                break;
            }
            let s1 = secnum as usize;
            // ALREADY MOVING?  IF SO, KEEP GOING...
            if self.level.sectors[s1].specialdata.is_some() {
                continue;
            }
            rtn = true;
            let l0 = self.level.sectors[s1].lines[0];
            let Some(s2) = self.level.next_sector(l0, s1) else {
                // The port, like doomgeneric, stops here.
                break;
            };
            let s2lines = self.level.sectors[s2].lines.clone();
            for l in s2lines {
                let s3 = self.level.lines[l].backsector;
                if s3 == Some(s1) {
                    continue;
                }
                let (s3_floorheight, s3_floorpic) = match s3 {
                    // DonutOverrun with the default (Windows 98) values.
                    None => (0, 0x16i16),
                    Some(s3) => (self.level.sectors[s3].floorheight, self.level.sectors[s3].floorpic),
                };
                //	Spawn rising slime
                let id = self.add_thinker(ThinkerKind::Floor(FloorMove {
                    type_: DONUT_RAISE,
                    crush: false,
                    direction: 1,
                    sector: s2,
                    speed: FLOORSPEED / 2,
                    texture: s3_floorpic,
                    newspecial: 0,
                    floordestheight: s3_floorheight,
                }));
                self.level.sectors[s2].specialdata = Some(id);
                //	Spawn lowering donut-hole
                let id = self.add_thinker(ThinkerKind::Floor(FloorMove {
                    type_: LOWER_FLOOR,
                    crush: false,
                    direction: -1,
                    sector: s1,
                    speed: FLOORSPEED / 2,
                    floordestheight: s3_floorheight,
                    ..FloorMove::default()
                }));
                self.level.sectors[s1].specialdata = Some(id);
                break;
            }
        }
        rtn
    }
}
