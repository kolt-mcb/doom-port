//! Monster and thing actions: p_enemy.c.

use crate::angle::point_to_angle2;
use crate::fixed::{Fixed, FRACUNIT};
use crate::info::{self, Action};
use crate::maputl::aprox_distance;
use crate::sounds;
use crate::tables::{ANG270, ANG90};
use crate::world::*;

impl World {
    pub(crate) fn mobj_action(&mut self, action: Action, id: usize) {
        match action {
            Action::None => {}
            Action::Look => self.a_look(id),
            Action::Explode => {
                // A_Explode
                let t = self.mo(id).target;
                self.radius_attack(id, t, 128);
            }
            Action::Scream => self.a_scream(id),
            Action::XScream => self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_SLOP),
            Action::Pain => {
                let ps = self.mobjinfo[self.mo(id).type_ as usize].painsound;
                if ps != 0 {
                    self.start_sound(SoundOrigin::Mobj(id), ps);
                }
            }
            Action::Fall => {
                // actor is on ground, it can be walked over
                self.mo_mut(id).flags &= !info::MF_SOLID;
            }
            Action::PlayerScream => self.a_player_scream(id),
            Action::BFGSpray => self.a_bfg_spray(id),
            Action::BossDeath => self.a_boss_death(id),
            Action::BrainPain => self.start_sound(SoundOrigin::None, sounds::SFX_BOSPN),
            Action::BrainScream => self.a_brain_scream(id),
            Action::BrainExplode => self.a_brain_explode(id),
            Action::BrainDie => self.exit_level(),
            other => self.missing(&format!("mobj action {other:?}")),
        }
    }

    // ------------------------------------------------------------ enemies

    /// `P_LookForPlayers`.
    pub(crate) fn look_for_players(&mut self, actor: usize, allaround: bool) -> bool {
        let mut c = 0;
        let stop = (self.mo(actor).lastlook - 1) & 3;
        loop {
            let ll = self.mo(actor).lastlook;
            let advance = |w: &mut World| {
                let m = w.mo_mut(actor);
                m.lastlook = (m.lastlook + 1) & 3;
            };
            if !self.playeringame[ll as usize] {
                advance(self);
                continue;
            }
            let was = c;
            c += 1;
            if was == 2 || ll == stop {
                // done looking
                return false;
            }
            let player = &self.players[ll as usize];
            if player.health <= 0 {
                advance(self);
                continue; // dead
            }
            let pmo = player.mo.expect("player in game has a mobj");
            if !self.check_sight(actor, pmo) {
                advance(self);
                continue; // out of sight
            }
            if !allaround {
                let (a, p) = (self.mo(actor), self.mo(pmo));
                let an = point_to_angle2(a.x, a.y, p.x, p.y).wrapping_sub(a.angle);
                if an > ANG90 && an < ANG270 {
                    let dist = aprox_distance(p.x.wrapping_sub(a.x), p.y.wrapping_sub(a.y));
                    // if real close, react anyway
                    if dist > MELEERANGE {
                        advance(self);
                        continue; // behind back
                    }
                }
            }
            self.mo_mut(actor).target = Some(pmo);
            return true;
        }
    }

    /// `A_Look`.
    pub(crate) fn a_look(&mut self, actor: usize) {
        self.mo_mut(actor).threshold = 0; // any shot will wake up
        let sec = self.level.subsectors[self.mo(actor).subsector].sector;
        let targ = self.level.sectors[sec].soundtarget;
        let mut see = false;
        if let Some(t) = targ {
            if self.is_mobj(t) && self.mo(t).flags & info::MF_SHOOTABLE != 0 {
                self.mo_mut(actor).target = Some(t);
                if self.mo(actor).flags & info::MF_AMBUSH != 0 {
                    if self.check_sight(actor, t) {
                        see = true;
                    }
                } else {
                    see = true;
                }
            }
        }
        if !see && !self.look_for_players(actor, false) {
            return;
        }
        // go into chase state
        let info = self.mobjinfo[self.mo(actor).type_ as usize];
        if info.seesound != 0 {
            let sound = match info.seesound {
                sounds::SFX_POSIT1 | sounds::SFX_POSIT2 | sounds::SFX_POSIT3 => {
                    sounds::SFX_POSIT1 + self.rnd.p_random() % 3
                }
                sounds::SFX_BGSIT1 | sounds::SFX_BGSIT2 => sounds::SFX_BGSIT1 + self.rnd.p_random() % 2,
                s => s,
            };
            let t = self.mo(actor).type_;
            if t == info::MT_SPIDER || t == info::MT_CYBORG {
                // full volume
                self.start_sound(SoundOrigin::None, sound);
            } else {
                self.start_sound(SoundOrigin::Mobj(actor), sound);
            }
        }
        self.set_mobj_state(actor, info.seestate);
    }

    // ------------------------------------------------------------ noise

    /// `P_RecursiveSound`: wake up all monsters in this sector and the
    /// sectors sound can reach from it.
    fn recursive_sound(&mut self, sec: usize, soundblocks: i32, soundtarget: Option<usize>) {
        const ML_SOUNDBLOCK: i16 = 64;
        {
            let s = &self.level.sectors[sec];
            if s.validcount == self.validcount && s.soundtraversed <= soundblocks + 1 {
                return; // already flooded
            }
        }
        let vc = self.validcount;
        {
            let s = &mut self.level.sectors[sec];
            s.validcount = vc;
            s.soundtraversed = soundblocks + 1;
            s.soundtarget = soundtarget;
        }
        let n = self.level.sectors[sec].lines.len();
        for i in 0..n {
            let check = self.level.sectors[sec].lines[i];
            let line = &self.level.lines[check];
            if line.flags & crate::level::ML_TWOSIDED == 0 {
                continue;
            }
            // P_LineOpening
            if line.sidenum[1] == -1 {
                continue; // single sided line: openrange 0
            }
            let s0 = self.level.sides[line.sidenum[0] as u16 as usize].sector;
            let s1 = self.level.sides[line.sidenum[1] as u16 as usize].sector;
            {
                let front = line.frontsector.expect("line has a front sector");
                let back = line.backsector.expect("two-sided line has a back sector");
                let (f, b) = (&self.level.sectors[front], &self.level.sectors[back]);
                let opentop = f.ceilingheight.min(b.ceilingheight);
                let openbottom = f.floorheight.max(b.floorheight);
                if opentop.wrapping_sub(openbottom) <= 0 {
                    continue; // closed door
                }
            }
            let other = if s0 == sec { s1 } else { s0 };
            if line.flags & ML_SOUNDBLOCK != 0 {
                if soundblocks == 0 {
                    self.recursive_sound(other, 1, soundtarget);
                }
            } else {
                self.recursive_sound(other, soundblocks, soundtarget);
            }
        }
    }

    /// `P_NoiseAlert`: if a monster yells at a player, it will alert other
    /// monsters to the player.
    pub fn noise_alert(&mut self, target: usize, emmiter: usize) {
        self.validcount = self.validcount.wrapping_add(1);
        let sec = self.level.subsectors[self.mo(emmiter).subsector].sector;
        self.recursive_sound(sec, 0, Some(target));
    }

    // ------------------------------------------------------------ deaths

    /// `A_Scream`.
    fn a_scream(&mut self, actor: usize) {
        let ty = self.mo(actor).type_;
        let sound = match self.mobjinfo[ty as usize].deathsound {
            0 => return,
            sounds::SFX_PODTH1 | sounds::SFX_PODTH2 | sounds::SFX_PODTH3 => {
                sounds::SFX_PODTH1 + self.rnd.p_random() % 3
            }
            sounds::SFX_BGDTH1 | sounds::SFX_BGDTH2 => sounds::SFX_BGDTH1 + self.rnd.p_random() % 2,
            s => s,
        };
        // Check for bosses.
        if ty == info::MT_SPIDER || ty == info::MT_CYBORG {
            // full volume
            self.start_sound(SoundOrigin::None, sound);
        } else {
            self.start_sound(SoundOrigin::Mobj(actor), sound);
        }
    }

    /// `A_PlayerScream`.
    fn a_player_scream(&mut self, mo: usize) {
        // Default death sound.
        let mut sound = sounds::SFX_PLDETH;
        if self.gamemode == GameMode::Commercial && self.mo(mo).health < -50 {
            // IF THE PLAYER DIES
            // LESS THAN -50% WITHOUT GIBBING
            sound = sounds::SFX_PDIEHI;
        }
        self.start_sound(SoundOrigin::Mobj(mo), sound);
    }

    /// `CheckBossEnd`.
    fn check_boss_end(&self, motype: i32) -> bool {
        if self.gameversion < GameVersion::Ultimate {
            if self.gamemap != 8 {
                return false;
            }
            // Baron death on later episodes is nothing special.
            if motype == info::MT_BRUISER && self.gameepisode != 1 {
                return false;
            }
            true
        } else {
            match self.gameepisode {
                1 => self.gamemap == 8 && motype == info::MT_BRUISER,
                2 => self.gamemap == 8 && motype == info::MT_CYBORG,
                3 => self.gamemap == 8 && motype == info::MT_SPIDER,
                4 => (self.gamemap == 6 && motype == info::MT_CYBORG) || (self.gamemap == 8 && motype == info::MT_SPIDER),
                _ => self.gamemap == 8,
            }
        }
    }

    /// `A_BossDeath`: possibly trigger special effects if on first boss
    /// level.
    fn a_boss_death(&mut self, mo: usize) {
        let ty = self.mo(mo).type_;
        if self.gamemode == GameMode::Commercial {
            if self.gamemap != 7 {
                return;
            }
            if ty != info::MT_FATSO && ty != info::MT_BABY {
                return;
            }
        } else if !self.check_boss_end(ty) {
            return;
        }
        // make sure there is a player alive for victory
        if !(0..MAXPLAYERS).any(|i| self.playeringame[i] && self.players[i].health > 0) {
            return; // no one left alive, so do not end game
        }
        // scan the remaining thinkers to see
        // if all bosses are dead
        for (id, t) in self.thinkers.iter().enumerate() {
            if t.freed || t.removed {
                continue;
            }
            if let ThinkerKind::Mobj(m2) = &t.kind {
                if id != mo && m2.type_ == ty && m2.health > 0 {
                    // other boss not dead
                    return;
                }
            }
        }
        // victory!
        if self.gamemode == GameMode::Commercial {
            if self.gamemap == 7 && (ty == info::MT_FATSO || ty == info::MT_BABY) {
                self.missing("A_BossDeath: EV_DoFloor");
                return;
            }
        } else {
            match self.gameepisode {
                1 => {
                    self.missing("A_BossDeath: EV_DoFloor");
                    return;
                }
                4 if self.gamemap == 6 || self.gamemap == 8 => {
                    self.missing("A_BossDeath: EV_DoDoor/EV_DoFloor");
                    return;
                }
                _ => {}
            }
        }
        self.exit_level();
    }

    /// `A_BrainScream`.
    fn a_brain_scream(&mut self, mo: usize) {
        let (mx, my) = (self.mo(mo).x, self.mo(mo).y);
        let mut x = mx.wrapping_sub(196 * FRACUNIT);
        while x < mx.wrapping_add(320 * FRACUNIT) {
            let y = my.wrapping_sub(320 * FRACUNIT);
            let z = 128i32.wrapping_add(self.rnd.p_random().wrapping_mul(2).wrapping_mul(FRACUNIT));
            self.brain_rocket(x, y, z);
            x = x.wrapping_add(FRACUNIT * 8);
        }
        self.start_sound(SoundOrigin::None, sounds::SFX_BOSDTH);
    }

    /// `A_BrainExplode`.
    fn a_brain_explode(&mut self, mo: usize) {
        let d = self.p_sub_random();
        let x = self.mo(mo).x.wrapping_add(d.wrapping_mul(2048));
        let y = self.mo(mo).y;
        let z = 128i32.wrapping_add(self.rnd.p_random().wrapping_mul(2).wrapping_mul(FRACUNIT));
        self.brain_rocket(x, y, z);
    }

    /// The exploding rocket `A_BrainScream` and `A_BrainExplode` spawn.
    fn brain_rocket(&mut self, x: Fixed, y: Fixed, z: Fixed) {
        let th = self.spawn_mobj(x, y, z, info::MT_ROCKET);
        let r = self.rnd.p_random();
        self.mo_mut(th).momz = r.wrapping_mul(512);
        self.set_mobj_state(th, info::S_BRAINEXPLODE1);
        let r = self.rnd.p_random() & 7;
        let t = self.mo_mut(th);
        t.tics -= r;
        if t.tics < 1 {
            t.tics = 1;
        }
    }
}
