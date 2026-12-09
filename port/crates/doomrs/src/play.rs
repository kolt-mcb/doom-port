//! The rest of the play simulation the player can set off: momentum and
//! missiles (p_mobj.c), damage, death and pickups (p_inter.c), weapons
//! (p_pspr.c), noise alerts and the death and pain actions (p_enemy.c),
//! and `P_DeathThink` (p_user.c).

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info::{self, Action};
use crate::pmap::MISSILERANGE;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANG90, ANGLETOFINESHIFT, FINEANGLES, FINEMASK};
use crate::world::*;

const MAXMOVE: Fixed = 30 * FRACUNIT;
const STOPSPEED: Fixed = 0x1000;
const FRICTION: Fixed = 0xe800;
const BONUSADD: i32 = 6;
const MAXHEALTH: i32 = 100;
const CLIPAMMO: [i32; NUMAMMO] = [10, 4, 20, 1];
const BASETHRESHOLD: i32 = 100;
const ANG5: u32 = ANG90 / 18;
pub const ML_SOUNDBLOCK: i16 = 64;
const PW_ALLMAP: usize = 4;

impl World {
    // ------------------------------------------------------------ movement

    /// `P_XYMovement`.
    pub fn xy_movement(&mut self, id: usize) {
        let m = self.mo(id).clone();
        if m.momx == 0 && m.momy == 0 {
            if m.flags & info::MF_SKULLFLY != 0 {
                {
                    let mm = self.mo_mut(id);
                    mm.flags &= !info::MF_SKULLFLY;
                    mm.momx = 0;
                    mm.momy = 0;
                    mm.momz = 0;
                }
                let ss = self.mobjinfo[m.type_ as usize].spawnstate;
                self.set_mobj_state(id, ss);
            }
            return;
        }
        let player = m.player;
        {
            let mm = self.mo_mut(id);
            mm.momx = mm.momx.clamp(-MAXMOVE, MAXMOVE);
            mm.momy = mm.momy.clamp(-MAXMOVE, MAXMOVE);
        }
        let (mut xmove, mut ymove) = {
            let mm = self.mo(id);
            (mm.momx, mm.momy)
        };
        loop {
            let (x, y) = {
                let mm = self.mo(id);
                (mm.x, mm.y)
            };
            let (ptryx, ptryy);
            if xmove > MAXMOVE / 2 || ymove > MAXMOVE / 2 {
                ptryx = x.wrapping_add(xmove / 2);
                ptryy = y.wrapping_add(ymove / 2);
                xmove >>= 1;
                ymove >>= 1;
            } else {
                ptryx = x.wrapping_add(xmove);
                ptryy = y.wrapping_add(ymove);
                xmove = 0;
                ymove = 0;
            }
            if !self.try_move(id, ptryx, ptryy) {
                if player.is_some() {
                    self.slide_move(id);
                } else if self.mo(id).flags & info::MF_MISSILE != 0 {
                    if let Some(cl) = self.pm.ceilingline {
                        if let Some(bs) = self.level.lines[cl].backsector {
                            if i32::from(self.level.sectors[bs].ceilingpic) == self.skyflatnum {
                                self.remove_mobj(id);
                                return;
                            }
                        }
                    }
                    self.explode_missile(id);
                } else {
                    let mm = self.mo_mut(id);
                    mm.momx = 0;
                    mm.momy = 0;
                }
            }
            if xmove == 0 && ymove == 0 {
                break;
            }
        }
        let m = self.mo(id).clone();
        if let Some(pn) = player {
            if self.players[pn].cheats & CF_NOMOMENTUM != 0 {
                let mm = self.mo_mut(id);
                mm.momx = 0;
                mm.momy = 0;
                return;
            }
        }
        if m.flags & (info::MF_MISSILE | info::MF_SKULLFLY) != 0 {
            return;
        }
        if m.z > m.floorz {
            return;
        }
        if m.flags & info::MF_CORPSE != 0
            && (m.momx > FRACUNIT / 4 || m.momx < -FRACUNIT / 4 || m.momy > FRACUNIT / 4 || m.momy < -FRACUNIT / 4)
        {
            let sec = self.level.subsectors[m.subsector].sector;
            if m.floorz != self.level.sectors[sec].floorheight {
                return;
            }
        }
        let still_cmd = player.is_none_or(|pn| self.players[pn].cmd.forwardmove == 0 && self.players[pn].cmd.sidemove == 0);
        if m.momx > -STOPSPEED && m.momx < STOPSPEED && m.momy > -STOPSPEED && m.momy < STOPSPEED && still_cmd {
            if let Some(pn) = player {
                let pmo = self.players[pn].mo.unwrap_or(id);
                let st = self.mo(pmo).state;
                if ((st - info::S_PLAY_RUN1) as u32) < 4 {
                    self.set_mobj_state(pmo, info::S_PLAY);
                }
            }
            let mm = self.mo_mut(id);
            mm.momx = 0;
            mm.momy = 0;
        } else {
            let mm = self.mo_mut(id);
            mm.momx = fixed_mul(mm.momx, FRICTION);
            mm.momy = fixed_mul(mm.momy, FRICTION);
        }
    }

    /// `P_ExplodeMissile`.
    pub fn explode_missile(&mut self, id: usize) {
        {
            let m = self.mo_mut(id);
            m.momx = 0;
            m.momy = 0;
            m.momz = 0;
        }
        let t = self.mo(id).type_ as usize;
        let ds = self.mobjinfo[t].deathstate;
        self.set_mobj_state(id, ds);
        let r = self.rnd.p_random() & 3;
        {
            let m = self.mo_mut(id);
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
            m.flags &= !info::MF_MISSILE;
        }
        let snd = self.mobjinfo[t].deathsound;
        if snd != 0 {
            self.start_sound(SoundOrigin::Mobj(id), snd);
        }
    }

