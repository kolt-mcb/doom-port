//! Doors: p_doors.c.

use crate::fixed::FRACUNIT;
use crate::floor::{CRUSHED, PASTDEST};
use crate::sounds;
use crate::world::*;

const PD_BLUEO: &str = "You need a blue key to activate this object";
const PD_REDO: &str = "You need a red key to activate this object";
const PD_YELLOWO: &str = "You need a yellow key to activate this object";
const PD_BLUEK: &str = "You need a blue key to open this door";
const PD_REDK: &str = "You need a red key to open this door";
const PD_YELLOWK: &str = "You need a yellow key to open this door";

const IT_BLUECARD: usize = 0;
const IT_YELLOWCARD: usize = 1;
const IT_REDCARD: usize = 2;
const IT_BLUESKULL: usize = 3;
const IT_YELLOWSKULL: usize = 4;
const IT_REDSKULL: usize = 5;

impl World {
    /// `P_SpawnDoorCloseIn30`.
    pub(crate) fn spawn_door_close_in_30(&mut self, sec: usize) {
        let id = self.add_thinker(ThinkerKind::Door(Door {
            type_: VLD_NORMAL,
            sector: sec,
            topheight: 0,
            speed: VDOORSPEED,
            direction: 0,
            topwait: 0,
            topcountdown: 30 * TICRATE,
        }));
        let s = &mut self.level.sectors[sec];
        s.specialdata = Some(id);
        s.special = 0;
    }

    /// `P_SpawnDoorRaiseIn5Mins`.
    pub(crate) fn spawn_door_raise_in_5_mins(&mut self, sec: usize) {
        let topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
        let id = self.add_thinker(ThinkerKind::Door(Door {
            type_: VLD_RAISEIN5MINS,
            sector: sec,
            topheight,
            speed: VDOORSPEED,
            direction: 2,
            topwait: VDOORWAIT,
            topcountdown: 5 * 60 * TICRATE,
        }));
        let s = &mut self.level.sectors[sec];
        s.specialdata = Some(id);
        s.special = 0;
    }

