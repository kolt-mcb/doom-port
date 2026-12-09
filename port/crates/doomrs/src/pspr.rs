//! Weapon sprites and weapon actions: p_pspr.c (and the super shotgun
//! actions p_enemy.c holds).

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info::{self, Action};
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANG90, FINEANGLES, FINEMASK};
use crate::world::*;

/// `MISSILERANGE` of p_local.h.
pub const MISSILERANGE: Fixed = 32 * 64 * FRACUNIT;
/// `deh_bfg_cells_per_shot`.
pub const BFG_CELLS_PER_SHOT: i32 = 40;

impl World {
    fn player_mo(&self, pn: usize) -> usize {
        self.players[pn].mo.expect("player has a mobj")
    }

    /// `P_Random() - P_Random()`, left operand first (as the reference's
    /// compiler evaluates it).
    pub(crate) fn p_sub_random(&mut self) -> i32 {
        let a = self.rnd.p_random();
        let b = self.rnd.p_random();
        a - b
    }

    /// `P_SetPsprite`.
    pub(crate) fn set_psprite(&mut self, pn: usize, position: usize, mut stnum: i32) {
        loop {
            if stnum == 0 {
                // object removed itself
                self.players[pn].psprites[position].state = None;
                break;
            }
            let state = self.states[stnum as usize];
            {
                let psp = &mut self.players[pn].psprites[position];
                psp.state = Some(stnum);
                psp.tics = state.tics; // could be 0
                if state.misc1 != 0 {
                    // coordinate set
                    psp.sx = state.misc1 << FRACBITS;
                    psp.sy = state.misc2 << FRACBITS;
                }
            }
            // Call action routine.
            // Modified handling.
            if state.action != Action::None {
                self.psprite_action(state.action, pn, position);
                if self.players[pn].psprites[position].state.is_none() {
                    break;
                }
            }
            let cur = self.players[pn].psprites[position].state.expect("psprite state set");
            stnum = self.states[cur as usize].nextstate;
            if self.players[pn].psprites[position].tics != 0 {
                break;
            }
        }
    }