    /// `P_SpawnPuff`.
    pub fn spawn_puff(&mut self, x: Fixed, y: Fixed, mut z: Fixed) {
        let a = self.rnd.p_random();
        let b = self.rnd.p_random();
        z = z.wrapping_add((a - b) << 10);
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
        if self.pm.attackrange == MELEERANGE {
            self.set_mobj_state(th, info::S_PUFF3);
        }
    }

    /// `P_SpawnBlood`.
    pub fn spawn_blood(&mut self, x: Fixed, y: Fixed, mut z: Fixed, damage: i32) {
        let a = self.rnd.p_random();
        let b = self.rnd.p_random();
        z = z.wrapping_add((a - b) << 10);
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

    /// `P_CheckMissileSpawn`.
    fn check_missile_spawn(&mut self, th: usize) {
        let r = self.rnd.p_random() & 3;
        let (x, y) = {
            let m = self.mo_mut(th);
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
            m.x = m.x.wrapping_add(m.momx >> 1);
            m.y = m.y.wrapping_add(m.momy >> 1);
            m.z = m.z.wrapping_add(m.momz >> 1);
            (m.x, m.y)
        };
        if !self.try_move(th, x, y) {
            self.explode_missile(th);
        }
    }

    /// `P_SpawnPlayerMissile`.
    fn spawn_player_missile(&mut self, source: usize, type_: i32) {
        let mut an = self.mo(source).angle;
        let mut slope = self.aim_line_attack(source, an, 16 * 64 * FRACUNIT);
        if self.pm.linetarget.is_none() {
            an = an.wrapping_add(1 << 26);
            slope = self.aim_line_attack(source, an, 16 * 64 * FRACUNIT);
            if self.pm.linetarget.is_none() {
                an = an.wrapping_sub(2 << 26);
                slope = self.aim_line_attack(source, an, 16 * 64 * FRACUNIT);
            }
            if self.pm.linetarget.is_none() {
                an = self.mo(source).angle;
                slope = 0;
            }
        }
        let s = self.mo(source).clone();
        let th = self.spawn_mobj(s.x, s.y, s.z.wrapping_add(4 * 8 * FRACUNIT), type_);
        let info = self.mobjinfo[type_ as usize];
        if info.seesound != 0 {
            self.start_sound(SoundOrigin::Mobj(th), info.seesound);
        }
        {
            let m = self.mo_mut(th);
            m.target = Some(source);
            m.angle = an;
            m.momx = fixed_mul(info.speed, finecosine((an >> ANGLETOFINESHIFT) as usize));
            m.momy = fixed_mul(info.speed, finesine((an >> ANGLETOFINESHIFT) as usize));
            m.momz = fixed_mul(info.speed, slope);
        }
        self.check_missile_spawn(th);
    }

    // ------------------------------------------------------------ sound alert

    fn recursive_sound(&mut self, sec: usize, soundblocks: i32, target: Option<usize>) {
        let s = &self.level.sectors[sec];
        if s.validcount == self.validcount && s.soundtraversed <= soundblocks + 1 {
            return;
        }
        let s = &mut self.level.sectors[sec];
        s.validcount = self.validcount;
        s.soundtraversed = soundblocks + 1;
        s.soundtarget = target;
        for i in 0..self.level.sectors[sec].lines.len() {
            let check = self.level.sectors[sec].lines[i];
            let l = &self.level.lines[check];
            if l.flags & crate::level::ML_TWOSIDED == 0 {
                continue;
            }
            self.line_opening(check);
            if self.pm.openrange <= 0 {
                continue;
            }
            let l = &self.level.lines[check];
            let s0 = self.level.sides[l.sidenum[0] as u16 as usize].sector;
            let other = if s0 == sec { self.level.sides[l.sidenum[1] as u16 as usize].sector } else { s0 };
            if l.flags & ML_SOUNDBLOCK != 0 {
                if soundblocks == 0 {
                    self.recursive_sound(other, 1, target);
                }
            } else {
                self.recursive_sound(other, soundblocks, target);
            }
        }
    }

    /// `P_NoiseAlert`.
    pub fn noise_alert(&mut self, target: usize, emitter: usize) {
        self.validcount += 1;
        let sec = self.level.subsectors[self.mo(emitter).subsector].sector;
        self.recursive_sound(sec, 0, Some(target));
    }

    // ------------------------------------------------------------ damage

    /// `P_KillMobj`.
    pub fn kill_mobj(&mut self, source: Option<usize>, target: usize) {
        {
            let t = self.mo_mut(target);
            t.flags &= !(info::MF_SHOOTABLE | info::MF_FLOAT | info::MF_SKULLFLY);
            if t.type_ != info::MT_SKULL {
                t.flags &= !info::MF_NOGRAVITY;
            }
            t.flags |= info::MF_CORPSE | info::MF_DROPOFF;
            t.height >>= 2;
        }
        let t = self.mo(target).clone();
        let src_player = source.and_then(|s| self.mo(s).player);
        if let Some(sp) = src_player {
            if t.flags & info::MF_COUNTKILL != 0 {
                self.players[sp].killcount += 1;
            }
            if let Some(tp) = t.player {
                self.players[sp].frags[tp] += 1;
            }
        } else if !self.netgame && t.flags & info::MF_COUNTKILL != 0 {
            self.players[0].killcount += 1;
        }
        if let Some(tp) = t.player {
            if source.is_none() {
                self.players[tp].frags[tp] += 1;
            }
            self.mo_mut(target).flags &= !info::MF_SOLID;
            self.players[tp].playerstate = PST_DEAD;
            self.drop_weapon(tp);
        }
        let inf = self.mobjinfo[t.type_ as usize];
        if t.health < -inf.spawnhealth && inf.xdeathstate != 0 {
            self.set_mobj_state(target, inf.xdeathstate);
        } else {
            self.set_mobj_state(target, inf.deathstate);
        }
        let r = self.rnd.p_random() & 3;
        {
            let m = self.mo_mut(target);
            m.tics -= r;
            if m.tics < 1 {
                m.tics = 1;
            }
        }
        let item = match t.type_ {
            info::MT_WOLFSS | info::MT_POSSESSED => info::MT_CLIP,
            info::MT_SHOTGUY => info::MT_SHOTGUN,
            info::MT_CHAINGUY => info::MT_CHAINGUN,
            _ => return,
        };
        let (x, y) = {
            let m = self.mo(target);
            (m.x, m.y)
        };
        let mo = self.spawn_mobj(x, y, ONFLOORZ, item);
        self.mo_mut(mo).flags |= info::MF_DROPPED;
    }

    /// `P_DamageMobj`.
    pub fn damage_mobj(&mut self, target: usize, inflictor: Option<usize>, source: Option<usize>, mut damage: i32) {
        let t = self.mo(target).clone();
        if t.flags & info::MF_SHOOTABLE == 0 {
            return;
        }
        if t.health <= 0 {
            return;
        }
        if t.flags & info::MF_SKULLFLY != 0 {
            let m = self.mo_mut(target);
            m.momx = 0;
            m.momy = 0;
            m.momz = 0;
        }
        let player = t.player;
        if player.is_some() && self.gameskill == SK_BABY {
            damage >>= 1;
        }
        if let Some(inf) = inflictor {
            let src_saw = source.and_then(|s| self.mo(s).player).is_some_and(|sp| self.players[sp].readyweapon == WP_CHAINSAW);
            if t.flags & info::MF_NOCLIP == 0 && !src_saw {
                let i = self.mo(inf).clone();
                let mut ang = point_to_angle2(i.x, i.y, t.x, t.y);
                let mass = self.mobjinfo[t.type_ as usize].mass;
                let mut thrust = damage.wrapping_mul(FRACUNIT >> 3).wrapping_mul(100) / mass;
                if damage < 40 && damage > t.health && t.z.wrapping_sub(i.z) > 64 * FRACUNIT && (self.rnd.p_random() & 1) != 0 {
                    ang = ang.wrapping_add(ANG180);
                    thrust = thrust.wrapping_mul(4);
                }
                let a = (ang >> ANGLETOFINESHIFT) as usize;
                let m = self.mo_mut(target);
                m.momx = m.momx.wrapping_add(fixed_mul(thrust, finecosine(a)));
                m.momy = m.momy.wrapping_add(fixed_mul(thrust, finesine(a)));
            }
        }
        if let Some(pn) = player {
            let sec = self.level.subsectors[t.subsector].sector;
            if self.level.sectors[sec].special == 11 && damage >= t.health {
                damage = t.health - 1;
            }
            let p = &mut self.players[pn];
            if damage < 1000 && (p.cheats & CF_GODMODE != 0 || p.powers[PW_INVULNERABILITY] != 0) {
                return;
            }
            if p.armortype != 0 {
                let mut saved = if p.armortype == 1 { damage / 3 } else { damage / 2 };
                if p.armorpoints <= saved {
                    saved = p.armorpoints;
                    p.armortype = 0;
                }
                p.armorpoints -= saved;
                damage -= saved;
            }
            p.health -= damage;
            if p.health < 0 {
                p.health = 0;
            }
            p.attacker = source;
            p.damagecount += damage;
            if p.damagecount > 100 {
                p.damagecount = 100;
            }
        }
        let h = {
            let m = self.mo_mut(target);
            m.health -= damage;
            m.health
        };
        if h <= 0 {
            self.kill_mobj(source, target);
            return;
        }
        let inf = self.mobjinfo[t.type_ as usize];
        if self.rnd.p_random() < inf.painchance && self.mo(target).flags & info::MF_SKULLFLY == 0 {
            self.mo_mut(target).flags |= info::MF_JUSTHIT;
            self.set_mobj_state(target, inf.painstate);
        }
        self.mo_mut(target).reactiontime = 0;
        let tt = self.mo(target).clone();
        if tt.threshold == 0 || tt.type_ == info::MT_VILE {
            if let Some(s) = source {
                if s != target && self.mo(s).type_ != info::MT_VILE {
                    let m = self.mo_mut(target);
                    m.target = Some(s);
                    m.threshold = BASETHRESHOLD;
                    if m.state == inf.spawnstate && inf.seestate != info::S_NULL {
                        self.set_mobj_state(target, inf.seestate);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ pickups

    fn give_ammo(&mut self, pn: usize, ammo: i32, mut num: i32) -> bool {
        if ammo == AM_NOAMMO {
            return false;
        }
        if ammo < 0 || ammo > NUMAMMO as i32 {
            self.missing("P_GiveAmmo: bad type");
            return false;
        }
        let a = ammo as usize;
        let skill = self.gameskill;
        let p = &mut self.players[pn];
        if p.ammo[a] == p.maxammo[a] {
            return false;
        }
        if num != 0 {
            num *= CLIPAMMO[a];
        } else {
            num = CLIPAMMO[a] / 2;
        }
        if skill == SK_BABY || skill == SK_NIGHTMARE {
            num <<= 1;
        }
        let oldammo = p.ammo[a];
        p.ammo[a] += num;
        if p.ammo[a] > p.maxammo[a] {
            p.ammo[a] = p.maxammo[a];
        }
        if oldammo != 0 {
            return true;
        }
        match a {
            0 => {
                if p.readyweapon == WP_FIST {
                    p.pendingweapon = if p.weaponowned[WP_CHAINGUN as usize] != 0 { WP_CHAINGUN } else { WP_PISTOL };
                }
            }
            1 => {
                if (p.readyweapon == WP_FIST || p.readyweapon == WP_PISTOL) && p.weaponowned[WP_SHOTGUN as usize] != 0 {
                    p.pendingweapon = WP_SHOTGUN;
                }
            }
            2 => {
                if (p.readyweapon == WP_FIST || p.readyweapon == WP_PISTOL) && p.weaponowned[WP_PLASMA as usize] != 0 {
                    p.pendingweapon = WP_PLASMA;
                }
            }
            3 => {
                if p.readyweapon == WP_FIST && p.weaponowned[WP_MISSILE as usize] != 0 {
                    p.pendingweapon = WP_MISSILE;
                }
            }
            _ => {}
        }
        true
    }

    fn give_weapon(&mut self, pn: usize, weapon: i32, dropped: bool) -> bool {
        let ammo = WEAPONINFO[weapon as usize].ammo;
        let gaveammo = if ammo != AM_NOAMMO { self.give_ammo(pn, ammo, if dropped { 1 } else { 2 }) } else { false };
        let p = &mut self.players[pn];
        let gaveweapon = if p.weaponowned[weapon as usize] != 0 {
            false
        } else {
            p.weaponowned[weapon as usize] = 1;
            p.pendingweapon = weapon;
            true
        };
        gaveweapon || gaveammo
    }

    fn give_body(&mut self, pn: usize, num: i32) -> bool {
        let p = &mut self.players[pn];
        if p.health >= MAXHEALTH {
            return false;
        }
        p.health += num;
        if p.health > MAXHEALTH {
            p.health = MAXHEALTH;
        }
        let h = p.health;
        if let Some(mo) = p.mo {
            self.mo_mut(mo).health = h;
        }
        true
    }

    fn give_armor(&mut self, pn: usize, armortype: i32) -> bool {
        let p = &mut self.players[pn];
        let hits = armortype * 100;
        if p.armorpoints >= hits {
            return false;
        }
        p.armortype = armortype;
        p.armorpoints = hits;
        true
    }

    fn give_card(&mut self, pn: usize, card: usize) {
        let p = &mut self.players[pn];
        if p.cards[card] != 0 {
            return;
        }
        p.bonuscount = BONUSADD;
        p.cards[card] = 1;
    }

    fn give_power(&mut self, pn: usize, power: usize) -> bool {
        let p = &mut self.players[pn];
        match power {
            PW_INVULNERABILITY => {
                p.powers[power] = 30 * TICRATE;
                true
            }
            PW_INVISIBILITY => {
                p.powers[power] = 60 * TICRATE;
                if let Some(mo) = p.mo {
                    self.mo_mut(mo).flags |= info::MF_SHADOW;
                }
                true
            }
            PW_INFRARED => {
                p.powers[power] = 120 * TICRATE;
                true
            }
            PW_IRONFEET => {
                p.powers[power] = 60 * TICRATE;
                true
            }
            PW_STRENGTH => {
                self.give_body(pn, 100);
                self.players[pn].powers[power] = 1;
                true
            }
            _ => {
                if p.powers[power] != 0 {
                    return false;
                }
                p.powers[power] = 1;
                true
            }
        }
    }

    /// `P_TouchSpecialThing`.
    pub fn touch_special_thing(&mut self, special: usize, toucher: usize) {
        let s = self.mo(special).clone();
        let t = self.mo(toucher).clone();
        let delta = s.z.wrapping_sub(t.z);
        if delta > t.height || delta < -8 * FRACUNIT {
            return;
        }
        let mut sound = sounds::SFX_ITEMUP;
        let Some(pn) = t.player else {
            self.missing("P_TouchSpecialThing: toucher without player");
            return;
        };
        if t.health <= 0 {
            return;
        }
        let dropped = s.flags & info::MF_DROPPED != 0;
        let msg: &str;
        use info::*;
        match s.sprite {
            x if x == SPR_ARM1 => {
                if !self.give_armor(pn, 1) {
                    return;
                }
                msg = "GOTARMOR";
            }
            x if x == SPR_ARM2 => {
                if !self.give_armor(pn, 2) {
                    return;
                }
                msg = "GOTMEGA";
            }
            x if x == SPR_BON1 => {
                let p = &mut self.players[pn];
                p.health += 1;
                if p.health > 200 {
                    p.health = 200;
                }
                let h = p.health;
                if let Some(mo) = p.mo {
                    self.mo_mut(mo).health = h;
                }
                msg = "GOTHTHBONUS";
            }
            x if x == SPR_BON2 => {
                let p = &mut self.players[pn];
                p.armorpoints += 1;
                if p.armorpoints > 200 {
                    p.armorpoints = 200;
                }
                if p.armortype == 0 {
                    p.armortype = 1;
                }
                msg = "GOTARMBONUS";
            }
            x if x == SPR_SOUL => {
                let p = &mut self.players[pn];
                p.health += 100;
                if p.health > 200 {
                    p.health = 200;
                }
                let h = p.health;
                if let Some(mo) = p.mo {
                    self.mo_mut(mo).health = h;
                }
                msg = "GOTSUPER";
                sound = sounds::SFX_GETPOW;
            }
            x if x == SPR_MEGA => {
                if self.gamemode != GameMode::Commercial {
                    return;
                }
                self.players[pn].health = 200;
                if let Some(mo) = self.players[pn].mo {
                    self.mo_mut(mo).health = 200;
                }
                self.give_armor(pn, 2);
                msg = "GOTMSPHERE";
                sound = sounds::SFX_GETPOW;
            }
            x if x == SPR_BKEY || x == SPR_YKEY || x == SPR_RKEY || x == SPR_BSKU || x == SPR_YSKU || x == SPR_RSKU => {
                let card = if x == SPR_BKEY {
                    0
                } else if x == SPR_YKEY {
                    1
                } else if x == SPR_RKEY {
                    2
                } else if x == SPR_BSKU {
                    3
                } else if x == SPR_YSKU {
                    4
                } else {
                    5
                };
                if self.players[pn].cards[card] == 0 {
                    self.players[pn].message = Some("GOTKEY".into());
                }
                self.give_card(pn, card);
                if self.netgame {
                    return;
                }
                msg = "";
            }
            x if x == SPR_STIM => {
                if !self.give_body(pn, 10) {
                    return;
                }
                msg = "GOTSTIM";
            }
            x if x == SPR_MEDI => {
                if !self.give_body(pn, 25) {
                    return;
                }
                msg = "GOTMEDIKIT";
            }
            x if x == SPR_PINV || x == SPR_PSTR || x == SPR_PINS || x == SPR_SUIT || x == SPR_PMAP || x == SPR_PVIS => {
                let power = if x == SPR_PINV {
                    PW_INVULNERABILITY
                } else if x == SPR_PSTR {
                    PW_STRENGTH
                } else if x == SPR_PINS {
                    PW_INVISIBILITY
                } else if x == SPR_SUIT {
                    PW_IRONFEET
                } else if x == SPR_PMAP {
                    PW_ALLMAP
                } else {
                    PW_INFRARED
                };
                if !self.give_power(pn, power) {
                    return;
                }
                if x == SPR_PSTR && self.players[pn].readyweapon != WP_FIST {
                    self.players[pn].pendingweapon = WP_FIST;
                }
                msg = "GOTPOWER";
                sound = sounds::SFX_GETPOW;
            }
            x if x == SPR_CLIP => {
                if !self.give_ammo(pn, 0, if dropped { 0 } else { 1 }) {
                    return;
                }
                msg = "GOTCLIP";
            }
            x if x == SPR_AMMO => {
                if !self.give_ammo(pn, 0, 5) {
                    return;
                }
                msg = "GOTCLIPBOX";
            }
            x if x == SPR_ROCK => {
                if !self.give_ammo(pn, 3, 1) {
                    return;
                }
                msg = "GOTROCKET";
            }
            x if x == SPR_BROK => {
                if !self.give_ammo(pn, 3, 5) {
                    return;
                }
                msg = "GOTROCKBOX";
            }
            x if x == SPR_CELL => {
                if !self.give_ammo(pn, 2, 1) {
                    return;
                }
                msg = "GOTCELL";
            }
            x if x == SPR_CELP => {
                if !self.give_ammo(pn, 2, 5) {
                    return;
                }
                msg = "GOTCELLBOX";
            }
            x if x == SPR_SHEL => {
                if !self.give_ammo(pn, 1, 1) {
                    return;
                }
                msg = "GOTSHELLS";
            }
            x if x == SPR_SBOX => {
                if !self.give_ammo(pn, 1, 5) {
                    return;
                }
                msg = "GOTSHELLBOX";
            }
            x if x == SPR_BPAK => {
                if self.players[pn].backpack == 0 {
                    for i in 0..NUMAMMO {
                        self.players[pn].maxammo[i] *= 2;
                    }
                    self.players[pn].backpack = 1;
                }
                for i in 0..NUMAMMO {
                    self.give_ammo(pn, i as i32, 1);
                }
                msg = "GOTBACKPACK";
            }
            x if x == SPR_BFUG || x == SPR_MGUN || x == SPR_CSAW || x == SPR_LAUN || x == SPR_PLAS || x == SPR_SHOT || x == SPR_SGN2 => {
                let (w, d) = if x == SPR_BFUG {
                    (WP_BFG, false)
                } else if x == SPR_MGUN {
                    (WP_CHAINGUN, dropped)
                } else if x == SPR_CSAW {
                    (WP_CHAINSAW, false)
                } else if x == SPR_LAUN {
                    (WP_MISSILE, false)
                } else if x == SPR_PLAS {
                    (WP_PLASMA, false)
                } else if x == SPR_SHOT {
                    (WP_SHOTGUN, dropped)
                } else {
                    (WP_SUPERSHOTGUN, dropped)
                };
                if !self.give_weapon(pn, w, d) {
                    return;
                }
                msg = "GOTWEAPON";
                sound = sounds::SFX_WPNUP;
            }
            _ => {
                self.missing("P_SpecialThing: Unknown gettable thing");
                return;
            }
        }
        if !msg.is_empty() {
            self.players[pn].message = Some(msg.to_string());
        }
        if s.flags & info::MF_COUNTITEM != 0 {
            self.players[pn].itemcount += 1;
        }
        self.remove_mobj(special);
        self.players[pn].bonuscount += BONUSADD;
        if pn == self.consoleplayer {
            self.start_sound(SoundOrigin::None, sound);
        }
    }

    // ------------------------------------------------------------ weapons

    /// `P_CheckAmmo`.
    pub fn check_ammo(&mut self, pn: usize) -> bool {
        let p = &self.players[pn];
        let ammo = WEAPONINFO[p.readyweapon as usize].ammo;
        let count = if p.readyweapon == WP_BFG {
            40
        } else if p.readyweapon == WP_SUPERSHOTGUN {
            2
        } else {
            1
        };
        if ammo == AM_NOAMMO || p.ammo[ammo as usize] >= count {
            return true;
        }
        let commercial = self.gamemode == GameMode::Commercial;
        let shareware = self.gamemode == GameMode::Shareware;
        let p = &mut self.players[pn];
        loop {
            let has = |w: i32| p.weaponowned[w as usize] != 0;
            p.pendingweapon = if has(WP_PLASMA) && p.ammo[2] != 0 && !shareware {
                WP_PLASMA
            } else if has(WP_SUPERSHOTGUN) && p.ammo[1] > 2 && commercial {
                WP_SUPERSHOTGUN
            } else if has(WP_CHAINGUN) && p.ammo[0] != 0 {
                WP_CHAINGUN
            } else if has(WP_SHOTGUN) && p.ammo[1] != 0 {
                WP_SHOTGUN
            } else if p.ammo[0] != 0 {
                WP_PISTOL
            } else if has(WP_CHAINSAW) {
                WP_CHAINSAW
            } else if has(WP_MISSILE) && p.ammo[3] != 0 {
                WP_MISSILE
            } else if has(WP_BFG) && p.ammo[2] > 40 && !shareware {
                WP_BFG
            } else {
                WP_FIST
            };
            if p.pendingweapon != WP_NOCHANGE {
                break;
            }
        }
        let ds = WEAPONINFO[p.readyweapon as usize].downstate;
        self.set_psprite(pn, PS_WEAPON, ds);
        false
    }

    /// `P_FireWeapon`.
    pub fn fire_weapon(&mut self, pn: usize) {
        if !self.check_ammo(pn) {
            return;
        }
        let Some(mo) = self.players[pn].mo else { return };
        self.set_mobj_state(mo, info::S_PLAY_ATK1);
        let ns = WEAPONINFO[self.players[pn].readyweapon as usize].atkstate;
        self.set_psprite(pn, PS_WEAPON, ns);
        self.noise_alert(mo, mo);
    }

    /// `P_DropWeapon`.
    pub fn drop_weapon(&mut self, pn: usize) {
        let ds = WEAPONINFO[self.players[pn].readyweapon as usize].downstate;
        self.set_psprite(pn, PS_WEAPON, ds);
    }

    fn decrease_ammo(&mut self, pn: usize, ammonum: i32, amount: i32) {
        let p = &mut self.players[pn];
        if (ammonum as usize) < NUMAMMO {
            p.ammo[ammonum as usize] -= amount;
        } else {
            // DecreaseAmmo past the ammo array writes maxammo.
            let k = ammonum as usize - NUMAMMO;
            if k < NUMAMMO {
                p.maxammo[k] -= amount;
            }
        }
    }

    fn bullet_slope(&mut self, mo: usize) {
        let mut an = self.mo(mo).angle;
        self.bulletslope = self.aim_line_attack(mo, an, 16 * 64 * FRACUNIT);
        if self.pm.linetarget.is_none() {
            an = an.wrapping_add(1 << 26);
            self.bulletslope = self.aim_line_attack(mo, an, 16 * 64 * FRACUNIT);
            if self.pm.linetarget.is_none() {
                an = an.wrapping_sub(2 << 26);
                self.bulletslope = self.aim_line_attack(mo, an, 16 * 64 * FRACUNIT);
            }
        }
    }

    fn gun_shot(&mut self, mo: usize, accurate: bool) {
        let damage = 5 * (self.rnd.p_random() % 3 + 1);
        let mut angle = self.mo(mo).angle;
        if !accurate {
            let a = self.rnd.p_random();
            let b = self.rnd.p_random();
            angle = angle.wrapping_add(((a - b) << 18) as u32);
        }
        let s = self.bulletslope;
        self.line_attack(mo, angle, MISSILERANGE, s, damage);
    }

    /// The weapon action functions of p_pspr.c not in world.rs.
    pub fn weapon_action(&mut self, action: Action, pn: usize, position: usize) -> bool {
        let Some(mo) = self.players[pn].mo else { return true };
        let rw = self.players[pn].readyweapon;
        let wi = WEAPONINFO[rw as usize];
        match action {
            Action::ReFire => {
                let p = &self.players[pn];
                if p.cmd.buttons & BT_ATTACK != 0 && p.pendingweapon == WP_NOCHANGE && p.health != 0 {
                    self.players[pn].refire += 1;
                    self.fire_weapon(pn);
                } else {
                    self.players[pn].refire = 0;
                    self.check_ammo(pn);
                }
            }
            Action::CheckReload => {
                self.check_ammo(pn);
            }
            Action::GunFlash => {
                self.set_mobj_state(mo, info::S_PLAY_ATK2);
                self.set_psprite(pn, PS_FLASH, wi.flashstate);
            }
            Action::Punch => {
                let mut damage = (self.rnd.p_random() % 10 + 1) << 1;
                if self.players[pn].powers[PW_STRENGTH] != 0 {
                    damage *= 10;
                }
                let a = self.rnd.p_random();
                let b = self.rnd.p_random();
                let angle = self.mo(mo).angle.wrapping_add(((a - b) << 18) as u32);
                let slope = self.aim_line_attack(mo, angle, MELEERANGE);
                self.line_attack(mo, angle, MELEERANGE, slope, damage);
                if let Some(lt) = self.pm.linetarget {
                    self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_PUNCH);
                    let (m, t) = (self.mo(mo).clone(), self.mo(lt).clone());
                    self.mo_mut(mo).angle = point_to_angle2(m.x, m.y, t.x, t.y);
                }
            }
            Action::Saw => {
                let damage = 2 * (self.rnd.p_random() % 10 + 1);
                let a = self.rnd.p_random();
                let b = self.rnd.p_random();
                let angle = self.mo(mo).angle.wrapping_add(((a - b) << 18) as u32);
                let slope = self.aim_line_attack(mo, angle, MELEERANGE + 1);
                self.line_attack(mo, angle, MELEERANGE + 1, slope, damage);
                let Some(lt) = self.pm.linetarget else {
                    self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWFUL);
                    return true;
                };
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWHIT);
                let (m, t) = (self.mo(mo).clone(), self.mo(lt).clone());
                let angle = point_to_angle2(m.x, m.y, t.x, t.y);
                let mm = self.mo_mut(mo);
                if angle.wrapping_sub(mm.angle) > ANG180 {
                    if (angle.wrapping_sub(mm.angle) as i32) < -((ANG90 / 20) as i32) {
                        mm.angle = angle.wrapping_add(ANG90 / 21);
                    } else {
                        mm.angle = mm.angle.wrapping_sub(ANG90 / 20);
                    }
                } else if angle.wrapping_sub(mm.angle) > ANG90 / 20 {
                    mm.angle = angle.wrapping_sub(ANG90 / 21);
                } else {
                    mm.angle = mm.angle.wrapping_add(ANG90 / 20);
                }
                mm.flags |= info::MF_JUSTATTACKED;
            }
            Action::FireMissile => {
                self.decrease_ammo(pn, wi.ammo, 1);
                self.spawn_player_missile(mo, info::MT_ROCKET);
            }
            Action::FireBFG => {
                self.decrease_ammo(pn, wi.ammo, 40);
                self.spawn_player_missile(mo, info::MT_BFG);
            }
            Action::FirePlasma => {
                self.decrease_ammo(pn, wi.ammo, 1);
                let r = self.rnd.p_random() & 1;
                self.set_psprite(pn, PS_FLASH, wi.flashstate + r);
                self.spawn_player_missile(mo, info::MT_PLASMA);
            }
            Action::FirePistol => {
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_PISTOL);
                self.set_mobj_state(mo, info::S_PLAY_ATK2);
                self.decrease_ammo(pn, wi.ammo, 1);
                self.set_psprite(pn, PS_FLASH, wi.flashstate);
                self.bullet_slope(mo);
                let acc = self.players[pn].refire == 0;
                self.gun_shot(mo, acc);
            }
            Action::FireShotgun => {
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SHOTGN);
                self.set_mobj_state(mo, info::S_PLAY_ATK2);
                self.decrease_ammo(pn, wi.ammo, 1);
                self.set_psprite(pn, PS_FLASH, wi.flashstate);
                self.bullet_slope(mo);
                for _ in 0..7 {
                    self.gun_shot(mo, false);
                }
            }
            Action::FireShotgun2 => {
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DSHTGN);
                self.set_mobj_state(mo, info::S_PLAY_ATK2);
                self.decrease_ammo(pn, wi.ammo, 2);
                self.set_psprite(pn, PS_FLASH, wi.flashstate);
                self.bullet_slope(mo);
                for _ in 0..20 {
                    let damage = 5 * (self.rnd.p_random() % 3 + 1);
                    let a = self.rnd.p_random();
                    let b = self.rnd.p_random();
                    let angle = self.mo(mo).angle.wrapping_add(((a - b) << 19) as u32);
                    let c = self.rnd.p_random();
                    let d = self.rnd.p_random();
                    let slope = self.bulletslope.wrapping_add((c - d) << 5);
                    self.line_attack(mo, angle, MISSILERANGE, slope, damage);
                }
            }
            Action::FireCGun => {
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_PISTOL);
                if wi.ammo >= 0 && (wi.ammo as usize) < NUMAMMO && self.players[pn].ammo[wi.ammo as usize] == 0 {
                    return true;
                }
                self.set_mobj_state(mo, info::S_PLAY_ATK2);
                self.decrease_ammo(pn, wi.ammo, 1);
                let st = self.players[pn].psprites[position].state.unwrap_or(info::S_CHAIN1);
                self.set_psprite(pn, PS_FLASH, wi.flashstate + st - info::S_CHAIN1);
                self.bullet_slope(mo);
                let acc = self.players[pn].refire == 0;
                self.gun_shot(mo, acc);
            }
            Action::BFGsound => self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_BFG),
            Action::OpenShotgun2 => self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DBOPN),
            Action::LoadShotgun2 => self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DBLOAD),
            Action::CloseShotgun2 => {
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DBCLS);
                return self.weapon_action(Action::ReFire, pn, position);
            }
            _ => return false,
        }
        true
    }

    /// The death and pain action functions of map objects.
    pub fn thing_action(&mut self, action: Action, id: usize) -> bool {
        match action {
            Action::Explode => {
                let t = self.mo(id).target;
                self.radius_attack(id, t, 128);
            }
            Action::Scream => {
                let t = self.mo(id).type_;
                let ds = self.mobjinfo[t as usize].deathsound;
                let sound = match ds {
                    0 => return true,
                    s if s == sounds::SFX_PODTH1 || s == sounds::SFX_PODTH2 || s == sounds::SFX_PODTH3 => {
                        sounds::SFX_PODTH1 + self.rnd.p_random() % 3
                    }
                    s if s == sounds::SFX_BGDTH1 || s == sounds::SFX_BGDTH2 => sounds::SFX_BGDTH1 + self.rnd.p_random() % 2,
                    s => s,
                };
                if t == info::MT_SPIDER || t == info::MT_CYBORG {
                    self.start_sound(SoundOrigin::None, sound);
                } else {
                    self.start_sound(SoundOrigin::Mobj(id), sound);
                }
            }
            Action::XScream => self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_SLOP),
            Action::Fall => self.mo_mut(id).flags &= !info::MF_SOLID,
            Action::PlayerScream => {
                let mut sound = sounds::SFX_PLDETH;
                if self.gamemode == GameMode::Commercial && self.mo(id).health < -50 {
                    sound = sounds::SFX_PDIEHI;
                }
                self.start_sound(SoundOrigin::Mobj(id), sound);
            }
            Action::Pain => {
                let ps = self.mobjinfo[self.mo(id).type_ as usize].painsound;
                if ps != 0 {
                    self.start_sound(SoundOrigin::Mobj(id), ps);
                }
            }
            Action::BFGSpray => {
                let m = self.mo(id).clone();
                for i in 0..40u32 {
                    let an = m.angle.wrapping_sub(ANG90 / 2).wrapping_add((ANG90 / 40).wrapping_mul(i));
                    let Some(tg) = m.target else {
                        self.missing("A_BFGSpray without target");
                        return true;
                    };
                    self.aim_line_attack(tg, an, 16 * 64 * FRACUNIT);
                    let Some(lt) = self.pm.linetarget else { continue };
                    let l = self.mo(lt).clone();
                    self.spawn_mobj(l.x, l.y, l.z.wrapping_add(l.height >> 2), info::MT_EXTRABFG);
                    let mut damage = 0;
                    for _ in 0..15 {
                        damage += (self.rnd.p_random() & 7) + 1;
                    }
                    self.damage_mobj(lt, Some(tg), Some(tg), damage);
                }
            }
            _ => return false,
        }
        true
    }

    /// `P_DeathThink`.
    pub fn death_think(&mut self, pn: usize) {
        self.move_psprites_pub(pn);
        let p = &mut self.players[pn];
        if p.viewheight > 6 * FRACUNIT {
            p.viewheight -= FRACUNIT;
        }
        if p.viewheight < 6 * FRACUNIT {
            p.viewheight = 6 * FRACUNIT;
        }
        p.deltaviewheight = 0;
        let Some(mo) = p.mo else { return };
        let (z, fz) = {
            let m = self.mo(mo);
            (m.z, m.floorz)
        };
        self.set_onground(z <= fz);
        self.calc_height_pub(pn);
        let attacker = self.players[pn].attacker;
        if let Some(a) = attacker.filter(|&a| a != mo) {
            let (m, t) = (self.mo(mo).clone(), self.mo(a).clone());
            let angle = point_to_angle2(m.x, m.y, t.x, t.y);
            let delta = angle.wrapping_sub(m.angle);
            if delta < ANG5 || delta > ANG5.wrapping_neg() {
                self.mo_mut(mo).angle = angle;
                if self.players[pn].damagecount != 0 {
                    self.players[pn].damagecount -= 1;
                }
            } else if delta < ANG180 {
                self.mo_mut(mo).angle = m.angle.wrapping_add(ANG5);
            } else {
                self.mo_mut(mo).angle = m.angle.wrapping_sub(ANG5);
            }
        } else if self.players[pn].damagecount != 0 {
            self.players[pn].damagecount -= 1;
        }
        if self.players[pn].cmd.buttons & BT_USE != 0 {
            self.players[pn].playerstate = PST_REBORN;
        }
    }

    /// The weapon-change part of `P_PlayerThink`.
    pub fn weapon_change(&mut self, pn: usize) {
        let buttons = self.players[pn].cmd.buttons;
        if buttons & BT_CHANGE == 0 {
            return;
        }
        let commercial = self.gamemode == GameMode::Commercial;
        let shareware = self.gamemode == GameMode::Shareware;
        let p = &mut self.players[pn];
        let mut newweapon = i32::from((buttons & BT_WEAPONMASK) >> BT_WEAPONSHIFT);
        if newweapon == WP_FIST
            && p.weaponowned[WP_CHAINSAW as usize] != 0
            && !(p.readyweapon == WP_CHAINSAW && p.powers[PW_STRENGTH] != 0)
        {
            newweapon = WP_CHAINSAW;
        }
        if commercial && newweapon == WP_SHOTGUN && p.weaponowned[WP_SUPERSHOTGUN as usize] != 0 && p.readyweapon != WP_SUPERSHOTGUN {
            newweapon = WP_SUPERSHOTGUN;
        }
        if p.weaponowned[newweapon as usize] != 0
            && newweapon != p.readyweapon
            && ((newweapon != WP_PLASMA && newweapon != WP_BFG) || !shareware)
        {
            p.pendingweapon = newweapon;
        }
    }

    /// The damage of `P_PlayerInSpecialSector`.
    pub fn sector_damage(&mut self, mo: usize, damage: i32) {
        self.damage_mobj(mo, None, None, damage);
    }
}

#[allow(dead_code)]
const _UNUSED: (usize, usize, i32) = (FINEANGLES, FINEMASK, FRACBITS);