    /// `T_VerticalDoor`.
    pub(crate) fn t_vertical_door(&mut self, id: usize) {
        let ThinkerKind::Door(mut d) = self.thinkers[id].kind else { return };
        let org = SoundOrigin::Sector(d.sector);
        match d.direction {
            0 => {
                // WAITING
                d.topcountdown = d.topcountdown.wrapping_sub(1);
                if d.topcountdown == 0 {
                    match d.type_ {
                        VLD_BLAZERAISE => {
                            d.direction = -1; // time to go back down
                            self.start_sound(org, sounds::SFX_BDCLS);
                        }
                        VLD_NORMAL => {
                            d.direction = -1; // time to go back down
                            self.start_sound(org, sounds::SFX_DORCLS);
                        }
                        VLD_CLOSE30THENOPEN => {
                            d.direction = 1;
                            self.start_sound(org, sounds::SFX_DOROPN);
                        }
                        _ => {}
                    }
                }
            }
            2 => {
                //  INITIAL WAIT
                d.topcountdown = d.topcountdown.wrapping_sub(1);
                if d.topcountdown == 0 && d.type_ == VLD_RAISEIN5MINS {
                    d.direction = 1;
                    d.type_ = VLD_NORMAL;
                    self.start_sound(org, sounds::SFX_DOROPN);
                }
            }
            -1 => {
                // DOWN
                let floor = self.level.sectors[d.sector].floorheight;
                let res = self.t_move_plane(d.sector, d.speed, floor, false, 1, d.direction);
                if res == PASTDEST {
                    match d.type_ {
                        VLD_BLAZERAISE | VLD_BLAZECLOSE => {
                            self.level.sectors[d.sector].specialdata = None;
                            self.remove_thinker(id); // unlink and free
                            self.start_sound(org, sounds::SFX_BDCLS);
                        }
                        VLD_NORMAL | VLD_CLOSE => {
                            self.level.sectors[d.sector].specialdata = None;
                            self.remove_thinker(id); // unlink and free
                        }
                        VLD_CLOSE30THENOPEN => {
                            d.direction = 0;
                            d.topcountdown = TICRATE * 30;
                        }
                        _ => {}
                    }
                } else if res == CRUSHED {
                    match d.type_ {
                        VLD_BLAZECLOSE | VLD_CLOSE => {} // DO NOT GO BACK UP!
                        _ => {
                            d.direction = 1;
                            self.start_sound(org, sounds::SFX_DOROPN);
                        }
                    }
                }
            }
            1 => {
                // UP
                let res = self.t_move_plane(d.sector, d.speed, d.topheight, false, 1, d.direction);
                if res == PASTDEST {
                    match d.type_ {
                        VLD_BLAZERAISE | VLD_NORMAL => {
                            d.direction = 0; // wait at top
                            d.topcountdown = d.topwait;
                        }
                        VLD_CLOSE30THENOPEN | VLD_BLAZEOPEN | VLD_OPEN => {
                            self.level.sectors[d.sector].specialdata = None;
                            self.remove_thinker(id); // unlink and free
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if let ThinkerKind::Door(slot) = &mut self.thinkers[id].kind {
            *slot = d;
        }
    }

    /// `EV_DoLockedDoor`.
    pub fn ev_do_locked_door(&mut self, line: usize, type_: i32, thing: usize) -> bool {
        let Some(p) = self.mo(thing).player else { return false };
        let cards = self.players[p].cards;
        let msg = match self.level.lines[line].special {
            99 | 133 if cards[IT_BLUECARD] == 0 && cards[IT_BLUESKULL] == 0 => Some(PD_BLUEO),
            134 | 135 if cards[IT_REDCARD] == 0 && cards[IT_REDSKULL] == 0 => Some(PD_REDO),
            136 | 137 if cards[IT_YELLOWCARD] == 0 && cards[IT_YELLOWSKULL] == 0 => Some(PD_YELLOWO),
            _ => None,
        };
        if let Some(m) = msg {
            self.players[p].message = Some(m.to_string());
            self.start_sound(SoundOrigin::None, sounds::SFX_OOF);
            return false;
        }
        let tag = self.level.lines[line].tag;
        self.ev_do_door(tag, type_)
    }

    /// `EV_DoDoor` for a line with tag `tag`.
    pub fn ev_do_door(&mut self, tag: i16, type_: i32) -> bool {
        let mut secnum = -1;
        let mut rtn = false;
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
            let mut d = Door { type_, sector: sec, topwait: VDOORWAIT, speed: VDOORSPEED, ..Door::default() };
            let id = self.add_thinker(ThinkerKind::Door(d));
            self.level.sectors[sec].specialdata = Some(id);
            let org = SoundOrigin::Sector(sec);
            let ceil = self.level.sectors[sec].ceilingheight;
            match type_ {
                VLD_BLAZECLOSE => {
                    d.topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
                    d.direction = -1;
                    d.speed = VDOORSPEED * 4;
                    self.start_sound(org, sounds::SFX_BDCLS);
                }
                VLD_CLOSE => {
                    d.topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
                    d.direction = -1;
                    self.start_sound(org, sounds::SFX_DORCLS);
                }
                VLD_CLOSE30THENOPEN => {
                    d.topheight = ceil;
                    d.direction = -1;
                    self.start_sound(org, sounds::SFX_DORCLS);
                }
                VLD_BLAZERAISE | VLD_BLAZEOPEN => {
                    d.direction = 1;
                    d.topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
                    d.speed = VDOORSPEED * 4;
                    if d.topheight != ceil {
                        self.start_sound(org, sounds::SFX_BDOPN);
                    }
                }
                VLD_NORMAL | VLD_OPEN => {
                    d.direction = 1;
                    d.topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
                    if d.topheight != ceil {
                        self.start_sound(org, sounds::SFX_DOROPN);
                    }
                }
                _ => {}
            }
            self.thinkers[id].kind = ThinkerKind::Door(d);
        }
        rtn
    }

    /// `EV_VerticalDoor`: a door used by `thing`.
    pub fn ev_vertical_door(&mut self, line: usize, thing: usize) {
        //	Check for locks
        let player = self.mo(thing).player;
        let special = self.level.lines[line].special;
        let locked = match special {
            26 | 32 => Some((IT_BLUECARD, IT_BLUESKULL, PD_BLUEK)),
            27 | 34 => Some((IT_YELLOWCARD, IT_YELLOWSKULL, PD_YELLOWK)),
            28 | 33 => Some((IT_REDCARD, IT_REDSKULL, PD_REDK)),
            _ => None,
        };
        if let Some((card, skull, msg)) = locked {
            let Some(p) = player else { return };
            if self.players[p].cards[card] == 0 && self.players[p].cards[skull] == 0 {
                self.players[p].message = Some(msg.to_string());
                self.start_sound(SoundOrigin::None, sounds::SFX_OOF);
                return;
            }
        }
        // if the sector has an active thinker, use it
        let Some(s) = self.line_side(line, 1) else { return };
        let sec = self.level.sides[s].sector;
        if let Some(sd) = self.level.sectors[sec].specialdata {
            if matches!(special, 1 | 26 | 27 | 28 | 117) {
                // ONLY FOR "RAISE" DOORS, NOT "OPEN"s
                if self.door_direction(sd) == -1 {
                    self.set_door_direction(sd, 1); // go back up
                } else {
                    if player.is_none() {
                        return; // JDC: bad guys never close doors
                    }
                    // When is a door not a door?
                    // In Vanilla, door->direction is set, even though
                    // "specialdata" might not actually point at a door.
                    if let ThinkerKind::Plat(p) = &mut self.thinkers[sd].kind {
                        if p.thinking {
                            // Erm, this is a plat, not a door.
                            p.wait = -1;
                        } else {
                            // a plat in stasis has no T_PlatRaise
                            // function: "try closing it anyway"
                            p.count = -1;
                        }
                    } else {
                        // a door: start going down immediately (anything
                        // else: "try closing it anyway")
                        self.set_door_direction(sd, -1);
                    }
                }
                return;
            }
        }
        // for proper sound
        let org = SoundOrigin::Sector(sec);
        match special {
            117 | 118 => self.start_sound(org, sounds::SFX_BDOPN), // BLAZING DOOR RAISE/OPEN
            _ => self.start_sound(org, sounds::SFX_DOROPN),        // NORMAL / LOCKED DOOR SOUND
        }
        // new door thinker
        let mut d = Door { sector: sec, direction: 1, speed: VDOORSPEED, topwait: VDOORWAIT, ..Door::default() };
        let id = self.add_thinker(ThinkerKind::Door(d));
        self.level.sectors[sec].specialdata = Some(id);
        match special {
            1 | 26 | 27 | 28 => d.type_ = VLD_NORMAL,
            31..=34 => {
                d.type_ = VLD_OPEN;
                self.level.lines[line].special = 0;
            }
            117 => {
                // blazing door raise
                d.type_ = VLD_BLAZERAISE;
                d.speed = VDOORSPEED * 4;
            }
            118 => {
                // blazing door open
                d.type_ = VLD_BLAZEOPEN;
                self.level.lines[line].special = 0;
                d.speed = VDOORSPEED * 4;
            }
            _ => {}
        }
        // find the top and bottom of the movement range
        d.topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
        self.thinkers[id].kind = ThinkerKind::Door(d);
    }

    /// `((vldoor_t *) specialdata)->direction` read from whatever thinker
    /// the sector's specialdata is: the int at that offset of the
    /// original's 64-bit structs (a plat's `count`, a ceiling's `speed`, a
    /// floor's `texture` with its padding).
    fn door_direction(&self, id: usize) -> i32 {
        match &self.thinkers[id].kind {
            ThinkerKind::Door(d) => d.direction,
            ThinkerKind::Plat(p) => p.count,
            ThinkerKind::Ceiling(c) => c.speed,
            ThinkerKind::Floor(f) => {
                if f.texture == -1 {
                    -1
                } else {
                    i32::from(f.texture as u16)
                }
            }
            _ => 0,
        }
    }

    /// Writes `((vldoor_t *) specialdata)->direction` (see
    /// `door_direction`).
    fn set_door_direction(&mut self, id: usize, v: i32) {
        match &mut self.thinkers[id].kind {
            ThinkerKind::Door(d) => d.direction = v,
            ThinkerKind::Plat(p) => p.count = v,
            ThinkerKind::Ceiling(c) => c.speed = v,
            ThinkerKind::Floor(f) => f.texture = v as i16,
            _ => {}
        }
    }
}
