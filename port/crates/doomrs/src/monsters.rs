//! Special monsters of p_enemy.c: revenant, arch-vile, mancubus, pain
//! elemental and the boss brain.

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
use crate::info;
use crate::level::{MAPBLOCKSHIFT, MAXRADIUS};
use crate::maputl::aprox_distance;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANG270, ANG90, ANGLETOFINESHIFT};
use crate::world::*;

/// `TRACEANGLE`.
const TRACEANGLE: u32 = 0xc00_0000;
/// `FATSPREAD`.
const FATSPREAD: u32 = ANG90 / 8;
/// `DI_NODIR`.
const DI_NODIR: i32 = 8;
/// `xspeed[]` of p_enemy.c.
const XSPEED: [Fixed; 8] = [FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000, 0, 47000];
/// `yspeed[]` of p_enemy.c.
const YSPEED: [Fixed; 8] = [0, 47000, FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000];

/// Brain spitter state: `braintargets`, `numbraintargets`, `braintargeton`
/// and `A_BrainSpit`'s `static int easy`. Global in the original, so it
/// survives level changes.
#[derive(Clone, Debug, Default)]
pub struct BrainVars {
    pub targets: Vec<usize>,
    pub targeton: usize,
    pub easy: i32,
}

/// `PIT_VileCheck`'s globals.
#[derive(Clone, Copy, Debug, Default)]
pub struct VileVars {
    pub corpsehit: Option<usize>,
    pub vileobj: Option<usize>,
    pub viletryx: Fixed,
    pub viletryy: Fixed,
}

impl World {
    /// `P_SubstNullMobj`: the original substitutes a dummy mobj for a null
    /// pointer; the cases here never see one in practice.
    fn subst_null_mobj(&mut self, m: Option<usize>, what: &str) -> Option<usize> {
        if m.is_none() {
            self.missing(&format!("{what}: P_SubstNullMobj with a null target"));
        }
        m
    }

    /// Recomputes a missile's momentum from its angle and its type's speed.
    fn missile_momentum(&mut self, mo: usize) {
        let speed = self.mobjinfo[self.mo(mo).type_ as usize].speed;
        let m = self.mo_mut(mo);
        let an = (m.angle >> ANGLETOFINESHIFT) as usize;
        m.momx = fixed_mul(speed, finecosine(an));
        m.momy = fixed_mul(speed, finesine(an));
    }

    // ------------------------------------------------------------ revenant

    /// `A_SkelMissile`.
    pub(crate) fn a_skel_missile(&mut self, actor: usize) {
        let Some(target) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        {
            let a = self.mo_mut(actor);
            a.z = a.z.wrapping_add(16 * FRACUNIT); // so missile spawns higher
        }
        let mo = self.spawn_missile(actor, target, info::MT_TRACER);
        {
            let a = self.mo_mut(actor);
            a.z = a.z.wrapping_sub(16 * FRACUNIT); // back to normal
        }
        if let Some(mo) = mo {
            let m = self.mo_mut(mo);
            m.x = m.x.wrapping_add(m.momx);
            m.y = m.y.wrapping_add(m.momy);
            m.tracer = Some(target);
        }
    }

