//! Monster and thing actions: p_enemy.c.

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
use crate::map::MISSILERANGE;
use crate::info::{self, Action};
use crate::maputl::aprox_distance;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG270, ANG90, ANGLETOFINESHIFT};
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
            Action::Chase => self.a_chase(id),
            Action::FaceTarget => self.a_face_target(id),
            Action::PosAttack => self.a_pos_attack(id),
            Action::SPosAttack => self.a_spos_attack(id),
            Action::CPosAttack => self.a_cpos_attack(id),
            Action::CPosRefire => self.a_cpos_refire(id),
            Action::SpidRefire => self.a_spid_refire(id),
            Action::BspiAttack => self.a_bspi_attack(id),
            Action::TroopAttack => self.a_troop_attack(id),
            Action::SargAttack => self.a_sarg_attack(id),
            Action::HeadAttack => self.a_head_attack(id),
            Action::CyberAttack => self.a_cyber_attack(id),
            Action::BruisAttack => self.a_bruis_attack(id),
            Action::SkullAttack => self.a_skull_attack(id),
            Action::Hoof => self.a_hoof(id),
            Action::Metal => self.a_metal(id),
            Action::BabyMetal => self.a_baby_metal(id),
            Action::KeenDie => self.a_keen_die(id),
            Action::SkelMissile => self.a_skel_missile(id),
            Action::Tracer => self.a_tracer(id),
            Action::SkelWhoosh => self.a_skel_whoosh(id),
            Action::SkelFist => self.a_skel_fist(id),
            Action::VileChase => self.a_vile_chase(id),
            Action::VileStart => self.a_vile_start(id),
            Action::VileTarget => self.a_vile_target(id),
            Action::VileAttack => self.a_vile_attack(id),
            Action::StartFire => self.a_start_fire(id),
            Action::FireCrackle => self.a_fire_crackle(id),
            Action::Fire => self.a_fire(id),
            Action::FatRaise => self.a_fat_raise(id),
            Action::FatAttack1 => self.a_fat_attack1(id),
            Action::FatAttack2 => self.a_fat_attack2(id),
            Action::FatAttack3 => self.a_fat_attack3(id),
            Action::PainAttack => self.a_pain_attack(id),
            Action::PainDie => self.a_pain_die(id),
            Action::BrainAwake => self.a_brain_awake(id),
            Action::BrainSpit => self.a_brain_spit(id),
            Action::SpawnSound => self.a_spawn_sound(id),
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

    // ------------------------------------------------------------ AI
    /// `P_CheckMeleeRange`.
    pub(crate) fn check_melee_range(&mut self, actor: usize) -> bool {
        let Some(pl) = self.mo(actor).target else {
            return false;
        };
        let (a, p) = (self.mo(actor), self.mo(pl));
        let dist = aprox_distance(p.x.wrapping_sub(a.x), p.y.wrapping_sub(a.y));
        let radius = self.mobjinfo[p.type_ as usize].radius;
        if dist >= (MELEERANGE - 20 * FRACUNIT).wrapping_add(radius) {
            return false;
        }
        self.check_sight(actor, pl)
    }

    /// `P_CheckMissileRange`.
    fn check_missile_range(&mut self, actor: usize) -> bool {
        let target = self.mo(actor).target.expect("missile range without a target");
        if !self.check_sight(actor, target) {
            return false;
        }
        if self.mo(actor).flags & info::MF_JUSTHIT != 0 {
            // the target just hit the enemy, so fight back!
            self.mo_mut(actor).flags &= !info::MF_JUSTHIT;
            return true;
        }
        if self.mo(actor).reactiontime != 0 {
            return false; // do not attack yet
        }
        let (a, t) = (self.mo(actor), self.mo(target));
        let mut dist = aprox_distance(a.x.wrapping_sub(t.x), a.y.wrapping_sub(t.y)).wrapping_sub(64 * FRACUNIT);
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
        self.rnd.p_random() >= dist
    }

    /// `P_Move`: move in the current direction; false if the move is
    /// blocked.
    fn p_move(&mut self, actor: usize) -> bool {
        const XSPEED: [Fixed; 8] = [FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000, 0, 47000];
        const YSPEED: [Fixed; 8] = [0, 47000, FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000];
        let md = self.mo(actor).movedir;
        if md == DI_NODIR {
            return false;
        }
        if !(0..8).contains(&md) {
            self.missing("Weird actor->movedir!");
            return false;
        }
        let a = self.mo(actor);
        let speed = self.mobjinfo[a.type_ as usize].speed;
        let tryx = a.x.wrapping_add(speed.wrapping_mul(XSPEED[md as usize]));
        let tryy = a.y.wrapping_add(speed.wrapping_mul(YSPEED[md as usize]));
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
                // if the special is not a door that can be opened,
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
        const OPPOSITE: [i32; 9] = [
            DI_WEST, DI_SOUTHWEST, DI_SOUTH, DI_SOUTHEAST, DI_EAST, DI_NORTHEAST, DI_NORTH, DI_NORTHWEST, DI_NODIR,
        ];
        const DIAGS: [i32; 4] = [DI_NORTHWEST, DI_NORTHEAST, DI_SOUTHWEST, DI_SOUTHEAST];
        let Some(target) = self.mo(actor).target else {
            self.missing("P_NewChaseDir: called with no target");
            return;
        };
        let olddir = self.mo(actor).movedir;
        let turnaround = OPPOSITE[olddir as usize];
        let (a, t) = (self.mo(actor), self.mo(target));
        let deltax = t.x.wrapping_sub(a.x);
        let deltay = t.y.wrapping_sub(a.y);
        let mut d = [0i32; 3];
        d[1] = if deltax > 10 * FRACUNIT {
            DI_EAST
        } else if deltax < -10 * FRACUNIT {
            DI_WEST
        } else {
            DI_NODIR
        };
        d[2] = if deltay < -10 * FRACUNIT {
            DI_SOUTH
        } else if deltay > 10 * FRACUNIT {
            DI_NORTH
        } else {
            DI_NODIR
        };
        // try direct route
        if d[1] != DI_NODIR && d[2] != DI_NODIR {
            let md = DIAGS[(((deltay < 0) as usize) << 1) + (deltax > 0) as usize];
            self.mo_mut(actor).movedir = md;
            if md != turnaround && self.try_walk(actor) {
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
                return; // either moved forward or attacked
            }
        }
        if d[2] != DI_NODIR {
            self.mo_mut(actor).movedir = d[2];
            if self.try_walk(actor) {
                return;
            }
        }
        // there is no direct path to the player, so pick another direction.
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

    /// `A_Chase`: actor has a melee attack, so it tries to close as fast as
    /// possible.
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
        let target = match self.mo(actor).target {
            Some(t) if self.mo(t).flags & info::MF_SHOOTABLE != 0 => t,
            _ => {
                // look for a new target
                if self.look_for_players(actor, true) {
                    return; // got a new target
                }
                self.set_mobj_state(actor, info.spawnstate);
                return;
            }
        };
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
        // nomissile: possibly choose another target
        if self.netgame
            && self.mo(actor).threshold == 0
            && !self.check_sight(actor, target)
            && self.look_for_players(actor, true)
        {
            return; // got a new target
        }
        // chase towards player
        self.mo_mut(actor).movecount -= 1;
        if self.mo(actor).movecount < 0 || !self.p_move(actor) {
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
        self.mo_mut(actor).flags &= !info::MF_AMBUSH;
        let (a, tm) = (self.mo(actor), self.mo(t));
        let ang = point_to_angle2(a.x, a.y, tm.x, tm.y);
        let shadow = tm.flags & info::MF_SHADOW != 0;
        self.mo_mut(actor).angle = ang;
        if shadow {
            let r = self.rnd.p_random() - self.rnd.p_random();
            let m = self.mo_mut(actor);
            m.angle = m.angle.wrapping_add((r << 21) as u32);
        }
    }

    /// One hitscan bullet of a monster: spread `(P_Random()-P_Random())<<20`
    /// and `((P_Random()%5)+1)*3` damage.
    fn monster_bullet(&mut self, actor: usize, bangle: u32, slope: Fixed) {
        let r = self.rnd.p_random() - self.rnd.p_random();
        let angle = bangle.wrapping_add((r << 20) as u32);
        let damage = ((self.rnd.p_random() % 5) + 1) * 3;
        self.line_attack(actor, angle, MISSILERANGE, slope, damage);
    }

    /// `A_PosAttack`.
    pub(crate) fn a_pos_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.a_face_target(actor);
        let angle = self.mo(actor).angle;
        let slope = self.aim_line_attack(actor, angle, MISSILERANGE);
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_PISTOL);
        self.monster_bullet(actor, angle, slope);
    }

    /// `A_SPosAttack`.
    pub(crate) fn a_spos_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_SHOTGN);
        self.a_face_target(actor);
        let bangle = self.mo(actor).angle;
        let slope = self.aim_line_attack(actor, bangle, MISSILERANGE);
        for _ in 0..3 {
            self.monster_bullet(actor, bangle, slope);
        }
    }

    /// `A_CPosAttack`.
    pub(crate) fn a_cpos_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_SHOTGN);
        self.a_face_target(actor);
        let bangle = self.mo(actor).angle;
        let slope = self.aim_line_attack(actor, bangle, MISSILERANGE);
        self.monster_bullet(actor, bangle, slope);
    }

    /// `A_CPosRefire` / `A_SpidRefire`: keep firing unless the target got
    /// out of sight.
    fn refire(&mut self, actor: usize, chance: i32) {
        self.a_face_target(actor);
        if self.rnd.p_random() < chance {
            return;
        }
        let lost = match self.mo(actor).target {
            None => true,
            Some(t) => self.mo(t).health <= 0 || !self.check_sight(actor, t),
        };
        if lost {
            let s = self.mobjinfo[self.mo(actor).type_ as usize].seestate;
            self.set_mobj_state(actor, s);
        }
    }

    /// `A_CPosRefire`.
    pub(crate) fn a_cpos_refire(&mut self, actor: usize) {
        self.refire(actor, 40);
    }

    /// `A_SpidRefire`.
    pub(crate) fn a_spid_refire(&mut self, actor: usize) {
        self.refire(actor, 10);
    }

    /// Faces the target and launches a missile of `type_` at it.
    fn face_and_shoot(&mut self, actor: usize, type_: i32) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        self.spawn_missile(actor, t, type_);
    }

    /// `A_BspiAttack`.
    pub(crate) fn a_bspi_attack(&mut self, actor: usize) {
        self.face_and_shoot(actor, info::MT_ARACHPLAZ);
    }

    /// `A_TroopAttack`.
    pub(crate) fn a_troop_attack(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if self.check_melee_range(actor) {
            self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_CLAW);
            let damage = (self.rnd.p_random() % 8 + 1) * 3;
            self.damage_mobj(t, Some(actor), Some(actor), damage);
            return;
        }
        // launch a missile
        self.spawn_missile(actor, t, info::MT_TROOPSHOT);
    }

    /// `A_SargAttack`.
    pub(crate) fn a_sarg_attack(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if self.check_melee_range(actor) {
            let damage = ((self.rnd.p_random() % 10) + 1) * 4;
            self.damage_mobj(t, Some(actor), Some(actor), damage);
        }
    }

    /// `A_HeadAttack`.
    pub(crate) fn a_head_attack(&mut self, actor: usize) {
        let Some(t) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if self.check_melee_range(actor) {
            let damage = (self.rnd.p_random() % 6 + 1) * 10;
            self.damage_mobj(t, Some(actor), Some(actor), damage);
            return;
        }
        // launch a missile
        self.spawn_missile(actor, t, info::MT_HEADSHOT);
    }

    /// `A_CyberAttack`.
    pub(crate) fn a_cyber_attack(&mut self, actor: usize) {
        self.face_and_shoot(actor, info::MT_ROCKET);
    }

    /// `A_BruisAttack`.
    pub(crate) fn a_bruis_attack(&mut self, actor: usize) {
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
        self.spawn_missile(actor, t, info::MT_BRUISERSHOT);
    }

    /// `A_SkullAttack`: fly at the player like a missile.
    pub(crate) fn a_skull_attack(&mut self, actor: usize) {
        const SKULLSPEED: Fixed = 20 * FRACUNIT;
        let Some(dest) = self.mo(actor).target else {
            return;
        };
        self.mo_mut(actor).flags |= info::MF_SKULLFLY;
        let snd = self.mobjinfo[self.mo(actor).type_ as usize].attacksound;
        self.start_sound(SoundOrigin::Mobj(actor), snd);
        self.a_face_target(actor);
        let an = (self.mo(actor).angle >> ANGLETOFINESHIFT) as usize;
        let (dx, dy, dz, dh) = {
            let d = self.mo(dest);
            (d.x, d.y, d.z, d.height)
        };
        let m = self.mo_mut(actor);
        m.momx = fixed_mul(SKULLSPEED, finecosine(an));
        m.momy = fixed_mul(SKULLSPEED, finesine(an));
        let mut dist = aprox_distance(dx.wrapping_sub(m.x), dy.wrapping_sub(m.y));
        dist /= SKULLSPEED;
        if dist < 1 {
            dist = 1;
        }
        m.momz = dz.wrapping_add(dh >> 1).wrapping_sub(m.z) / dist;
    }

    /// `A_Hoof`.
    pub(crate) fn a_hoof(&mut self, actor: usize) {
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_HOOF);
        self.a_chase(actor);
    }

    /// `A_Metal`.
    pub(crate) fn a_metal(&mut self, actor: usize) {
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_METAL);
        self.a_chase(actor);
    }

    /// `A_BabyMetal`.
    pub(crate) fn a_baby_metal(&mut self, actor: usize) {
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_BSPWLK);
        self.a_chase(actor);
    }

    /// `A_KeenDie`: DOOM II special, map 32. Uses special tag 666.
    pub(crate) fn a_keen_die(&mut self, mo: usize) {
        // A_Fall
        self.mo_mut(mo).flags &= !info::MF_SOLID;
        // scan the remaining thinkers to see if all Keens are dead
        let ty = self.mo(mo).type_;
        for (id, t) in self.thinkers.iter().enumerate() {
            if t.freed || t.removed {
                continue;
            }
            if let ThinkerKind::Mobj(m2) = &t.kind {
                if id != mo && m2.type_ == ty && m2.health > 0 {
                    return; // other Keen not dead
                }
            }
        }
        self.ev_do_door(666, VLD_OPEN);
    }
}

/// `dirtype_t`.
const DI_EAST: i32 = 0;
const DI_NORTHEAST: i32 = 1;
const DI_NORTH: i32 = 2;
const DI_NORTHWEST: i32 = 3;
const DI_WEST: i32 = 4;
const DI_SOUTHWEST: i32 = 5;
const DI_SOUTH: i32 = 6;
const DI_SOUTHEAST: i32 = 7;
const DI_NODIR: i32 = 8;

