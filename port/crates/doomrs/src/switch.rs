//! Switches and buttons: p_switch.c.

use crate::ceiling::{CRUSH_AND_RAISE, LOWER_TO_FLOOR};
use crate::floor::{
    BUILD8, LOWER_FLOOR, LOWER_FLOOR_TO_LOWEST, RAISE_FLOOR, RAISE_FLOOR512, RAISE_FLOOR_CRUSH, RAISE_FLOOR_TO_NEAREST,
    RAISE_FLOOR_TURBO, TURBO16, TURBO_LOWER,
};
use crate::plats::{BLAZE_DWUS, DOWN_WAIT_UP_STAY, RAISE_AND_CHANGE, RAISE_TO_NEAREST_AND_CHANGE};
use crate::rdata::RenderData;
use crate::sounds;
use crate::spec::MAXSWITCHES;
use crate::world::*;

/// `bwhere_e`.
pub const TOP: i32 = 0;
pub const MIDDLE: i32 = 1;
pub const BOTTOM: i32 = 2;

/// `BUTTONTIME`.
pub const BUTTONTIME: i32 = 35;

/// `ML_SECRET`.
const ML_SECRET: i16 = 32;

/// `alphSwitchList`: (name1, name2, episode).
const ALPH_SWITCH_LIST: [(&[u8], &[u8], i32); 41] = [
    // Doom shareware episode 1 switches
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
    // Doom registered episodes 2&3 switches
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
    // Doom II switches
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
    (b"", b"", 0),
];

impl World {
    /// `P_InitSwitchList` (the only part of `P_Init` that needs the
    /// texture tables).
    pub fn init_switch_list(&mut self, rd: &RenderData) {
        let episode = match self.gamemode {
            GameMode::Registered | GameMode::Retail => 2,
            GameMode::Commercial => 3,
            _ => 1,
        };
        let mut list = Vec::new();
        for (name1, name2, ep) in ALPH_SWITCH_LIST.iter().take(MAXSWITCHES) {
            if *ep == 0 {
                self.sv.numswitches = (list.len() / 2) as i32;
                list.push(-1);
                break;
            }
            if *ep <= episode {
                for name in [name1, name2] {
                    match rd.texture_num_for_name(name) {
                        Ok(t) => list.push(t),
                        Err(e) => {
                            self.missing(&e.0);
                            return;
                        }
                    }
                }
            }
        }
        self.sv.switchlist = list;
    }

    /// `P_StartButton`: start a button counting down till it turns off.
    pub fn start_button(&mut self, line: usize, w: i32, texture: i32, time: i32) {
        // See if button is already pressed
        for b in &self.buttonlist {
            if b.btimer != 0 && b.line == Some(line) {
                return;
            }
        }
        for i in 0..MAXBUTTONS {
            if self.buttonlist[i].btimer == 0 {
                let front = self.level.lines[line].frontsector;
                let b = &mut self.buttonlist[i];
                b.line = Some(line);
                b.where_ = w;
                b.btexture = texture;
                b.btimer = time;
                if let Some(f) = front {
                    b.soundorg = self.level.sectors[f].soundorg;
                }
                self.sv.button_soundorg[i] = front;
                return;
            }
        }
        self.missing("P_StartButton: no button slots left!");
    }

    /// `P_ChangeSwitchTexture`: swap a switch's texture to its other
    /// state; `use_again` starts a button that swaps it back.
    pub fn change_switch_texture(&mut self, line: usize, use_again: bool) {
        if !use_again {
            self.level.lines[line].special = 0;
        }
        let Some(s) = self.line_side(line, 0) else { return };
        let side = self.level.sides[s];
        let tex_top = i32::from(side.toptexture);
        let tex_mid = i32::from(side.midtexture);
        let tex_bot = i32::from(side.bottomtexture);
        let mut sound = sounds::SFX_SWTCHN;
        // EXIT SWITCH?
        if self.level.lines[line].special == 11 {
            sound = sounds::SFX_SWTCHX;
        }
        // The original plays it at buttonlist[0].soundorg (`buttonlist->soundorg`).
        let org = match self.sv.button_soundorg[0] {
            Some(sec) => SoundOrigin::Sector(sec),
            None => SoundOrigin::None,
        };
        let n = (self.sv.numswitches * 2).max(0) as usize;
        for i in 0..n {
            let sw = self.sv.switchlist[i];
            let other = self.sv.switchlist[i ^ 1] as i16;
            let w = if sw == tex_top {
                TOP
            } else if sw == tex_mid {
                MIDDLE
            } else if sw == tex_bot {
                BOTTOM
            } else {
                continue;
            };
            self.start_sound(org, sound);
            let sd = &mut self.level.sides[s];
            match w {
                TOP => sd.toptexture = other,
                MIDDLE => sd.midtexture = other,
                _ => sd.bottomtexture = other,
            }
            if use_again {
                self.start_button(line, w, sw, BUTTONTIME);
            }
            return;
        }
    }