    /// `A_Tracer`.
    pub(crate) fn a_tracer(&mut self, actor: usize) {
        if self.gametic & 3 != 0 {
            return;
        }
        // spawn a puff of smoke behind the rocket
        let (x, y, z) = (self.mo(actor).x, self.mo(actor).y, self.mo(actor).z);
        self.spawn_puff(x, y, z);
        let (mx, my) = (self.mo(actor).momx, self.mo(actor).momy);
        let th = self.spawn_mobj(x.wrapping_sub(mx), y.wrapping_sub(my), z, info::MT_SMOKE);
        self.mo_mut(th).momz = FRACUNIT;
        let r = self.rnd.p_random() & 3;
        {
            let t = self.mo_mut(th);
            t.tics -= r;
            if t.tics < 1 {
                t.tics = 1;
            }
        }
        // adjust direction
        let Some(dest) = self.mo(actor).tracer else {
            return;
        };
        if self.mo(dest).health <= 0 {
            return;
        }
        let d = self.mo(dest).clone();
        let speed = self.mobjinfo[self.mo(actor).type_ as usize].speed;
        let a = self.mo_mut(actor);
        // change angle
        let exact = point_to_angle2(a.x, a.y, d.x, d.y);
        if exact != a.angle {
            if exact.wrapping_sub(a.angle) > 0x8000_0000 {
                a.angle = a.angle.wrapping_sub(TRACEANGLE);
                if exact.wrapping_sub(a.angle) < 0x8000_0000 {
                    a.angle = exact;
                }
            } else {
                a.angle = a.angle.wrapping_add(TRACEANGLE);
                if exact.wrapping_sub(a.angle) > 0x8000_0000 {
                    a.angle = exact;
                }
            }
        }
        let fa = (a.angle >> ANGLETOFINESHIFT) as usize;
        a.momx = fixed_mul(speed, finecosine(fa));
        a.momy = fixed_mul(speed, finesine(fa));
        // change slope
        let mut dist = aprox_distance(d.x.wrapping_sub(a.x), d.y.wrapping_sub(a.y));
        dist /= speed;
        if dist < 1 {
            dist = 1;
        }
        let slope = d.z.wrapping_add(40 * FRACUNIT).wrapping_sub(a.z) / dist;
        if slope < a.momz {
            a.momz = a.momz.wrapping_sub(FRACUNIT / 8);
        } else {
            a.momz = a.momz.wrapping_add(FRACUNIT / 8);
        }
    }