    /// The weapon action of a psprite state.
    pub(crate) fn psprite_action(&mut self, action: Action, pn: usize, position: usize) {
        match action {
            Action::Light0 => self.players[pn].extralight = 0,
            Action::Light1 => self.players[pn].extralight = 1,
            Action::Light2 => self.players[pn].extralight = 2,
            Action::WeaponReady => self.a_weapon_ready(pn, position),
            Action::Lower => self.a_lower(pn, position),
            Action::Raise => self.a_raise(pn, position),
            Action::Punch => self.a_punch(pn),
            Action::ReFire => self.a_refire(pn),
            Action::FirePistol => self.a_fire_pistol(pn),
            Action::FireShotgun => self.a_fire_shotgun(pn),
            Action::FireShotgun2 => self.a_fire_shotgun2(pn),
            Action::CheckReload => {
                self.check_ammo(pn);
            }
            Action::OpenShotgun2 => {
                let mo = self.player_mo(pn);
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DBOPN);
            }
            Action::LoadShotgun2 => {
                let mo = self.player_mo(pn);
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DBLOAD);
            }
            Action::CloseShotgun2 => {
                let mo = self.player_mo(pn);
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DBCLS);
                self.a_refire(pn);
            }
            Action::FireCGun => self.a_fire_cgun(pn, position),
            Action::GunFlash => self.a_gun_flash(pn),
            Action::FireMissile => {
                self.decrease_ammo(pn, WEAPONINFO[self.players[pn].readyweapon as usize].ammo, 1);
                let mo = self.player_mo(pn);
                self.spawn_player_missile(mo, info::MT_ROCKET);
            }
            Action::Saw => self.a_saw(pn),
            Action::FirePlasma => {
                self.decrease_ammo(pn, WEAPONINFO[self.players[pn].readyweapon as usize].ammo, 1);
                let flash = WEAPONINFO[self.players[pn].readyweapon as usize].flashstate;
                let r = self.rnd.p_random() & 1;
                self.set_psprite(pn, PS_FLASH, flash + r);
                let mo = self.player_mo(pn);
                self.spawn_player_missile(mo, info::MT_PLASMA);
            }
            Action::BFGsound => {
                let mo = self.player_mo(pn);
                self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_BFG);
            }
            Action::FireBFG => {
                self.decrease_ammo(pn, WEAPONINFO[self.players[pn].readyweapon as usize].ammo, BFG_CELLS_PER_SHOT);
                let mo = self.player_mo(pn);
                self.spawn_player_missile(mo, info::MT_BFG);
            }
            other => self.missing(&format!("weapon action {other:?}")),
        }
    }

    /// `P_BringUpWeapon`.
    pub(crate) fn bring_up_weapon(&mut self, pn: usize) {
        let p = &mut self.players[pn];
        if p.pendingweapon == WP_NOCHANGE {
            p.pendingweapon = p.readyweapon;
        }
        let pending = p.pendingweapon;
        if pending == WP_CHAINSAW {
            let mo = self.player_mo(pn);
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWUP);
        }
        let newstate = WEAPONINFO[pending as usize].upstate;
        let p = &mut self.players[pn];
        p.pendingweapon = WP_NOCHANGE;
        p.psprites[PS_WEAPON].sy = WEAPONBOTTOM;
        self.set_psprite(pn, PS_WEAPON, newstate);
    }

    /// `P_CheckAmmo`: true if there is enough ammo to shoot; if not,
    /// selects the next weapon to use.
    pub(crate) fn check_ammo(&mut self, pn: usize) -> bool {
        let gamemode = self.gamemode;
        let p = &mut self.players[pn];
        let ammo = WEAPONINFO[p.readyweapon as usize].ammo;
        // Minimal amount for one shot varies.
        let count = if p.readyweapon == WP_BFG {
            BFG_CELLS_PER_SHOT
        } else if p.readyweapon == WP_SUPERSHOTGUN {
            2 // Double barrel.
        } else {
            1 // Regular.
        };
        // Some do not need ammunition anyway.
        // Return if current ammunition sufficient.
        if ammo == AM_NOAMMO || p.ammo[ammo as usize] >= count {
            return true;
        }
        // Out of ammo, pick a weapon to change to.
        // Preferences are set here.
        const AM_SHELL: usize = 1;
        const AM_CELL: usize = 2;
        const AM_MISL: usize = 3;
        let wo = p.weaponowned;
        let am = p.ammo;
        let owned = |w: i32| wo[w as usize] != 0;
        p.pendingweapon = if owned(WP_PLASMA) && am[AM_CELL] != 0 && gamemode != GameMode::Shareware {
            WP_PLASMA
        } else if owned(WP_SUPERSHOTGUN) && am[AM_SHELL] > 2 && gamemode == GameMode::Commercial {
            WP_SUPERSHOTGUN
        } else if owned(WP_CHAINGUN) && am[AM_CLIP] != 0 {
            WP_CHAINGUN
        } else if owned(WP_SHOTGUN) && am[AM_SHELL] != 0 {
            WP_SHOTGUN
        } else if am[AM_CLIP] != 0 {
            WP_PISTOL
        } else if owned(WP_CHAINSAW) {
            WP_CHAINSAW
        } else if owned(WP_MISSILE) && am[AM_MISL] != 0 {
            WP_MISSILE
        } else if owned(WP_BFG) && am[AM_CELL] > 40 && gamemode != GameMode::Shareware {
            WP_BFG
        } else {
            // If everything fails.
            WP_FIST
        };
        // Now set appropriate weapon overlay.
        let down = WEAPONINFO[self.players[pn].readyweapon as usize].downstate;
        self.set_psprite(pn, PS_WEAPON, down);
        false
    }

    /// `P_FireWeapon`.
    pub(crate) fn fire_weapon(&mut self, pn: usize) {
        if !self.check_ammo(pn) {
            return;
        }
        let mo = self.player_mo(pn);
        self.set_mobj_state(mo, info::S_PLAY_ATK1);
        let newstate = WEAPONINFO[self.players[pn].readyweapon as usize].atkstate;
        self.set_psprite(pn, PS_WEAPON, newstate);
        self.noise_alert(mo, mo);
    }

    /// `P_DropWeapon`: player died, so put the weapon away.
    pub(crate) fn drop_weapon(&mut self, pn: usize) {
        let down = WEAPONINFO[self.players[pn].readyweapon as usize].downstate;
        self.set_psprite(pn, PS_WEAPON, down);
    }

    /// `A_WeaponReady`.
    pub(crate) fn a_weapon_ready(&mut self, pn: usize, position: usize) {
        let mo = self.player_mo(pn);
        // get out of attack state
        let st = self.mo(mo).state;
        if st == info::S_PLAY_ATK1 || st == info::S_PLAY_ATK2 {
            self.set_mobj_state(mo, info::S_PLAY);
        }
        if self.players[pn].readyweapon == WP_CHAINSAW
            && self.players[pn].psprites[position].state == Some(info::S_SAW)
        {
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWIDL);
        }
        // check for change
        //  if player is dead, put the weapon away
        let p = &self.players[pn];
        if p.pendingweapon != WP_NOCHANGE || p.health == 0 {
            // change weapon
            //  (pending weapon should allready be validated)
            let newstate = WEAPONINFO[p.readyweapon as usize].downstate;
            self.set_psprite(pn, PS_WEAPON, newstate);
            return;
        }
        // check for fire
        //  the missile launcher and bfg do not auto fire
        if p.cmd.buttons & BT_ATTACK != 0 {
            if p.attackdown == 0 || (p.readyweapon != WP_MISSILE && p.readyweapon != WP_BFG) {
                self.players[pn].attackdown = 1;
                self.fire_weapon(pn);
                return;
            }
        } else {
            self.players[pn].attackdown = 0;
        }
        // bob the weapon based on movement speed
        let leveltime = self.leveltime;
        let p = &mut self.players[pn];
        let mut angle = (128i32.wrapping_mul(leveltime) as usize) & FINEMASK;
        p.psprites[position].sx = FRACUNIT.wrapping_add(fixed_mul(p.bob, finecosine(angle)));
        angle &= FINEANGLES / 2 - 1;
        p.psprites[position].sy = WEAPONTOP.wrapping_add(fixed_mul(p.bob, finesine(angle)));
    }

    /// `A_ReFire`: the player can re-fire the weapon without lowering it
    /// entirely.
    pub(crate) fn a_refire(&mut self, pn: usize) {
        // check for fire
        //  (if a weaponchange is pending, let it go through instead)
        let p = &self.players[pn];
        if p.cmd.buttons & BT_ATTACK != 0 && p.pendingweapon == WP_NOCHANGE && p.health != 0 {
            self.players[pn].refire += 1;
            self.fire_weapon(pn);
        } else {
            self.players[pn].refire = 0;
            self.check_ammo(pn);
        }
    }

    /// `A_Lower`.
    pub(crate) fn a_lower(&mut self, pn: usize, position: usize) {
        let p = &mut self.players[pn];
        p.psprites[position].sy = p.psprites[position].sy.wrapping_add(LOWERSPEED);
        // Is already down.
        if p.psprites[position].sy < WEAPONBOTTOM {
            return;
        }
        // Player is dead.
        if p.playerstate == PST_DEAD {
            p.psprites[position].sy = WEAPONBOTTOM;
            // don't bring weapon back up
            return;
        }
        // The old weapon has been lowered off the screen,
        // so change the weapon and start raising it
        if p.health == 0 {
            // Player is dead, so keep the weapon off screen.
            self.set_psprite(pn, PS_WEAPON, info::S_NULL);
            return;
        }
        p.readyweapon = p.pendingweapon;
        self.bring_up_weapon(pn);
    }

    /// `A_Raise`.
    pub(crate) fn a_raise(&mut self, pn: usize, position: usize) {
        let p = &mut self.players[pn];
        p.psprites[position].sy = p.psprites[position].sy.wrapping_sub(RAISESPEED);
        if p.psprites[position].sy > WEAPONTOP {
            return;
        }
        p.psprites[position].sy = WEAPONTOP;
        // The weapon has been raised all the way,
        //  so change to the ready state.
        let newstate = WEAPONINFO[p.readyweapon as usize].readystate;
        self.set_psprite(pn, PS_WEAPON, newstate);
    }

    /// `A_GunFlash`.
    fn a_gun_flash(&mut self, pn: usize) {
        let mo = self.player_mo(pn);
        self.set_mobj_state(mo, info::S_PLAY_ATK2);
        let flash = WEAPONINFO[self.players[pn].readyweapon as usize].flashstate;
        self.set_psprite(pn, PS_FLASH, flash);
    }

    /// `A_Punch`.
    fn a_punch(&mut self, pn: usize) {
        let mut damage = (self.rnd.p_random() % 10 + 1) << 1;
        if self.players[pn].powers[PW_STRENGTH] != 0 {
            damage *= 10;
        }
        let mo = self.player_mo(pn);
        let mut angle = self.mo(mo).angle;
        angle = angle.wrapping_add((self.p_sub_random() << 18) as u32);
        let slope = self.aim_line_attack(mo, angle, MELEERANGE);
        self.line_attack(mo, angle, MELEERANGE, slope, damage);
        // turn to face target
        if let Some(t) = self.mv.linetarget {
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_PUNCH);
            let (tx, ty) = (self.mo(t).x, self.mo(t).y);
            let m = self.mo_mut(mo);
            m.angle = point_to_angle2(m.x, m.y, tx, ty);
        }
    }

    /// `A_Saw`.
    fn a_saw(&mut self, pn: usize) {
        let damage = 2 * (self.rnd.p_random() % 10 + 1);
        let mo = self.player_mo(pn);
        let mut angle = self.mo(mo).angle;
        angle = angle.wrapping_add((self.p_sub_random() << 18) as u32);
        // use meleerange + 1 se the puff doesn't skip the flash
        let slope = self.aim_line_attack(mo, angle, MELEERANGE + 1);
        self.line_attack(mo, angle, MELEERANGE + 1, slope, damage);
        let Some(t) = self.mv.linetarget else {
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWFUL);
            return;
        };
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWHIT);
        // turn to face target
        let (tx, ty) = (self.mo(t).x, self.mo(t).y);
        let m = self.mo_mut(mo);
        let angle = point_to_angle2(m.x, m.y, tx, ty);
        if angle.wrapping_sub(m.angle) > ANG180 {
            if (angle.wrapping_sub(m.angle) as i32) < -((ANG90 / 20) as i32) {
                m.angle = angle.wrapping_add(ANG90 / 21);
            } else {
                m.angle = m.angle.wrapping_sub(ANG90 / 20);
            }
        } else if angle.wrapping_sub(m.angle) > ANG90 / 20 {
            m.angle = angle.wrapping_sub(ANG90 / 21);
        } else {
            m.angle = m.angle.wrapping_add(ANG90 / 20);
        }
        m.flags |= info::MF_JUSTATTACKED;
    }

    /// `DecreaseAmmo`: an ammo type past the ammo array lowers `maxammo`,
    /// as the original's unchecked index does.
    fn decrease_ammo(&mut self, pn: usize, ammonum: i32, amount: i32) {
        let p = &mut self.players[pn];
        if (ammonum as usize) < NUMAMMO {
            p.ammo[ammonum as usize] = p.ammo[ammonum as usize].wrapping_sub(amount);
        } else {
            let i = ammonum as usize - NUMAMMO;
            p.maxammo[i] = p.maxammo[i].wrapping_sub(amount);
        }
    }

    /// `P_BulletSlope`: returns `bulletslope`.
    fn bullet_slope(&mut self, mo: usize) -> Fixed {
        // see which target is to be aimed at
        let mut an = self.mo(mo).angle;
        let mut slope = self.aim_line_attack(mo, an, 16 * 64 * FRACUNIT);
        if self.mv.linetarget.is_none() {
            an = an.wrapping_add(1 << 26);
            slope = self.aim_line_attack(mo, an, 16 * 64 * FRACUNIT);
            if self.mv.linetarget.is_none() {
                an = an.wrapping_sub(2 << 26);
                slope = self.aim_line_attack(mo, an, 16 * 64 * FRACUNIT);
            }
        }
        slope
    }

    /// `P_GunShot`.
    fn gun_shot(&mut self, mo: usize, accurate: bool, bulletslope: Fixed) {
        let damage = 5 * (self.rnd.p_random() % 3 + 1);
        let mut angle = self.mo(mo).angle;
        if !accurate {
            angle = angle.wrapping_add((self.p_sub_random() << 18) as u32);
        }
        self.line_attack(mo, angle, MISSILERANGE, bulletslope, damage);
    }

    /// `A_FirePistol`.
    fn a_fire_pistol(&mut self, pn: usize) {
        let mo = self.player_mo(pn);
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_PISTOL);
        self.set_mobj_state(mo, info::S_PLAY_ATK2);
        let wi = WEAPONINFO[self.players[pn].readyweapon as usize];
        self.decrease_ammo(pn, wi.ammo, 1);
        self.set_psprite(pn, PS_FLASH, wi.flashstate);
        let slope = self.bullet_slope(mo);
        let accurate = self.players[pn].refire == 0;
        self.gun_shot(mo, accurate, slope);
    }

    /// `A_FireShotgun`.
    fn a_fire_shotgun(&mut self, pn: usize) {
        let mo = self.player_mo(pn);
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SHOTGN);
        self.set_mobj_state(mo, info::S_PLAY_ATK2);
        let wi = WEAPONINFO[self.players[pn].readyweapon as usize];
        self.decrease_ammo(pn, wi.ammo, 1);
        self.set_psprite(pn, PS_FLASH, wi.flashstate);
        let slope = self.bullet_slope(mo);
        for _ in 0..7 {
            self.gun_shot(mo, false, slope);
        }
    }

    /// `A_FireShotgun2`.
    fn a_fire_shotgun2(&mut self, pn: usize) {
        let mo = self.player_mo(pn);
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_DSHTGN);
        self.set_mobj_state(mo, info::S_PLAY_ATK2);
        let wi = WEAPONINFO[self.players[pn].readyweapon as usize];
        self.decrease_ammo(pn, wi.ammo, 2);
        self.set_psprite(pn, PS_FLASH, wi.flashstate);
        let slope = self.bullet_slope(mo);
        for _ in 0..20 {
            let damage = 5 * (self.rnd.p_random() % 3 + 1);
            let mut angle = self.mo(mo).angle;
            angle = angle.wrapping_add((self.p_sub_random() << 19) as u32);
            let s = slope.wrapping_add(self.p_sub_random() << 5);
            self.line_attack(mo, angle, MISSILERANGE, s, damage);
        }
    }

    /// `A_FireCGun`.
    fn a_fire_cgun(&mut self, pn: usize, position: usize) {
        let mo = self.player_mo(pn);
        self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_PISTOL);
        let wi = WEAPONINFO[self.players[pn].readyweapon as usize];
        if self.players[pn].ammo[wi.ammo as usize] == 0 {
            return;
        }
        self.set_mobj_state(mo, info::S_PLAY_ATK2);
        self.decrease_ammo(pn, wi.ammo, 1);
        let cur = self.players[pn].psprites[position].state.expect("psprite state set");
        self.set_psprite(pn, PS_FLASH, wi.flashstate + cur - info::S_CHAIN1);
        let slope = self.bullet_slope(mo);
        let accurate = self.players[pn].refire == 0;
        self.gun_shot(mo, accurate, slope);
    }

    /// `A_BFGSpray`: spawn a BFG explosion on every monster in view.
    pub(crate) fn a_bfg_spray(&mut self, mo: usize) {
        let target = self.mo(mo).target;
        // offset angles from its attack angle
        for i in 0..40u32 {
            let an = self.mo(mo).angle.wrapping_sub(ANG90 / 2).wrapping_add((ANG90 / 40).wrapping_mul(i));
            // mo->target is the originator (player)
            //  of the missile
            let src = target.expect("BFG ball has an originator");
            self.aim_line_attack(src, an, 16 * 64 * FRACUNIT);
            let Some(lt) = self.mv.linetarget else { continue };
            let (x, y, z, h) = {
                let t = self.mo(lt);
                (t.x, t.y, t.z, t.height)
            };
            self.spawn_mobj(x, y, z.wrapping_add(h >> 2), info::MT_EXTRABFG);
            let mut damage = 0;
            for _ in 0..15 {
                damage += (self.rnd.p_random() & 7) + 1;
            }
            self.damage_mobj(lt, target, target, damage);
        }
    }

    /// `P_SetupPsprites`.
    pub(crate) fn setup_psprites(&mut self, pn: usize) {
        let p = &mut self.players[pn];
        // remove all psprites
        for psp in p.psprites.iter_mut() {
            psp.state = None;
        }
        // spawn the gun
        p.pendingweapon = p.readyweapon;
        self.bring_up_weapon(pn);
    }

    /// `P_MovePsprites`.
    pub(crate) fn move_psprites(&mut self, pn: usize) {
        for i in 0..NUMPSPRITES {
            // a null state means not active
            if self.players[pn].psprites[i].state.is_some() {
                // drop tic count and possibly change state
                // a -1 tic count never changes
                if self.players[pn].psprites[i].tics != -1 {
                    self.players[pn].psprites[i].tics -= 1;
                    if self.players[pn].psprites[i].tics == 0 {
                        let st = self.players[pn].psprites[i].state.expect("checked");
                        let next = self.states[st as usize].nextstate;
                        self.set_psprite(pn, i, next);
                    }
                }
            }
        }
        let p = &mut self.players[pn];
        p.psprites[PS_FLASH].sx = p.psprites[PS_WEAPON].sx;
        p.psprites[PS_FLASH].sy = p.psprites[PS_WEAPON].sy;
    }
}
