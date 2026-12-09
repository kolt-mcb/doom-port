//! Monster and thing actions: p_enemy.c.

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
use crate::floor::{LOWER_FLOOR_TO_LOWEST, RAISE_TO_TEXTURE};
use crate::info::{self, Action};
use crate::level::{MAPBLOCKSHIFT, MAXRADIUS};
use crate::maputl::aprox_distance;
use crate::pspr::MISSILERANGE;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANG270, ANG90, ANGLETOFINESHIFT};
use crate::world::*;

// dirtype_t
const DI_EAST: i32 = 0;
const DI_NORTH: i32 = 2;
const DI_WEST: i32 = 4;
const DI_SOUTH: i32 = 6;
const DI_SOUTHEAST: i32 = 7;
const DI_NODIR: i32 = 8;

/// `opposite[]`.
const OPPOSITE: [i32; 9] = [4, 5, 6, 7, 0, 1, 2, 3, DI_NODIR];
/// `diags[]`: NORTHWEST, NORTHEAST, SOUTHWEST, SOUTHEAST.
const DIAGS: [i32; 4] = [3, 1, 5, 7];

const XSPEED: [Fixed; 8] = [FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000, 0, 47000];
const YSPEED: [Fixed; 8] = [0, 47000, FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000];

const TRACEANGLE: u32 = 0xc000000;
const FATSPREAD: u32 = ANG90 / 8;
const SKULLSPEED: Fixed = 20 * FRACUNIT;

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
            Action::Chase => self.a_chase(id),
            Action::FaceTarget => self.a_face_target(id),
            Action::PosAttack => self.a_pos_attack(id),
            Action::SPosAttack => self.a_spos_attack(id),
            Action::CPosAttack => self.a_cpos_attack(id),
            Action::CPosRefire => self.a_refire_monster(id, 40),
            Action::SpidRefire => self.a_refire_monster(id, 10),
            Action::BspiAttack => {
                if let Some(t) = self.mo(id).target {
                    self.a_face_target(id);
                    // launch a missile
                    self.spawn_missile(id, Some(t), info::MT_ARACHPLAZ);
                }
            }
            Action::TroopAttack => self.a_melee_or_missile(id, sounds::SFX_CLAW, 8, 3, info::MT_TROOPSHOT),
            Action::SargAttack => {
                if let Some(t) = self.mo(id).target {
                    self.a_face_target(id);
                    if self.check_melee_range(id) {
                        let damage = ((self.rnd.p_random() % 10) + 1) * 4;
                        self.damage_mobj(t, Some(id), Some(id), damage);
                    }
                }
            }
            Action::HeadAttack => self.a_melee_or_missile(id, 0, 6, 10, info::MT_HEADSHOT),
            Action::CyberAttack => {
                if let Some(t) = self.mo(id).target {
                    self.a_face_target(id);
                    self.spawn_missile(id, Some(t), info::MT_ROCKET);
                }
            }
            Action::BruisAttack => self.a_bruis_attack(id),
            Action::SkelMissile => self.a_skel_missile(id),
            Action::Tracer => self.a_tracer(id),
            Action::SkelWhoosh => {
                if self.mo(id).target.is_some() {
                    self.a_face_target(id);
                    self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_SKESWG);
                }
            }
            Action::SkelFist => {
                if let Some(t) = self.mo(id).target {
                    self.a_face_target(id);
                    if self.check_melee_range(id) {
                        let damage = ((self.rnd.p_random() % 10) + 1) * 6;
                        self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_SKEPCH);
                        self.damage_mobj(t, Some(id), Some(id), damage);
                    }
                }
            }
            Action::VileChase => self.a_vile_chase(id),
            Action::VileStart => self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_VILATK),
            Action::VileTarget => self.a_vile_target(id),
            Action::VileAttack => self.a_vile_attack(id),
            Action::StartFire => {
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_FLAMST);
                self.a_fire(id);
            }
            Action::Fire => self.a_fire(id),
            Action::FireCrackle => {
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_FLAME);
                self.a_fire(id);
            }
            Action::FatRaise => {
                self.a_face_target(id);
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_MANATK);
            }
            Action::FatAttack1 => self.a_fat_attack(id, 1),
            Action::FatAttack2 => self.a_fat_attack(id, 2),
            Action::FatAttack3 => self.a_fat_attack(id, 3),
            Action::SkullAttack => self.a_skull_attack(id),
            Action::PainAttack => {
                if self.mo(id).target.is_some() {
                    self.a_face_target(id);
                    let a = self.mo(id).angle;
                    self.a_pain_shoot_skull(id, a);
                }
            }
            Action::PainDie => {
                self.mo_mut(id).flags &= !info::MF_SOLID; // A_Fall
                let a = self.mo(id).angle;
                self.a_pain_shoot_skull(id, a.wrapping_add(ANG90));
                self.a_pain_shoot_skull(id, a.wrapping_add(ANG180));
                self.a_pain_shoot_skull(id, a.wrapping_add(ANG270));
            }
            Action::KeenDie => self.a_keen_die(id),
            Action::Hoof => {
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_HOOF);
                self.a_chase(id);
            }
            Action::Metal => {
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_METAL);
                self.a_chase(id);
            }
            Action::BabyMetal => {
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_BSPWLK);
                self.a_chase(id);
            }
            Action::BrainAwake => self.a_brain_awake(),
            Action::BrainSpit => self.a_brain_spit(id),
            Action::SpawnSound => {
                self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_BOSCUB);
                self.a_spawn_fly(id);
            }
            Action::SpawnFly => self.a_spawn_fly(id),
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
            if self.gamemap == 7 {
                if ty == info::MT_FATSO {
                    self.ev_do_floor(None, 666, LOWER_FLOOR_TO_LOWEST);
                    return;
                }
                if ty == info::MT_BABY {
                    self.ev_do_floor(None, 667, RAISE_TO_TEXTURE);
                    return;
                }
            }
        } else {
            match self.gameepisode {
                1 => {
                    self.ev_do_floor(None, 666, LOWER_FLOOR_TO_LOWEST);
                    return;
                }
                4 if self.gamemap == 6 => {
                    self.ev_do_door(666, VLD_BLAZEOPEN);
                    return;
                }
                4 if self.gamemap == 8 => {
                    self.ev_do_floor(None, 666, LOWER_FLOOR_TO_LOWEST);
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

    // ------------------------------------------------------------ chasing

    /// `P_CheckMeleeRange`.
    fn check_melee_range(&mut self, actor: usize) -> bool {
        let Some(pl) = self.mo(actor).target else {
            return false;
        };
        let (a, p) = (self.mo(actor), self.mo(pl));
        let dist = aprox_distance(p.x.wrapping_sub(a.x), p.y.wrapping_sub(a.y));
        let prad = self.mobjinfo[p.type_ as usize].radius;
        if dist >= (MELEERANGE - 20 * FRACUNIT).wrapping_add(prad) {
            return false;
        }
        self.check_sight(actor, pl)
    }

    /// `P_CheckMissileRange`.
    fn check_missile_range(&mut self, actor: usize) -> bool {
        let t = self.mo(actor).target.expect("missile range without a target");
        if !self.check_sight(actor, t) {
            return false;
        }
        if self.mo(actor).flags & info::MF_JUSTHIT != 0 {
            // the target just hit the enemy,
            // so fight back!
            self.mo_mut(actor).flags &= !info::MF_JUSTHIT;
            return true;
        }
        if self.mo(actor).reactiontime != 0 {
            return false; // do not attack yet
        }
        let (a, tm) = (self.mo(actor), self.mo(t));
        let mut dist = aprox_distance(a.x.wrapping_sub(tm.x), a.y.wrapping_sub(tm.y)).wrapping_sub(64 * FRACUNIT);
        let ty = a.type_;
        if self.mobjinfo[ty as usize].meleestate == 0 {
            dist = dist.wrapping_sub(128 * FRACUNIT); // no melee attack, so fire more
        }
        dist >>= 16;
        if ty == info::MT_VILE && dist > 14 * 64 {
            return false; // too far away
        }
        if ty == info::MT_UNDEAD {
            if dist < 196 {
                return false; // close for fist attack
            }
            dist >>= 1;
        }
        if ty == info::MT_CYBORG || ty == info::MT_SPIDER || ty == info::MT_SKULL {
            dist >>= 1;
        }
        if dist > 200 {
            dist = 200;
        }
        if ty == info::MT_CYBORG && dist > 160 {
            dist = 160;
        }
        if self.rnd.p_random() < dist {
            return false;
        }
        true
    }

    /// `P_Move`: move in the current direction; false if the move is
    /// blocked.
    fn p_move(&mut self, actor: usize) -> bool {
        let dir = self.mo(actor).movedir;
        if dir == DI_NODIR {
            return false;
        }
        if dir as u32 >= 8 {
            self.missing("Weird actor->movedir!");
            return false;
        }
        let m = self.mo(actor);
        let speed = self.mobjinfo[m.type_ as usize].speed;
        let tryx = m.x.wrapping_add(speed.wrapping_mul(XSPEED[dir as usize]));
        let tryy = m.y.wrapping_add(speed.wrapping_mul(YSPEED[dir as usize]));
        if !self.try_move(actor, tryx, tryy) {
            // open any specials
            if self.mo(actor).flags & info::MF_FLOAT != 0 && self.mv.floatok {
                // must adjust height
                let fz = self.mv.tmfloorz;
                let m = self.mo_mut(actor);
                if m.z < fz {
                    m.z = m.z.wrapping_add(FLOATSPEED);
                } else {
                    m.z = m.z.wrapping_sub(FLOATSPEED);
                }
                m.flags |= info::MF_INFLOAT;
                return true;
            }
            if self.mv.spechit.is_empty() {
                return false;
            }
            self.mo_mut(actor).movedir = DI_NODIR;
            let mut good = false;
            while let Some(ld) = self.mv.spechit.pop() {
                // if the special is not a door
                // that can be opened,
                // return false
                if self.use_special_line(actor, ld, 0) {
                    good = true;
                }
            }
            return good;
        }
        let m = self.mo_mut(actor);
        m.flags &= !info::MF_INFLOAT;
        if m.flags & info::MF_FLOAT == 0 {
            m.z = m.floorz;
        }
        true
    }

    /// `P_TryWalk`.
    fn try_walk(&mut self, actor: usize) -> bool {
        if !self.p_move(actor) {
            return false;
        }
        let r = self.rnd.p_random() & 15;
        self.mo_mut(actor).movecount = r;
        true
    }

    /// `P_NewChaseDir`.
    fn new_chase_dir(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            self.missing("P_NewChaseDir: called with no target");
            return;
        };
        let olddir = self.mo(actor).movedir;
        let turnaround = OPPOSITE[olddir.clamp(0, 8) as usize];
        let (a, tm) = (self.mo(actor), self.mo(t));
        let deltax = tm.x.wrapping_sub(a.x);
        let deltay = tm.y.wrapping_sub(a.y);
        let mut d = [0, DI_NODIR, DI_NODIR];
        if deltax > 10 * FRACUNIT {
            d[1] = DI_EAST;
        } else if deltax < -10 * FRACUNIT {
            d[1] = DI_WEST;
        }
        if deltay < -10 * FRACUNIT {
            d[2] = DI_SOUTH;
        } else if deltay > 10 * FRACUNIT {
            d[2] = DI_NORTH;
        }
        // try direct route
        if d[1] != DI_NODIR && d[2] != DI_NODIR {
            let dir = DIAGS[((usize::from(deltay < 0)) << 1) + usize::from(deltax > 0)];
            self.mo_mut(actor).movedir = dir;
            if dir != turnaround && self.try_walk(actor) {
                return;
            }
        }
        // try other directions
        if self.rnd.p_random() > 200 || deltay.wrapping_abs() > deltax.wrapping_abs() {
            d.swap(1, 2);
        }
        if d[1] == turnaround {
            d[1] = DI_NODIR;
        }
        if d[2] == turnaround {
            d[2] = DI_NODIR;
        }
        if d[1] != DI_NODIR {
            self.mo_mut(actor).movedir = d[1];
            if self.try_walk(actor) {
                // either moved forward or attacked
                return;
            }
        }
        if d[2] != DI_NODIR {
            self.mo_mut(actor).movedir = d[2];
            if self.try_walk(actor) {
                return;
            }
        }
        // there is no direct path to the player,
        // so pick another direction.
        if olddir != DI_NODIR {
            self.mo_mut(actor).movedir = olddir;
            if self.try_walk(actor) {
                return;
            }
        }
        // randomly determine direction of search
        if self.rnd.p_random() & 1 != 0 {
            for tdir in DI_EAST..=DI_SOUTHEAST {
                if tdir != turnaround {
                    self.mo_mut(actor).movedir = tdir;
                    if self.try_walk(actor) {
                        return;
                    }
                }
            }
        } else {
            for tdir in (DI_EAST..=DI_SOUTHEAST).rev() {
                if tdir != turnaround {
                    self.mo_mut(actor).movedir = tdir;
                    if self.try_walk(actor) {
                        return;
                    }
                }
            }
        }
        if turnaround != DI_NODIR {
            self.mo_mut(actor).movedir = turnaround;
            if self.try_walk(actor) {
                return;
            }
        }
        self.mo_mut(actor).movedir = DI_NODIR; // can not move
    }

    /// `A_Chase`: the actor has a melee attack, so it tries to close as
    /// fast as possible.
    pub(crate) fn a_chase(&mut self, actor: usize) {
        {
            let m = self.mo_mut(actor);
            if m.reactiontime != 0 {
                m.reactiontime -= 1;
            }
        }
        // modify target threshold
        if self.mo(actor).threshold != 0 {
            let dead = match self.mo(actor).target {
                None => true,
                Some(t) => self.mo(t).health <= 0,
            };
            let m = self.mo_mut(actor);
            if dead {
                m.threshold = 0;
            } else {
                m.threshold -= 1;
            }
        }
        // turn towards movement direction if not there yet
        {
            let m = self.mo_mut(actor);
            if m.movedir < 8 {
                m.angle &= 7 << 29;
                let delta = m.angle.wrapping_sub((m.movedir as u32) << 29) as i32;
                if delta > 0 {
                    m.angle = m.angle.wrapping_sub(ANG90 / 2);
                } else if delta < 0 {
                    m.angle = m.angle.wrapping_add(ANG90 / 2);
                }
            }
        }
        let info = self.mobjinfo[self.mo(actor).type_ as usize];
        let shootable = match self.mo(actor).target {
            None => false,
            Some(t) => self.mo(t).flags & info::MF_SHOOTABLE != 0,
        };
        if !shootable {
            // look for a new target
            if self.look_for_players(actor, true) {
                return; // got a new target
            }
            self.set_mobj_state(actor, info.spawnstate);
            return;
        }
        // do not attack twice in a row
        if self.mo(actor).flags & info::MF_JUSTATTACKED != 0 {
            self.mo_mut(actor).flags &= !info::MF_JUSTATTACKED;
            if self.gameskill != SK_NIGHTMARE && !self.fastparm {
                self.new_chase_dir(actor);
            }
            return;
        }
        // check for melee attack
        if info.meleestate != 0 && self.check_melee_range(actor) {
            if info.attacksound != 0 {
                self.start_sound(SoundOrigin::Mobj(actor), info.attacksound);
            }
            self.set_mobj_state(actor, info.meleestate);
            return;
        }
        // check for missile attack
        if info.missilestate != 0
            && !(self.gameskill < SK_NIGHTMARE && !self.fastparm && self.mo(actor).movecount != 0)
            && self.check_missile_range(actor)
        {
            self.set_mobj_state(actor, info.missilestate);
            self.mo_mut(actor).flags |= info::MF_JUSTATTACKED;
            return;
        }
        // possibly choose another target
        if self.netgame && self.mo(actor).threshold == 0 {
            let t = self.mo(actor).target.expect("target");
            if !self.check_sight(actor, t) && self.look_for_players(actor, true) {
                return; // got a new target
            }
        }
        // chase towards player
        let mc = self.mo(actor).movecount - 1;
        self.mo_mut(actor).movecount = mc;
        if mc < 0 || !self.p_move(actor) {
            self.new_chase_dir(actor);
        }
        // make active sound
        if info.activesound != 0 && self.rnd.p_random() < 3 {
            self.start_sound(SoundOrigin::Mobj(actor), info.activesound);
        }
    }

    /// `A_FaceTarget`.
    pub(crate) fn a_face_target(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        let (tx, ty, tflags) = {
            let m = self.mo(t);
            (m.x, m.y, m.flags)
        };
        let m = self.mo_mut(actor);
        m.flags &= !info::MF_AMBUSH;
        m.angle = point_to_angle2(m.x, m.y, tx, ty);
        if tflags & info::MF_SHADOW != 0 {
            let r = self.p_sub_random();
            let m = self.mo_mut(actor);
            m.angle = m.angle.wrapping_add((r << 21) as u32);
        }
    }

    // ------------------------------------------------------------ attacks

    /// `A_PosAttack`.
    fn a_pos_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.a_face_target(actor);
        let mut angle = self.mo(actor).angle;
        let slope = self.aim_line_attack(actor, angle, MISSILERANGE);
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_PISTOL);
        let r = self.p_sub_random();
        angle = angle.wrapping_add((r << 20) as u32);
        let damage = ((self.rnd.p_random() % 5) + 1) * 3;
        self.line_attack(actor, angle, MISSILERANGE, slope, damage);
    }

    /// `A_SPosAttack`.
    fn a_spos_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_SHOTGN);
        self.a_face_target(actor);
        let bangle = self.mo(actor).angle;
        let slope = self.aim_line_attack(actor, bangle, MISSILERANGE);
        for _ in 0..3 {
            let r = self.p_sub_random();
            let angle = bangle.wrapping_add((r << 20) as u32);
            let damage = ((self.rnd.p_random() % 5) + 1) * 3;
            self.line_attack(actor, angle, MISSILERANGE, slope, damage);
        }
    }

    /// `A_CPosAttack`.
    fn a_cpos_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_SHOTGN);
        self.a_face_target(actor);
        let bangle = self.mo(actor).angle;
        let slope = self.aim_line_attack(actor, bangle, MISSILERANGE);
        let r = self.p_sub_random();
        let angle = bangle.wrapping_add((r << 20) as u32);
        let damage = ((self.rnd.p_random() % 5) + 1) * 3;
        self.line_attack(actor, angle, MISSILERANGE, slope, damage);
    }

    /// `A_CPosRefire` (chance 40) and `A_SpidRefire` (chance 10): keep
    /// firing unless the target got out of sight.
    fn a_refire_monster(&mut self, actor: usize, chance: i32) {
        self.a_face_target(actor);
        if self.rnd.p_random() < chance {
            return;
        }
        let stop = match self.mo(actor).target {
            None => true,
            Some(t) => self.mo(t).health <= 0 || !self.check_sight(actor, t),
        };
        if stop {
            let ss = self.mobjinfo[self.mo(actor).type_ as usize].seestate;
            self.set_mobj_state(actor, ss);
        }
    }

    /// `A_TroopAttack` and `A_HeadAttack`: a melee hit of
    /// `(P_Random()%modn+1)*mult` if in range, else a missile.
    fn a_melee_or_missile(&mut self, actor: usize, sound: i32, modn: i32, mult: i32, missile: i32) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if self.check_melee_range(actor) {
            if sound != 0 {
                self.start_sound(SoundOrigin::Mobj(actor), sound);
            }
            let damage = (self.rnd.p_random() % modn + 1) * mult;
            self.damage_mobj(t, Some(actor), Some(actor), damage);
            return;
        }
        // launch a missile
        self.spawn_missile(actor, Some(t), missile);
    }

    /// `A_BruisAttack`.
    fn a_bruis_attack(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        if self.check_melee_range(actor) {
            self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_CLAW);
            let damage = (self.rnd.p_random() % 8 + 1) * 10;
            self.damage_mobj(t, Some(actor), Some(actor), damage);
            return;
        }
        // launch a missile
        self.spawn_missile(actor, Some(t), info::MT_BRUISERSHOT);
    }

    /// `A_SkelMissile`.
    fn a_skel_missile(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.a_face_target(actor);
        let t = self.mo(actor).target;
        {
            let m = self.mo_mut(actor);
            m.z = m.z.wrapping_add(16 * FRACUNIT); // so missile spawns higher
        }
        let mo = self.spawn_missile(actor, t, info::MT_TRACER);
        {
            let m = self.mo_mut(actor);
            m.z = m.z.wrapping_sub(16 * FRACUNIT); // back to normal
        }
        let m = self.mo_mut(mo);
        m.x = m.x.wrapping_add(m.momx);
        m.y = m.y.wrapping_add(m.momy);
        m.tracer = t;
    }

    /// `A_Tracer`.
    fn a_tracer(&mut self, actor: usize) {
        if self.gametic & 3 != 0 {
            return;
        }
        // spawn a puff of smoke behind the rocket
        let (x, y, z, momx, momy) = {
            let m = self.mo(actor);
            (m.x, m.y, m.z, m.momx, m.momy)
        };
        self.spawn_puff(x, y, z);
        let th = self.spawn_mobj(x.wrapping_sub(momx), y.wrapping_sub(momy), z, info::MT_SMOKE);
        let r = self.rnd.p_random() & 3;
        {
            let m = self.mo_mut(th);
            m.momz = FRACUNIT;
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
        }
        // adjust direction
        let Some(dest) = self.mo(actor).tracer else {
            return;
        };
        let d = self.mo(dest).clone();
        if d.health <= 0 {
            return;
        }
        let speed = self.mobjinfo[self.mo(actor).type_ as usize].speed;
        let m = self.mo_mut(actor);
        // change angle
        let exact = point_to_angle2(m.x, m.y, d.x, d.y);
        if exact != m.angle {
            if exact.wrapping_sub(m.angle) > 0x8000_0000 {
                m.angle = m.angle.wrapping_sub(TRACEANGLE);
                if exact.wrapping_sub(m.angle) < 0x8000_0000 {
                    m.angle = exact;
                }
            } else {
                m.angle = m.angle.wrapping_add(TRACEANGLE);
                if exact.wrapping_sub(m.angle) > 0x8000_0000 {
                    m.angle = exact;
                }
            }
        }
        let fa = (m.angle >> ANGLETOFINESHIFT) as usize;
        m.momx = fixed_mul(speed, finecosine(fa));
        m.momy = fixed_mul(speed, finesine(fa));
        // change slope
        let mut dist = aprox_distance(d.x.wrapping_sub(m.x), d.y.wrapping_sub(m.y));
        dist = dist.wrapping_div(speed);
        if dist < 1 {
            dist = 1;
        }
        let slope = d.z.wrapping_add(40 * FRACUNIT).wrapping_sub(m.z).wrapping_div(dist);
        if slope < m.momz {
            m.momz = m.momz.wrapping_sub(FRACUNIT / 8);
        } else {
            m.momz = m.momz.wrapping_add(FRACUNIT / 8);
        }
    }

    // ------------------------------------------------------------ arch-vile

    /// `A_VileChase`: check for resurrecting a body.
    fn a_vile_chase(&mut self, actor: usize) {
        let dir = self.mo(actor).movedir;
        if dir != DI_NODIR {
            if dir as u32 >= 8 {
                self.missing("A_VileChase: weird movedir");
                return;
            }
            // check for corpses to raise
            let m = self.mo(actor).clone();
            let speed = self.mobjinfo[m.type_ as usize].speed;
            self.viletryx = m.x.wrapping_add(speed.wrapping_mul(XSPEED[dir as usize]));
            self.viletryy = m.y.wrapping_add(speed.wrapping_mul(YSPEED[dir as usize]));
            let (ox, oy) = (self.level.bmaporgx, self.level.bmaporgy);
            let xl = self.viletryx.wrapping_sub(ox).wrapping_sub(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            let xh = self.viletryx.wrapping_sub(ox).wrapping_add(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            let yl = self.viletryy.wrapping_sub(oy).wrapping_sub(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            let yh = self.viletryy.wrapping_sub(oy).wrapping_add(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            for bx in xl..=xh {
                for by in yl..=yh {
                    // Call PIT_VileCheck to check
                    // whether object is a corpse
                    // that canbe raised.
                    if !self.block_things_iterator(bx, by, pit_vile_check) {
                        // got one!
                        let corpse = self.corpsehit.expect("corpsehit set");
                        let temp = self.mo(actor).target;
                        self.mo_mut(actor).target = Some(corpse);
                        self.a_face_target(actor);
                        self.mo_mut(actor).target = temp;
                        self.set_mobj_state(actor, info::S_VILE_HEAL1);
                        self.start_sound(SoundOrigin::Mobj(corpse), sounds::SFX_SLOP);
                        let ci = self.mobjinfo[self.mo(corpse).type_ as usize];
                        self.set_mobj_state(corpse, ci.raisestate);
                        let c = self.mo_mut(corpse);
                        c.height <<= 2;
                        c.flags = ci.flags;
                        c.health = ci.spawnhealth;
                        c.target = None;
                        return;
                    }
                }
            }
        }
        // Return to normal attack.
        self.a_chase(actor);
    }

    /// `A_Fire`: keep fire in front of player unless out of sight.
    fn a_fire(&mut self, actor: usize) {
        let Some(dest) = self.mo(actor).tracer else {
            return;
        };
        let Some(target) = self.mo(actor).target else {
            self.missing("A_Fire: P_CheckSight with P_SubstNullMobj's dummy");
            return;
        };
        // don't move it if the vile lost sight
        if !self.check_sight(target, dest) {
            return;
        }
        let d = self.mo(dest).clone();
        let an = (d.angle >> ANGLETOFINESHIFT) as usize;
        self.unset_thing_position(actor);
        {
            let m = self.mo_mut(actor);
            m.x = d.x.wrapping_add(fixed_mul(24 * FRACUNIT, finecosine(an)));
            m.y = d.y.wrapping_add(fixed_mul(24 * FRACUNIT, finesine(an)));
            m.z = d.z;
        }
        self.set_thing_position(actor);
    }

    /// `A_VileTarget`: spawn the hellfire.
    fn a_vile_target(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.a_face_target(actor);
        let t = self.mo(actor).target.expect("target");
        let (tx, tz) = (self.mo(t).x, self.mo(t).z);
        let fog = self.spawn_mobj(tx, tx, tz, info::MT_FIRE);
        self.mo_mut(actor).tracer = Some(fog);
        {
            let f = self.mo_mut(fog);
            f.target = Some(actor);
            f.tracer = Some(t);
        }
        self.a_fire(fog);
    }

    /// `A_VileAttack`.
    fn a_vile_attack(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if !self.check_sight(actor, t) {
            return;
        }
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_BAREXP);
        self.damage_mobj(t, Some(actor), Some(actor), 20);
        let mass = self.mobjinfo[self.mo(t).type_ as usize].mass;
        self.mo_mut(t).momz = (1000 * FRACUNIT).wrapping_div(mass);
        let an = (self.mo(actor).angle >> ANGLETOFINESHIFT) as usize;
        let Some(fire) = self.mo(actor).tracer else {
            return;
        };
        // move the fire between the vile and the player
        let (tx, ty) = (self.mo(t).x, self.mo(t).y);
        {
            let f = self.mo_mut(fire);
            f.x = tx.wrapping_sub(fixed_mul(24 * FRACUNIT, finecosine(an)));
            f.y = ty.wrapping_sub(fixed_mul(24 * FRACUNIT, finesine(an)));
        }
        self.radius_attack(fire, Some(actor), 70);
    }

    // ------------------------------------------------------------ mancubus, skulls

    /// Turns missile `mo` by `delta` and sets its momentum along the new
    /// angle.
    fn turn_missile(&mut self, mo: usize, delta: u32) {
        let speed = self.mobjinfo[self.mo(mo).type_ as usize].speed;
        let m = self.mo_mut(mo);
        m.angle = m.angle.wrapping_add(delta);
        let an = (m.angle >> ANGLETOFINESHIFT) as usize;
        m.momx = fixed_mul(speed, finecosine(an));
        m.momy = fixed_mul(speed, finesine(an));
    }

    /// `A_FatAttack1`, `A_FatAttack2`, `A_FatAttack3`.
    fn a_fat_attack(&mut self, actor: usize, which: i32) {
        self.a_face_target(actor);
        match which {
            1 => {
                // Change direction  to ...
                let m = self.mo_mut(actor);
                m.angle = m.angle.wrapping_add(FATSPREAD);
                let target = m.target;
                self.spawn_missile(actor, target, info::MT_FATSHOT);
                let mo = self.spawn_missile(actor, target, info::MT_FATSHOT);
                self.turn_missile(mo, FATSPREAD);
            }
            2 => {
                // Now here choose opposite deviation.
                let m = self.mo_mut(actor);
                m.angle = m.angle.wrapping_sub(FATSPREAD);
                let target = m.target;
                self.spawn_missile(actor, target, info::MT_FATSHOT);
                let mo = self.spawn_missile(actor, target, info::MT_FATSHOT);
                self.turn_missile(mo, (FATSPREAD * 2).wrapping_neg());
            }
            _ => {
                let target = self.mo(actor).target;
                let mo = self.spawn_missile(actor, target, info::MT_FATSHOT);
                self.turn_missile(mo, (FATSPREAD / 2).wrapping_neg());
                let mo = self.spawn_missile(actor, target, info::MT_FATSHOT);
                self.turn_missile(mo, FATSPREAD / 2);
            }
        }
    }

    /// `A_SkullAttack`: fly at the player like a missile.
    fn a_skull_attack(&mut self, actor: usize) {
        let Some(dest) = self.mo(actor).target else {
            return;
        };
        self.mo_mut(actor).flags |= info::MF_SKULLFLY;
        let snd = self.mobjinfo[self.mo(actor).type_ as usize].attacksound;
        self.start_sound(SoundOrigin::Mobj(actor), snd);
        self.a_face_target(actor);
        let d = self.mo(dest).clone();
        let m = self.mo_mut(actor);
        let an = (m.angle >> ANGLETOFINESHIFT) as usize;
        m.momx = fixed_mul(SKULLSPEED, finecosine(an));
        m.momy = fixed_mul(SKULLSPEED, finesine(an));
        let mut dist = aprox_distance(d.x.wrapping_sub(m.x), d.y.wrapping_sub(m.y));
        dist /= SKULLSPEED;
        if dist < 1 {
            dist = 1;
        }
        m.momz = d.z.wrapping_add(d.height >> 1).wrapping_sub(m.z).wrapping_div(dist);
    }

    /// `A_PainShootSkull`: spawn a lost soul and launch it at the target.
    fn a_pain_shoot_skull(&mut self, actor: usize, angle: u32) {
        // count total number of skull currently on the level
        let count = self
            .thinkers
            .iter()
            .filter(|t| {
                !t.freed && !t.removed && matches!(&t.kind, ThinkerKind::Mobj(m) if m.type_ == info::MT_SKULL)
            })
            .count();
        // if there are allready 20 skulls on the level,
        // don't spit another one
        if count > 20 {
            return;
        }
        // okay, there's playe for another one
        let an = (angle >> ANGLETOFINESHIFT) as usize;
        let a = self.mo(actor).clone();
        let prestep = 4 * FRACUNIT
            + 3 * (self.mobjinfo[a.type_ as usize].radius + self.mobjinfo[info::MT_SKULL as usize].radius) / 2;
        let x = a.x.wrapping_add(fixed_mul(prestep, finecosine(an)));
        let y = a.y.wrapping_add(fixed_mul(prestep, finesine(an)));
        let z = a.z.wrapping_add(8 * FRACUNIT);
        let newmobj = self.spawn_mobj(x, y, z, info::MT_SKULL);
        // Check for movements.
        let (nx, ny) = (self.mo(newmobj).x, self.mo(newmobj).y);
        if !self.try_move(newmobj, nx, ny) {
            // kill it immediately
            self.damage_mobj(newmobj, Some(actor), Some(actor), 10000);
            return;
        }
        let t = self.mo(actor).target;
        self.mo_mut(newmobj).target = t;
        self.a_skull_attack(newmobj);
    }

    /// `A_KeenDie`: DOOM II special, map 32. Uses special tag 666.
    fn a_keen_die(&mut self, mo: usize) {
        self.mo_mut(mo).flags &= !info::MF_SOLID; // A_Fall
        let ty = self.mo(mo).type_;
        // scan the remaining thinkers
        // to see if all Keens are dead
        for (id, t) in self.thinkers.iter().enumerate() {
            if t.freed || t.removed {
                continue;
            }
            if let ThinkerKind::Mobj(m2) = &t.kind {
                if id != mo && m2.type_ == ty && m2.health > 0 {
                    // other Keen not dead
                    return;
                }
            }
        }
        self.ev_do_door(666, VLD_OPEN);
    }

    // ------------------------------------------------------------ boss brain

    /// `A_BrainAwake`: find all the target spots.
    fn a_brain_awake(&mut self) {
        self.braintargets.clear();
        self.braintargeton = 0;
        for (id, t) in self.thinkers.iter().enumerate() {
            if t.freed || t.removed {
                continue;
            }
            if let ThinkerKind::Mobj(m) = &t.kind {
                if m.type_ == info::MT_BOSSTARGET {
                    self.braintargets.push(id);
                }
            }
        }
        if self.braintargets.len() > 32 {
            self.missing("A_BrainAwake: more than 32 brain targets");
        }
        self.start_sound(SoundOrigin::None, sounds::SFX_BOSSIT);
    }

    /// `A_BrainSpit`.
    fn a_brain_spit(&mut self, mo: usize) {
        self.brain_easy ^= 1;
        if self.gameskill <= 1 && self.brain_easy == 0 {
            return;
        }
        if self.braintargets.is_empty() {
            self.missing("A_BrainSpit: no brain targets");
            return;
        }
        // shoot a cube at current target
        let targ = self.braintargets[self.braintargeton];
        self.braintargeton = (self.braintargeton + 1) % self.braintargets.len();
        // spawn brain missile
        let newmobj = self.spawn_missile(mo, Some(targ), info::MT_SPAWNSHOT);
        self.mo_mut(newmobj).target = Some(targ);
        let momy = self.mo(newmobj).momy;
        let tics = self.states[self.mo(newmobj).state as usize].tics;
        if momy == 0 || tics == 0 {
            self.missing("A_BrainSpit: division by zero");
            return;
        }
        let dy = self.mo(targ).y.wrapping_sub(self.mo(mo).y);
        self.mo_mut(newmobj).reactiontime = dy.wrapping_div(momy).wrapping_div(tics);
        self.start_sound(SoundOrigin::None, sounds::SFX_BOSPIT);
    }

    /// `A_SpawnFly`.
    fn a_spawn_fly(&mut self, mo: usize) {
        let rt = self.mo(mo).reactiontime - 1;
        self.mo_mut(mo).reactiontime = rt;
        if rt != 0 {
            return; // still flying
        }
        let (tx, ty, tz) = match self.mo(mo).target {
            Some(t) => {
                let m = self.mo(t);
                (m.x, m.y, m.z)
            }
            None => (0, 0, 0),
        };
        // First spawn teleport fog.
        let fog = self.spawn_mobj(tx, ty, tz, info::MT_SPAWNFIRE);
        self.start_sound(SoundOrigin::Mobj(fog), sounds::SFX_TELEPT);
        // Randomly select monster to spawn.
        let r = self.rnd.p_random();
        // Probability distribution (kind of :),
        // decreasing likelihood.
        let type_ = if r < 50 {
            info::MT_TROOP
        } else if r < 90 {
            info::MT_SERGEANT
        } else if r < 120 {
            info::MT_SHADOWS
        } else if r < 130 {
            info::MT_PAIN
        } else if r < 160 {
            info::MT_HEAD
        } else if r < 162 {
            info::MT_VILE
        } else if r < 172 {
            info::MT_UNDEAD
        } else if r < 192 {
            info::MT_BABY
        } else if r < 222 {
            info::MT_FATSO
        } else if r < 246 {
            info::MT_KNIGHT
        } else {
            info::MT_BRUISER
        };
        let newmobj = self.spawn_mobj(tx, ty, tz, type_);
        if self.look_for_players(newmobj, true) {
            let ss = self.mobjinfo[type_ as usize].seestate;
            self.set_mobj_state(newmobj, ss);
        }
        // telefrag anything in this spot
        let (nx, ny) = (self.mo(newmobj).x, self.mo(newmobj).y);
        self.teleport_move(newmobj, nx, ny);
        // remove self (i.e., cube).
        self.remove_mobj(mo);
    }
}

/// `PIT_VileCheck`: detect a corpse that could be raised.
fn pit_vile_check(w: &mut World, thing: usize) -> bool {
    let m = w.mo(thing).clone();
    if m.flags & info::MF_CORPSE == 0 {
        return true; // not a monster
    }
    if m.tics != -1 {
        return true; // not lying still yet
    }
    let ti = w.mobjinfo[m.type_ as usize];
    if ti.raisestate == info::S_NULL {
        return true; // monster doesn't have a raise state
    }
    let maxdist = ti.radius + w.mobjinfo[info::MT_VILE as usize].radius;
    if m.x.wrapping_sub(w.viletryx).wrapping_abs() > maxdist || m.y.wrapping_sub(w.viletryy).wrapping_abs() > maxdist {
        return true; // not actually touching
    }
    w.corpsehit = Some(thing);
    let (x, y) = (m.x, m.y);
    {
        let c = w.mo_mut(thing);
        c.momx = 0;
        c.momy = 0;
        c.height <<= 2;
    }
    let check = w.check_position(thing, x, y);
    w.mo_mut(thing).height >>= 2;
    if !check {
        return true; // doesn't fit here
    }
    false // got one, so stop checking
}