    /// `A_SkelWhoosh`.
    pub(crate) fn a_skel_whoosh(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.a_face_target(actor);
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_SKESWG);
    }

    /// `A_SkelFist`.
    pub(crate) fn a_skel_fist(&mut self, actor: usize) {
        let Some(target) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if self.check_melee_range(actor) {
            let damage = ((self.rnd.p_random() % 10) + 1) * 6;
            self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_SKEPCH);
            self.damage_mobj(target, Some(actor), Some(actor), damage);
        }
    }

    // ------------------------------------------------------------ arch-vile

    /// `PIT_VileCheck`: detect a corpse that could be raised.
    fn pit_vile_check(w: &mut World, thing: usize) -> bool {
        let t = w.mo(thing);
        if t.flags & info::MF_CORPSE == 0 {
            return true; // not a monster
        }
        if t.tics != -1 {
            return true; // not lying still yet
        }
        let tinfo = w.mobjinfo[t.type_ as usize];
        if tinfo.raisestate == info::S_NULL {
            return true; // monster doesn't have a raise state
        }
        let maxdist = tinfo.radius.wrapping_add(w.mobjinfo[info::MT_VILE as usize].radius);
        if t.x.wrapping_sub(w.vile.viletryx).wrapping_abs() > maxdist
            || t.y.wrapping_sub(w.vile.viletryy).wrapping_abs() > maxdist
        {
            return true; // not actually touching
        }
        w.vile.corpsehit = Some(thing);
        let (x, y) = {
            let c = w.mo_mut(thing);
            c.momx = 0;
            c.momy = 0;
            c.height <<= 2;
            (c.x, c.y)
        };
        let check = w.check_position(thing, x, y);
        w.mo_mut(thing).height >>= 2;
        // got one (false) stops checking
        !check
    }

    /// `A_VileChase`: check for resurrecting a body.
    pub(crate) fn a_vile_chase(&mut self, actor: usize) {
        let movedir = self.mo(actor).movedir;
        if movedir != DI_NODIR {
            // check for corpses to raise
            let speed = self.mobjinfo[self.mo(actor).type_ as usize].speed;
            let (ax, ay) = (self.mo(actor).x, self.mo(actor).y);
            let viletryx = ax.wrapping_add(speed.wrapping_mul(XSPEED[movedir as usize]));
            let viletryy = ay.wrapping_add(speed.wrapping_mul(YSPEED[movedir as usize]));
            self.vile.viletryx = viletryx;
            self.vile.viletryy = viletryy;
            let (ox, oy) = (self.level.bmaporgx, self.level.bmaporgy);
            let xl = viletryx.wrapping_sub(ox).wrapping_sub(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            let xh = viletryx.wrapping_sub(ox).wrapping_add(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            let yl = viletryy.wrapping_sub(oy).wrapping_sub(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            let yh = viletryy.wrapping_sub(oy).wrapping_add(MAXRADIUS * 2) >> MAPBLOCKSHIFT;
            self.vile.vileobj = Some(actor);
            for bx in xl..=xh {
                for by in yl..=yh {
                    // Call PIT_VileCheck to check whether object is a
                    // corpse that can be raised.
                    if !self.block_things_iterator(bx, by, World::pit_vile_check) {
                        let corpsehit = self.vile.corpsehit.expect("PIT_VileCheck found a corpse");
                        // got one!
                        let temp = self.mo(actor).target;
                        self.mo_mut(actor).target = Some(corpsehit);
                        self.a_face_target(actor);
                        self.mo_mut(actor).target = temp;

                        self.set_mobj_state(actor, info::S_VILE_HEAL1);
                        self.start_sound(SoundOrigin::Mobj(corpsehit), sounds::SFX_SLOP);
                        let cinfo = self.mobjinfo[self.mo(corpsehit).type_ as usize];
                        self.set_mobj_state(corpsehit, cinfo.raisestate);
                        let c = self.mo_mut(corpsehit);
                        c.height <<= 2;
                        c.flags = cinfo.flags;
                        c.health = cinfo.spawnhealth;
                        c.target = None;
                        return;
                    }
                }
            }
        }
        // Return to normal attack.
        self.a_chase(actor);
    }

    /// `A_VileStart`.
    pub(crate) fn a_vile_start(&mut self, actor: usize) {
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_VILATK);
    }

    /// `A_StartFire`.
    pub(crate) fn a_start_fire(&mut self, actor: usize) {
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_FLAMST);
        self.a_fire(actor);
    }

    /// `A_FireCrackle`.
    pub(crate) fn a_fire_crackle(&mut self, actor: usize) {
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_FLAME);
        self.a_fire(actor);
    }

    /// `A_Fire`: keep fire in front of player unless out of sight.
    pub(crate) fn a_fire(&mut self, actor: usize) {
        let Some(dest) = self.mo(actor).tracer else {
            return;
        };
        let t = self.mo(actor).target;
        let Some(target) = self.subst_null_mobj(t, "A_Fire") else {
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
            let a = self.mo_mut(actor);
            a.x = d.x.wrapping_add(fixed_mul(24 * FRACUNIT, finecosine(an)));
            a.y = d.y.wrapping_add(fixed_mul(24 * FRACUNIT, finesine(an)));
            a.z = d.z;
        }
        self.set_thing_position(actor);
    }

    /// `A_VileTarget`: spawn the hellfire.
    pub(crate) fn a_vile_target(&mut self, actor: usize) {
        let Some(target) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        let t = self.mo(target);
        // (sic) x twice, as in the original
        let (x, z) = (t.x, t.z);
        let fog = self.spawn_mobj(x, x, z, info::MT_FIRE);
        self.mo_mut(actor).tracer = Some(fog);
        {
            let f = self.mo_mut(fog);
            f.target = Some(actor);
            f.tracer = Some(target);
        }
        self.a_fire(fog);
    }

    /// `A_VileAttack`.
    pub(crate) fn a_vile_attack(&mut self, actor: usize) {
        let Some(target) = self.mo(actor).target else {
            return;
        };
        self.a_face_target(actor);
        if !self.check_sight(actor, target) {
            return;
        }
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_BAREXP);
        self.damage_mobj(target, Some(actor), Some(actor), 20);
        let mass = self.mobjinfo[self.mo(target).type_ as usize].mass;
        self.mo_mut(target).momz = 1000 * FRACUNIT / mass;
        let an = (self.mo(actor).angle >> ANGLETOFINESHIFT) as usize;
        let Some(fire) = self.mo(actor).tracer else {
            return;
        };
        // move the fire between the vile and the player
        let (tx, ty) = (self.mo(target).x, self.mo(target).y);
        {
            let f = self.mo_mut(fire);
            f.x = tx.wrapping_sub(fixed_mul(24 * FRACUNIT, finecosine(an)));
            f.y = ty.wrapping_sub(fixed_mul(24 * FRACUNIT, finesine(an)));
        }
        self.radius_attack(fire, Some(actor), 70);
    }

    // ------------------------------------------------------------ mancubus

    /// `A_FatRaise`.
    pub(crate) fn a_fat_raise(&mut self, actor: usize) {
        self.a_face_target(actor);
        self.start_sound(SoundOrigin::Mobj(actor), sounds::SFX_MANATK);
    }

    /// `A_FatAttack1`.
    pub(crate) fn a_fat_attack1(&mut self, actor: usize) {
        self.a_face_target(actor);
        // Change direction to ...
        {
            let a = self.mo_mut(actor);
            a.angle = a.angle.wrapping_add(FATSPREAD);
        }
        let t = self.mo(actor).target;
        let Some(target) = self.subst_null_mobj(t, "A_FatAttack1") else {
            return;
        };
        self.spawn_missile(actor, target, info::MT_FATSHOT);
        if let Some(mo) = self.spawn_missile(actor, target, info::MT_FATSHOT) {
            let m = self.mo_mut(mo);
            m.angle = m.angle.wrapping_add(FATSPREAD);
            self.missile_momentum(mo);
        }
    }

    /// `A_FatAttack2`.
    pub(crate) fn a_fat_attack2(&mut self, actor: usize) {
        self.a_face_target(actor);
        // Now here choose opposite deviation.
        {
            let a = self.mo_mut(actor);
            a.angle = a.angle.wrapping_sub(FATSPREAD);
        }
        let t = self.mo(actor).target;
        let Some(target) = self.subst_null_mobj(t, "A_FatAttack2") else {
            return;
        };
        self.spawn_missile(actor, target, info::MT_FATSHOT);
        if let Some(mo) = self.spawn_missile(actor, target, info::MT_FATSHOT) {
            let m = self.mo_mut(mo);
            m.angle = m.angle.wrapping_sub(FATSPREAD * 2);
            self.missile_momentum(mo);
        }
    }

    /// `A_FatAttack3`.
    pub(crate) fn a_fat_attack3(&mut self, actor: usize) {
        self.a_face_target(actor);
        let t = self.mo(actor).target;
        let Some(target) = self.subst_null_mobj(t, "A_FatAttack3") else {
            return;
        };
        if let Some(mo) = self.spawn_missile(actor, target, info::MT_FATSHOT) {
            let m = self.mo_mut(mo);
            m.angle = m.angle.wrapping_sub(FATSPREAD / 2);
            self.missile_momentum(mo);
        }
        if let Some(mo) = self.spawn_missile(actor, target, info::MT_FATSHOT) {
            let m = self.mo_mut(mo);
            m.angle = m.angle.wrapping_add(FATSPREAD / 2);
            self.missile_momentum(mo);
        }
    }

    // ------------------------------------------------------------ pain elemental

    /// `A_PainShootSkull`: spawn a lost soul and launch it at the target.
    fn pain_shoot_skull(&mut self, actor: usize, angle: u32) {
        // count total number of skull currently on the level
        let count = self
            .thinkers
            .iter()
            .filter(|t| {
                !t.freed && !t.removed && matches!(&t.kind, ThinkerKind::Mobj(m) if m.type_ == info::MT_SKULL)
            })
            .count();
        // if there are allready 20 skulls on the level, don't spit another one
        if count > 20 {
            return;
        }
        // okay, there's playe for another one
        let an = (angle >> ANGLETOFINESHIFT) as usize;
        let ainfo_radius = self.mobjinfo[self.mo(actor).type_ as usize].radius;
        let prestep = (4 * FRACUNIT)
            .wrapping_add(3i32.wrapping_mul(ainfo_radius.wrapping_add(self.mobjinfo[info::MT_SKULL as usize].radius)) / 2);
        let a = self.mo(actor);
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

    /// `A_PainAttack`: spawn a lost soul and launch it at the target.
    pub(crate) fn a_pain_attack(&mut self, actor: usize) {
        if self.mo(actor).target.is_none() {
            return;
        }
        self.a_face_target(actor);
        let angle = self.mo(actor).angle;
        self.pain_shoot_skull(actor, angle);
    }

    /// `A_PainDie`.
    pub(crate) fn a_pain_die(&mut self, actor: usize) {
        // A_Fall: actor is on ground, it can be walked over
        self.mo_mut(actor).flags &= !info::MF_SOLID;
        for d in [ANG90, ANG180, ANG270] {
            let angle = self.mo(actor).angle.wrapping_add(d);
            self.pain_shoot_skull(actor, angle);
        }
    }

    // ------------------------------------------------------------ boss brain

    /// `A_BrainAwake`: find all the target spots.
    pub(crate) fn a_brain_awake(&mut self, _mo: usize) {
        let targets: Vec<usize> = self
            .thinkers
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                !t.freed && !t.removed && matches!(&t.kind, ThinkerKind::Mobj(m) if m.type_ == info::MT_BOSSTARGET)
            })
            .map(|(id, _)| id)
            .collect();
        if targets.len() > 32 {
            self.missing("A_BrainAwake: more than 32 brain targets");
        }
        self.brain.targets = targets;
        self.brain.targeton = 0;
        self.start_sound(SoundOrigin::None, sounds::SFX_BOSSIT);
    }

    /// `A_BrainSpit`.
    pub(crate) fn a_brain_spit(&mut self, mo: usize) {
        self.brain.easy ^= 1;
        if self.gameskill <= SK_EASY && self.brain.easy == 0 {
            return;
        }
        if self.brain.targets.is_empty() {
            self.missing("A_BrainSpit: no brain targets");
            return;
        }
        // shoot a cube at current target
        let targ = self.brain.targets[self.brain.targeton];
        self.brain.targeton = (self.brain.targeton + 1) % self.brain.targets.len();
        // spawn brain missile
        let Some(newmobj) = self.spawn_missile(mo, targ, info::MT_SPAWNSHOT) else {
            return;
        };
        self.mo_mut(newmobj).target = Some(targ);
        let momy = self.mo(newmobj).momy;
        let tics = self.states[self.mo(newmobj).state as usize].tics;
        if momy == 0 || tics == 0 {
            self.missing("A_BrainSpit: division by zero");
            return;
        }
        let dy = self.mo(targ).y.wrapping_sub(self.mo(mo).y);
        self.mo_mut(newmobj).reactiontime = (dy / momy) / tics;
        self.start_sound(SoundOrigin::None, sounds::SFX_BOSPIT);
    }

    /// `A_SpawnSound`: travelling cube sound.
    pub(crate) fn a_spawn_sound(&mut self, mo: usize) {
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_BOSCUB);
        self.a_spawn_fly(mo);
    }

    /// `A_SpawnFly`.
    pub(crate) fn a_spawn_fly(&mut self, mo: usize) {
        {
            let m = self.mo_mut(mo);
            m.reactiontime -= 1;
            if m.reactiontime != 0 {
                return; // still flying
            }
        }
        let t = self.mo(mo).target;
        let Some(targ) = self.subst_null_mobj(t, "A_SpawnFly") else {
            return;
        };
        let (tx, ty, tz) = (self.mo(targ).x, self.mo(targ).y, self.mo(targ).z);
        // First spawn teleport fog.
        let fog = self.spawn_mobj(tx, ty, tz, info::MT_SPAWNFIRE);
        self.start_sound(SoundOrigin::Mobj(fog), sounds::SFX_TELEPT);
        // Randomly select monster to spawn.
        let r = self.rnd.p_random();
        // Probability distribution (kind of :), decreasing likelihood.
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
            let see = self.mobjinfo[type_ as usize].seestate;
            self.set_mobj_state(newmobj, see);
        }
        // telefrag anything in this spot
        let (nx, ny) = (self.mo(newmobj).x, self.mo(newmobj).y);
        self.teleport_move(newmobj, nx, ny);
        // remove self (i.e., cube).
        self.remove_mobj(mo);
    }
}