    /// `P_UseSpecialLine`: called when a thing uses a special line. Only
    /// the front sides of lines are usable.
    pub fn use_special_line(&mut self, thing: usize, linenum: usize, side: i32) -> bool {
        let line = linenum;
        let special = self.level.lines[line].special;
        // Err...
        // Use the back sides of VERY SPECIAL lines...
        if side != 0 && special != 124 {
            return false;
        }
        // Switches that other things can activate.
        if self.mo(thing).player.is_none() {
            // never open secret doors
            if self.level.lines[line].flags & ML_SECRET != 0 {
                return false;
            }
            if !matches!(special, 1 | 32 | 33 | 34) {
                return false;
            }
        }
        let tag = self.level.lines[line].tag;
        let l = Some(line);
        // do something
        match special {
            // MANUALS
            1 | 26 | 27 | 28 | 31 | 32 | 33 | 34 | 117 | 118 => self.ev_vertical_door(line, thing),
            // SWITCHES
            7 => {
                if self.ev_build_stairs(tag, BUILD8) {
                    self.change_switch_texture(line, false);
                }
            }
            9 => {
                if self.ev_do_donut(tag) {
                    self.change_switch_texture(line, false);
                }
            }
            11 => {
                // Exit level
                self.change_switch_texture(line, false);
                self.exit_level();
            }
            14 => {
                if self.ev_do_plat(line, RAISE_AND_CHANGE, 32) {
                    self.change_switch_texture(line, false);
                }
            }
            15 => {
                if self.ev_do_plat(line, RAISE_AND_CHANGE, 24) {
                    self.change_switch_texture(line, false);
                }
            }
            18 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR_TO_NEAREST) {
                    self.change_switch_texture(line, false);
                }
            }
            20 => {
                if self.ev_do_plat(line, RAISE_TO_NEAREST_AND_CHANGE, 0) {
                    self.change_switch_texture(line, false);
                }
            }
            21 => {
                if self.ev_do_plat(line, DOWN_WAIT_UP_STAY, 0) {
                    self.change_switch_texture(line, false);
                }
            }
            23 => {
                if self.ev_do_floor(l, tag, LOWER_FLOOR_TO_LOWEST) {
                    self.change_switch_texture(line, false);
                }
            }
            29 => {
                if self.ev_do_door(tag, VLD_NORMAL) {
                    self.change_switch_texture(line, false);
                }
            }
            41 => {
                if self.ev_do_ceiling(tag, LOWER_TO_FLOOR) {
                    self.change_switch_texture(line, false);
                }
            }
            71 => {
                if self.ev_do_floor(l, tag, TURBO_LOWER) {
                    self.change_switch_texture(line, false);
                }
            }
            49 => {
                if self.ev_do_ceiling(tag, CRUSH_AND_RAISE) {
                    self.change_switch_texture(line, false);
                }
            }
            50 => {
                if self.ev_do_door(tag, VLD_CLOSE) {
                    self.change_switch_texture(line, false);
                }
            }
            51 => {
                // Secret EXIT
                self.change_switch_texture(line, false);
                self.secret_exit_level();
            }
            55 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR_CRUSH) {
                    self.change_switch_texture(line, false);
                }
            }
            101 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR) {
                    self.change_switch_texture(line, false);
                }
            }
            102 => {
                if self.ev_do_floor(l, tag, LOWER_FLOOR) {
                    self.change_switch_texture(line, false);
                }
            }
            103 => {
                if self.ev_do_door(tag, VLD_OPEN) {
                    self.change_switch_texture(line, false);
                }
            }
            111 => {
                if self.ev_do_door(tag, VLD_BLAZERAISE) {
                    self.change_switch_texture(line, false);
                }
            }
            112 => {
                if self.ev_do_door(tag, VLD_BLAZEOPEN) {
                    self.change_switch_texture(line, false);
                }
            }
            113 => {
                if self.ev_do_door(tag, VLD_BLAZECLOSE) {
                    self.change_switch_texture(line, false);
                }
            }
            122 => {
                if self.ev_do_plat(line, BLAZE_DWUS, 0) {
                    self.change_switch_texture(line, false);
                }
            }
            127 => {
                if self.ev_build_stairs(tag, TURBO16) {
                    self.change_switch_texture(line, false);
                }
            }
            131 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR_TURBO) {
                    self.change_switch_texture(line, false);
                }
            }
            133 | 135 | 137 => {
                // BlzOpenDoor BLUE / RED / YELLOW
                if self.ev_do_locked_door(line, VLD_BLAZEOPEN, thing) {
                    self.change_switch_texture(line, false);
                }
            }
            140 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR512) {
                    self.change_switch_texture(line, false);
                }
            }
            // BUTTONS
            42 => {
                if self.ev_do_door(tag, VLD_CLOSE) {
                    self.change_switch_texture(line, true);
                }
            }
            43 => {
                if self.ev_do_ceiling(tag, LOWER_TO_FLOOR) {
                    self.change_switch_texture(line, true);
                }
            }
            45 => {
                if self.ev_do_floor(l, tag, LOWER_FLOOR) {
                    self.change_switch_texture(line, true);
                }
            }
            60 => {
                if self.ev_do_floor(l, tag, LOWER_FLOOR_TO_LOWEST) {
                    self.change_switch_texture(line, true);
                }
            }
            61 => {
                if self.ev_do_door(tag, VLD_OPEN) {
                    self.change_switch_texture(line, true);
                }
            }
            62 => {
                if self.ev_do_plat(line, DOWN_WAIT_UP_STAY, 1) {
                    self.change_switch_texture(line, true);
                }
            }
            63 => {
                if self.ev_do_door(tag, VLD_NORMAL) {
                    self.change_switch_texture(line, true);
                }
            }
            64 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR) {
                    self.change_switch_texture(line, true);
                }
            }
            66 => {
                if self.ev_do_plat(line, RAISE_AND_CHANGE, 24) {
                    self.change_switch_texture(line, true);
                }
            }
            67 => {
                if self.ev_do_plat(line, RAISE_AND_CHANGE, 32) {
                    self.change_switch_texture(line, true);
                }
            }
            65 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR_CRUSH) {
                    self.change_switch_texture(line, true);
                }
            }
            68 => {
                if self.ev_do_plat(line, RAISE_TO_NEAREST_AND_CHANGE, 0) {
                    self.change_switch_texture(line, true);
                }
            }
            69 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR_TO_NEAREST) {
                    self.change_switch_texture(line, true);
                }
            }
            70 => {
                if self.ev_do_floor(l, tag, TURBO_LOWER) {
                    self.change_switch_texture(line, true);
                }
            }
            114 => {
                if self.ev_do_door(tag, VLD_BLAZERAISE) {
                    self.change_switch_texture(line, true);
                }
            }
            115 => {
                if self.ev_do_door(tag, VLD_BLAZEOPEN) {
                    self.change_switch_texture(line, true);
                }
            }
            116 => {
                if self.ev_do_door(tag, VLD_BLAZECLOSE) {
                    self.change_switch_texture(line, true);
                }
            }
            123 => {
                if self.ev_do_plat(line, BLAZE_DWUS, 0) {
                    self.change_switch_texture(line, true);
                }
            }
            132 => {
                if self.ev_do_floor(l, tag, RAISE_FLOOR_TURBO) {
                    self.change_switch_texture(line, true);
                }
            }
            99 | 134 | 136 => {
                // BlzOpenDoor BLUE / RED / YELLOW
                if self.ev_do_locked_door(line, VLD_BLAZEOPEN, thing) {
                    self.change_switch_texture(line, true);
                }
            }
            138 => {
                // Light Turn On
                self.ev_light_turn_on(tag, 255);
                self.change_switch_texture(line, true);
            }
            139 => {
                // Light Turn Off
                self.ev_light_turn_on(tag, 35);
                self.change_switch_texture(line, true);
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wad::Wad;

    #[test]
    fn switch_lists() {
        for (wadname, mode, n) in
            [("freedoom2.wad", GameMode::Commercial, 40), ("freedoom1.wad", GameMode::Retail, 29)]
        {
            let path = format!("{}/../../../ref/wads/{wadname}", env!("CARGO_MANIFEST_DIR"));
            let mut wad = Wad::new();
            assert!(wad.add_file(path.as_bytes()).unwrap());
            wad.generate_hash_table();
            let rd = RenderData::init(&mut wad).unwrap();
            let mut w = World::new(mode, GameVersion::Doom19);
            w.init_switch_list(&rd);
            assert!(w.unimplemented.is_none());
            assert_eq!(w.sv.numswitches, n);
            assert_eq!(w.sv.switchlist.len(), 2 * n as usize + 1);
            assert_eq!(w.sv.switchlist[0], rd.texture_num_for_name(b"SW1BRCOM").unwrap());
            assert_eq!(*w.sv.switchlist.last().unwrap(), -1);
        }
    }
}
