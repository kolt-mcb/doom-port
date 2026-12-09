//! Mobj movement and thinking: p_mobj.c (the parts that are not spawning,
//! removal and state changes, which are in world.rs).

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info;
use crate::map::MAXMOVE;
use crate::maputl::aprox_distance;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG45, ANGLETOFINESHIFT};
use crate::world::*;

const STOPSPEED: Fixed = 0x1000;
const FRICTION: Fixed = 0xe800;

impl World {
    /// `P_MobjThinker`.
    pub(crate) fn mobj_thinker(&mut self, id: usize) {
        // momentum movement
        let m = self.mo(id);
        if m.momx != 0 || m.momy != 0 || m.flags & info::MF_SKULLFLY != 0 {
            self.xy_movement(id);
            if self.thinkers[id].removed {
                return; // mobj was removed
            }
        }
        let m = self.mo(id);
        if m.z != m.floorz || m.momz != 0 {
            self.z_movement(id);
            if self.thinkers[id].removed {
                return; // mobj was removed
            }
        }
        // cycle through states,
        // calling action functions at transitions
        let m = self.mo(id);
        if m.tics != -1 {
            let tics = m.tics - 1;
            self.mo_mut(id).tics = tics;
            // you can cycle through multiple states in a tic
            if tics == 0 {
                let next = self.states[self.mo(id).state as usize].nextstate;
                self.set_mobj_state(id, next);
            }
        } else {
            // check for nightmare respawn
            if m.flags & info::MF_COUNTKILL == 0 {
                return;
            }
            if !self.respawnmonsters {
                return;
            }
            let mc = m.movecount + 1;
            self.mo_mut(id).movecount = mc;
            if mc < 12 * TICRATE {
                return;
            }
            if self.leveltime & 31 != 0 {
                return;
            }
            if self.rnd.p_random() > 4 {
                return;
            }
            self.nightmare_respawn(id);
        }
    }

    /// `P_XYMovement`.
    pub fn xy_movement(&mut self, mo: usize) {
        let m = self.mo(mo);
        if m.momx == 0 && m.momy == 0 {
            if m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                {
                    let m = self.mo_mut(mo);
                    m.flags &= !info::MF_SKULLFLY;
                    m.momx = 0;
                    m.momy = 0;
                    m.momz = 0;
                }
                let ss = self.mobjinfo[self.mo(mo).type_ as usize].spawnstate;
                self.set_mobj_state(mo, ss);
            }
            return;
        }
        let player = m.player;
        {
            let m = self.mo_mut(mo);
            m.momx = m.momx.clamp(-MAXMOVE, MAXMOVE);
            m.momy = m.momy.clamp(-MAXMOVE, MAXMOVE);
        }
        let mut xmove = self.mo(mo).momx;
        let mut ymove = self.mo(mo).momy;
        loop {
            let (ptryx, ptryy);
            let m = self.mo(mo);
            if xmove > MAXMOVE / 2 || ymove > MAXMOVE / 2 {
                ptryx = m.x.wrapping_add(xmove / 2);
                ptryy = m.y.wrapping_add(ymove / 2);
                xmove >>= 1;
                ymove >>= 1;
            } else {
                ptryx = m.x.wrapping_add(xmove);
                ptryy = m.y.wrapping_add(ymove);
                xmove = 0;
                ymove = 0;
            }
            if !self.try_move(mo, ptryx, ptryy) {
                // blocked move
                if self.mo(mo).player.is_some() {
                    // try to slide along it
                    self.slide_move(mo);
                } else if self.mo(mo).flags & info::MF_MISSILE != 0 {
                    // explode a missile
                    if let Some(cl) = self.mv.ceilingline {
                        if let Some(bs) = self.level.lines[cl].backsector {
                            if i32::from(self.level.sectors[bs].ceilingpic) == self.skyflatnum {
                                // Hack to prevent missiles exploding
                                // against the sky.
                                // Does not handle sky floors.
                                self.remove_mobj(mo);
                                return;
                            }
                        }
                    }
                    self.explode_missile(mo);
                } else {
                    let m = self.mo_mut(mo);
                    m.momx = 0;
                    m.momy = 0;
                }
            }
            if xmove == 0 && ymove == 0 {
                break;
            }
        }
        // slow down
        if let Some(p) = player {
            if self.players[p].cheats & CF_NOMOMENTUM != 0 {
                // debug option for no sliding at all
                let m = self.mo_mut(mo);
                m.momx = 0;
                m.momy = 0;
                return;
            }
        }
        let m = self.mo(mo);
        if m.flags & (info::MF_MISSILE | info::MF_SKULLFLY) != 0 {
            return; // no friction for missiles ever
        }
        if m.z > m.floorz {
            return; // no friction when airborne
        }
        if m.flags & info::MF_CORPSE != 0 {
            // do not stop sliding
            //  if halfway off a step with some momentum
            if (m.momx > FRACUNIT / 4 || m.momx < -FRACUNIT / 4 || m.momy > FRACUNIT / 4 || m.momy < -FRACUNIT / 4)
                && m.floorz != self.level.sectors[self.level.subsectors[m.subsector].sector].floorheight
            {
                return;
            }
        }
        let still = match player {
            None => true,
            Some(p) => self.players[p].cmd.forwardmove == 0 && self.players[p].cmd.sidemove == 0,
        };
        if m.momx > -STOPSPEED && m.momx < STOPSPEED && m.momy > -STOPSPEED && m.momy < STOPSPEED && still {
            // if in a walking frame, stop moving
            if let Some(p) = player {
                if let Some(pmo) = self.players[p].mo {
                    if (self.mo(pmo).state.wrapping_sub(info::S_PLAY_RUN1) as u32) < 4 {
                        self.set_mobj_state(pmo, info::S_PLAY);
                    }
                }
            }
            let m = self.mo_mut(mo);
            m.momx = 0;
            m.momy = 0;
        } else {
            let m = self.mo_mut(mo);
            m.momx = fixed_mul(m.momx, FRICTION);
            m.momy = fixed_mul(m.momy, FRICTION);
        }
    }

    /// `P_ZMovement`.
    pub fn z_movement(&mut self, mo: usize) {
        // check for smooth step up
        let m = self.mo(mo);
        if let Some(p) = m.player {
            if m.z < m.floorz {
                let d = m.floorz.wrapping_sub(m.z);
                let pl = &mut self.players[p];
                pl.viewheight = pl.viewheight.wrapping_sub(d);
                pl.deltaviewheight = VIEWHEIGHT.wrapping_sub(pl.viewheight) >> 3;
            }
        }
        // adjust height
        {
            let m = self.mo_mut(mo);
            m.z = m.z.wrapping_add(m.momz);
        }
        let m = self.mo(mo);
        if m.flags & info::MF_FLOAT != 0 {
            if let Some(t) = m.target {
                // float down towards target if too close
                if m.flags & info::MF_SKULLFLY == 0 && m.flags & info::MF_INFLOAT == 0 {
                    let tg = self.mo(t);
                    let dist = aprox_distance(m.x.wrapping_sub(tg.x), m.y.wrapping_sub(tg.y));
                    let delta = tg.z.wrapping_add(m.height >> 1).wrapping_sub(m.z);
                    let m = self.mo_mut(mo);
                    if delta < 0 && dist < -(delta.wrapping_mul(3)) {
                        m.z = m.z.wrapping_sub(FLOATSPEED);
                    } else if delta > 0 && dist < delta.wrapping_mul(3) {
                        m.z = m.z.wrapping_add(FLOATSPEED);
                    }
                }
            }
        }
        // clip movement
        let m = self.mo(mo);
        if m.z <= m.floorz {
            // hit the floor
            let correct_lost_soul_bounce = self.gameversion >= GameVersion::Ultimate;
            if correct_lost_soul_bounce && m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                let m = self.mo_mut(mo);
                m.momz = m.momz.wrapping_neg();
            }
            let m = self.mo(mo);
            if m.momz < 0 {
                if let Some(p) = m.player {
                    if m.momz < -GRAVITY * 8 {
                        // Squat down.
                        // Decrease viewheight for a moment
                        // after hitting the ground (hard),
                        // and utter appropriate sound.
                        self.players[p].deltaviewheight = m.momz >> 3;
                        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_OOF);
                    }
                }
                self.mo_mut(mo).momz = 0;
            }
            let m = self.mo_mut(mo);
            m.z = m.floorz;
            if !correct_lost_soul_bounce && m.flags & info::MF_SKULLFLY != 0 {
                m.momz = m.momz.wrapping_neg();
            }
            if m.flags & info::MF_MISSILE != 0 && m.flags & info::MF_NOCLIP == 0 {
                self.explode_missile(mo);
                return;
            }
        } else if m.flags & info::MF_NOGRAVITY == 0 {
            let m = self.mo_mut(mo);
            if m.momz == 0 {
                m.momz = -GRAVITY * 2;
            } else {
                m.momz = m.momz.wrapping_sub(GRAVITY);
            }
        }
        let m = self.mo(mo);
        if m.z.wrapping_add(m.height) > m.ceilingz {
            // hit the ceiling
            let m = self.mo_mut(mo);
            if m.momz > 0 {
                m.momz = 0;
            }
            m.z = m.ceilingz.wrapping_sub(m.height);
            if m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                m.momz = m.momz.wrapping_neg();
            }
            if m.flags & info::MF_MISSILE != 0 && m.flags & info::MF_NOCLIP == 0 {
                self.explode_missile(mo);
            }
        }
    }

    /// `P_NightmareRespawn`.
    pub fn nightmare_respawn(&mut self, mobj: usize) {
        let sp = self.mo(mobj).spawnpoint;
        let x = i32::from(sp.x) << FRACBITS;
        let y = i32::from(sp.y) << FRACBITS;
        // somthing is occupying it's position?
        if !self.check_position(mobj, x, y) {
            return; // no respwan
        }
        // spawn a teleport fog at old spot
        // because of removal of the body?
        let m = self.mo(mobj);
        let (ox, oy) = (m.x, m.y);
        let fh = self.level.sectors[self.level.subsectors[m.subsector].sector].floorheight;
        let mo = self.spawn_mobj(ox, oy, fh, info::MT_TFOG);
        // initiate teleport sound
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_TELEPT);
        // spawn a teleport fog at the new spot
        let ss = self.level.point_in_subsector(x, y);
        let fh = self.level.sectors[self.level.subsectors[ss].sector].floorheight;
        let mo = self.spawn_mobj(x, y, fh, info::MT_TFOG);
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_TELEPT);
        // spawn the new monster
        let type_ = self.mo(mobj).type_;
        // spawn it
        let z = if self.mobjinfo[type_ as usize].flags & info::MF_SPAWNCEILING != 0 { ONCEILINGZ } else { ONFLOORZ };
        // inherit attributes from deceased one
        let mo = self.spawn_mobj(x, y, z, type_);
        {
            let m = self.mo_mut(mo);
            m.spawnpoint = sp;
            m.angle = ANG45.wrapping_mul((i32::from(sp.angle) / 45) as u32);
            if sp.options & MTF_AMBUSH != 0 {
                m.flags |= info::MF_AMBUSH;
            }
            m.reactiontime = 18;
        }
        // remove the old monster,
        self.remove_mobj(mobj);
    }

    /// `P_ExplodeMissile`.
    pub fn explode_missile(&mut self, mo: usize) {
        {
            let m = self.mo_mut(mo);
            m.momx = 0;
            m.momy = 0;
            m.momz = 0;
        }
        let type_ = self.mo(mo).type_;
        let ds = self.mobjinfo[type_ as usize].deathstate;
        self.set_mobj_state(mo, ds);
        let r = self.rnd.p_random() & 3;
        {
            let m = self.mo_mut(mo);
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
            m.flags &= !info::MF_MISSILE;
        }
        let ds = self.mobjinfo[type_ as usize].deathsound;
        if ds != 0 {
            self.start_sound(SoundOrigin::Mobj(mo), ds);
        }
    }

    /// `P_SpawnPuff`.
    pub fn spawn_puff(&mut self, x: Fixed, y: Fixed, z: Fixed) {
        let r = self.rnd.p_random() - self.rnd.p_random();
        let z = z.wrapping_add(r << 10);
        let th = self.spawn_mobj(x, y, z, info::MT_PUFF);
        let r = self.rnd.p_random() & 3;
        {
            let m = self.mo_mut(th);
            m.momz = FRACUNIT;
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
        }
        // don't make punches spark on the wall
        if self.mv.attackrange == MELEERANGE {
            self.set_mobj_state(th, info::S_PUFF3);
        }
    }

    /// `P_SpawnBlood`.
    pub fn spawn_blood(&mut self, x: Fixed, y: Fixed, z: Fixed, damage: i32) {
        let r = self.rnd.p_random() - self.rnd.p_random();
        let z = z.wrapping_add(r << 10);
        let th = self.spawn_mobj(x, y, z, info::MT_BLOOD);
        let r = self.rnd.p_random() & 3;
        {
            let m = self.mo_mut(th);
            m.momz = FRACUNIT * 2;
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
        }
        if (9..=12).contains(&damage) {
            self.set_mobj_state(th, info::S_BLOOD2);
        } else if damage < 9 {
            self.set_mobj_state(th, info::S_BLOOD3);
        }
    }

    /// `P_CheckMissileSpawn`: moves the missile forward a bit and possibly
    /// explodes it right there.
    pub fn check_missile_spawn(&mut self, th: usize) {
        let r = self.rnd.p_random() & 3;
        let (x, y) = {
            let m = self.mo_mut(th);
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
            // move a little forward so an angle can
            // be computed if it immediately explodes
            m.x = m.x.wrapping_add(m.momx >> 1);
            m.y = m.y.wrapping_add(m.momy >> 1);
            m.z = m.z.wrapping_add(m.momz >> 1);
            (m.x, m.y)
        };
        if !self.try_move(th, x, y) {
            self.explode_missile(th);
        }
    }

    /// `P_SpawnMissile`.
    /// `dest` None is `P_SubstNullMobj`'s dummy mobj (at 0,0,0, no flags).
    pub fn spawn_missile(&mut self, source: usize, dest: Option<usize>, type_: i32) -> usize {
        let s = self.mo(source).clone();
        let th = self.spawn_mobj(s.x, s.y, s.z.wrapping_add(4 * 8 * FRACUNIT), type_);
        let info = self.mobjinfo[type_ as usize];
        if info.seesound != 0 {
            self.start_sound(SoundOrigin::Mobj(th), info.seesound);
        }
        self.mo_mut(th).target = Some(source); // where it came from
        let d = match dest {
            Some(d) => self.mo(d).clone(),
            None => Mobj::default(),
        };
        let mut an = point_to_angle2(s.x, s.y, d.x, d.y);
        // fuzzy player
        if d.flags & info::MF_SHADOW != 0 {
            let r = self.rnd.p_random() - self.rnd.p_random();
            an = an.wrapping_add((r << 20) as u32);
        }
        let speed = info.speed;
        let fa = (an >> ANGLETOFINESHIFT) as usize;
        let mut dist = aprox_distance(d.x.wrapping_sub(s.x), d.y.wrapping_sub(s.y));
        dist /= speed;
        if dist < 1 {
            dist = 1;
        }
        {
            let m = self.mo_mut(th);
            m.angle = an;
            m.momx = fixed_mul(speed, finecosine(fa));
            m.momy = fixed_mul(speed, finesine(fa));
            m.momz = d.z.wrapping_sub(s.z) / dist;
        }
        self.check_missile_spawn(th);
        th
    }

    /// `P_SpawnPlayerMissile`: tries to aim at a nearby monster.
    pub fn spawn_player_missile(&mut self, source: usize, type_: i32) {
        // see which target is to be aimed at
        let mut an = self.mo(source).angle;
        let mut slope = self.aim_line_attack(source, an, 16 * 64 * FRACUNIT);
        if self.mv.linetarget.is_none() {
            an = an.wrapping_add(1 << 26);
            slope = self.aim_line_attack(source, an, 16 * 64 * FRACUNIT);
            if self.mv.linetarget.is_none() {
                an = an.wrapping_sub(2 << 26);
                slope = self.aim_line_attack(source, an, 16 * 64 * FRACUNIT);
            }
            if self.mv.linetarget.is_none() {
                an = self.mo(source).angle;
                slope = 0;
            }
        }
        let s = self.mo(source);
        let (x, y, z) = (s.x, s.y, s.z.wrapping_add(4 * 8 * FRACUNIT));
        let th = self.spawn_mobj(x, y, z, type_);
        let info = self.mobjinfo[type_ as usize];
        if info.seesound != 0 {
            self.start_sound(SoundOrigin::Mobj(th), info.seesound);
        }
        let fa = (an >> ANGLETOFINESHIFT) as usize;
        {
            let m = self.mo_mut(th);
            m.target = Some(source);
            m.angle = an;
            m.momx = fixed_mul(info.speed, finecosine(fa));
            m.momy = fixed_mul(info.speed, finesine(fa));
            m.momz = fixed_mul(info.speed, slope);
        }
        self.check_missile_spawn(th);
    }
}
