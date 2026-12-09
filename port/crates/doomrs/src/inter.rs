//! Picking things up, damage and death: p_inter.c.

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, FRACUNIT};
use crate::info;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANGLETOFINESHIFT};
use crate::world::*;

const BONUSADD: i32 = 6;
const MAXHEALTH: i32 = 100;
const BASETHRESHOLD: i32 = 100;

const INVULNTICS: i32 = 30 * TICRATE;
const INVISTICS: i32 = 60 * TICRATE;
const INFRATICS: i32 = 120 * TICRATE;
const IRONTICS: i32 = 60 * TICRATE;

const PW_ALLMAP: usize = 4;

// deh_misc.h defaults
const DEH_MAX_HEALTH: i32 = 200;
const DEH_MAX_ARMOR: i32 = 200;
const DEH_GREEN_ARMOR_CLASS: i32 = 1;
const DEH_BLUE_ARMOR_CLASS: i32 = 2;
const DEH_MAX_SOULSPHERE: i32 = 200;
const DEH_SOULSPHERE_HEALTH: i32 = 100;
const DEH_MEGASPHERE_HEALTH: i32 = 200;

/// `clipammo` of p_inter.c.
pub const CLIPAMMO: [i32; NUMAMMO] = [10, 4, 20, 1];

const AM_SHELL: i32 = 1;
const AM_CELL: i32 = 2;
const AM_MISL: i32 = 3;

// card_t
const IT_BLUECARD: usize = 0;
const IT_YELLOWCARD: usize = 1;
const IT_REDCARD: usize = 2;
const IT_BLUESKULL: usize = 3;
const IT_YELLOWSKULL: usize = 4;
const IT_REDSKULL: usize = 5;

impl World {
    fn set_message(&mut self, pn: usize, msg: &str) {
        self.players[pn].message = Some(msg.to_string());
    }

    /// `P_GiveAmmo`: `num` is the number of clip loads, not the individual
    /// count (0 = 1/2 clip). Returns false if the ammo can't be picked up
    /// at all.
    pub fn give_ammo(&mut self, pn: usize, ammo: i32, mut num: i32) -> bool {
        if ammo == AM_NOAMMO {
            return false;
        }
        if ammo > NUMAMMO as i32 {
            self.missing(&format!("P_GiveAmmo: bad type {ammo}"));
            return false;
        }
        let skill = self.gameskill;
        let p = &mut self.players[pn];
        let a = ammo as usize;
        // (ammo == NUMAMMO reads past the arrays in the original; no
        // caller passes it.)
        if p.ammo[a] == p.maxammo[a] {
            return false;
        }
        if num != 0 {
            num *= CLIPAMMO[a];
        } else {
            num = CLIPAMMO[a] / 2;
        }
        if skill == SK_BABY || skill == SK_NIGHTMARE {
            // give double ammo in trainer mode,
            // you'll need in nightmare
            num <<= 1;
        }
        let oldammo = p.ammo[a];
        p.ammo[a] += num;
        if p.ammo[a] > p.maxammo[a] {
            p.ammo[a] = p.maxammo[a];
        }
        // If non zero ammo,
        // don't change up weapons,
        // player was lower on purpose.
        if oldammo != 0 {
            return true;
        }
        // We were down to zero,
        // so select a new weapon.
        // Preferences are not user selectable.
        match ammo {
            0 => {
                if p.readyweapon == WP_FIST {
                    if p.weaponowned[WP_CHAINGUN as usize] != 0 {
                        p.pendingweapon = WP_CHAINGUN;
                    } else {
                        p.pendingweapon = WP_PISTOL;
                    }
                }
            }
            AM_SHELL => {
                if (p.readyweapon == WP_FIST || p.readyweapon == WP_PISTOL)
                    && p.weaponowned[WP_SHOTGUN as usize] != 0
                {
                    p.pendingweapon = WP_SHOTGUN;
                }
            }
            AM_CELL => {
                if (p.readyweapon == WP_FIST || p.readyweapon == WP_PISTOL)
                    && p.weaponowned[WP_PLASMA as usize] != 0
                {
                    p.pendingweapon = WP_PLASMA;
                }
            }
            AM_MISL => {
                if p.readyweapon == WP_FIST && p.weaponowned[WP_MISSILE as usize] != 0 {
                    p.pendingweapon = WP_MISSILE;
                }
            }
            _ => {}
        }
        true
    }

    /// `P_GiveWeapon`.
    pub fn give_weapon(&mut self, pn: usize, weapon: i32, dropped: bool) -> bool {
        let w = weapon as usize;
        if self.netgame && self.deathmatch != 2 && !dropped {
            // leave placed weapons forever on net games
            if self.players[pn].weaponowned[w] != 0 {
                return false;
            }
            self.players[pn].bonuscount += BONUSADD;
            self.players[pn].weaponowned[w] = 1;
            let n = if self.deathmatch != 0 { 5 } else { 2 };
            self.give_ammo(pn, WEAPONINFO[w].ammo, n);
            self.players[pn].pendingweapon = weapon;
            if pn == self.consoleplayer {
                self.start_sound(SoundOrigin::None, sounds::SFX_WPNUP);
            }
            return false;
        }
        let gaveammo = if WEAPONINFO[w].ammo != AM_NOAMMO {
            // give one clip with a dropped weapon,
            // two clips with a found weapon
            self.give_ammo(pn, WEAPONINFO[w].ammo, if dropped { 1 } else { 2 })
        } else {
            false
        };
        let p = &mut self.players[pn];
        let gaveweapon = if p.weaponowned[w] != 0 {
            false
        } else {
            p.weaponowned[w] = 1;
            p.pendingweapon = weapon;
            true
        };
        gaveweapon || gaveammo
    }

    /// `P_GiveBody`: false if the body isn't needed at all.
    pub fn give_body(&mut self, pn: usize, num: i32) -> bool {
        let p = &mut self.players[pn];
        if p.health >= MAXHEALTH {
            return false;
        }
        p.health += num;
        if p.health > MAXHEALTH {
            p.health = MAXHEALTH;
        }
        let h = p.health;
        let mo = p.mo.expect("player has a mobj");
        self.mo_mut(mo).health = h;
        true
    }

    /// `P_GiveArmor`: false if the armor is worse than the current armor.
    pub fn give_armor(&mut self, pn: usize, armortype: i32) -> bool {
        let p = &mut self.players[pn];
        let hits = armortype * 100;
        if p.armorpoints >= hits {
            return false; // don't pick up
        }
        p.armortype = armortype;
        p.armorpoints = hits;
        true
    }

    /// `P_GiveCard`.
    pub fn give_card(&mut self, pn: usize, card: usize) {
        let p = &mut self.players[pn];
        if p.cards[card] != 0 {
            return;
        }
        p.bonuscount = BONUSADD;
        p.cards[card] = 1;
    }

    /// `P_GivePower`.
    pub fn give_power(&mut self, pn: usize, power: usize) -> bool {
        if power == PW_INVULNERABILITY {
            self.players[pn].powers[power] = INVULNTICS;
            return true;
        }
        if power == PW_INVISIBILITY {
            self.players[pn].powers[power] = INVISTICS;
            let mo = self.players[pn].mo.expect("player has a mobj");
            self.mo_mut(mo).flags |= info::MF_SHADOW;
            return true;
        }
        if power == PW_INFRARED {
            self.players[pn].powers[power] = INFRATICS;
            return true;
        }
        if power == PW_IRONFEET {
            self.players[pn].powers[power] = IRONTICS;
            return true;
        }
        if power == PW_STRENGTH {
            self.give_body(pn, 100);
            self.players[pn].powers[power] = 1;
            return true;
        }
        if self.players[pn].powers[power] != 0 {
            return false; // already got it
        }
        self.players[pn].powers[power] = 1;
        true
    }

    /// `P_TouchSpecialThing`.
    pub fn touch_special_thing(&mut self, special: usize, toucher: usize) {
        let (sz, ssprite, sflags) = {
            let s = self.mo(special);
            (s.z, s.sprite, s.flags)
        };
        let (tz, theight, thealth, tplayer) = {
            let t = self.mo(toucher);
            (t.z, t.height, t.health, t.player)
        };
        let delta = sz.wrapping_sub(tz);
        if delta > theight || delta < -8 * FRACUNIT {
            // out of reach
            return;
        }
        let mut sound = sounds::SFX_ITEMUP;
        let pn = tplayer.expect("only players pick things up");
        // Dead thing touching.
        // Can happen with a sliding player corpse.
        if thealth <= 0 {
            return;
        }
        let dropped = sflags & info::MF_DROPPED != 0;
        // Identify by sprite.
        match ssprite {
            // armor
            info::SPR_ARM1 => {
                if !self.give_armor(pn, DEH_GREEN_ARMOR_CLASS) {
                    return;
                }
                self.set_message(pn, "Picked up the armor.");
            }
            info::SPR_ARM2 => {
                if !self.give_armor(pn, DEH_BLUE_ARMOR_CLASS) {
                    return;
                }
                self.set_message(pn, "Picked up the MegaArmor!");
            }
            // bonus items
            info::SPR_BON1 => {
                let p = &mut self.players[pn];
                p.health += 1; // can go over 100%
                if p.health > DEH_MAX_HEALTH {
                    p.health = DEH_MAX_HEALTH;
                }
                let h = p.health;
                self.mo_mut(toucher).health = h;
                self.set_message(pn, "Picked up a health bonus.");
            }
            info::SPR_BON2 => {
                let p = &mut self.players[pn];
                p.armorpoints += 1; // can go over 100%
                if p.armorpoints > DEH_MAX_ARMOR {
                    p.armorpoints = DEH_MAX_ARMOR;
                }
                // deh_green_armor_class only applies to the green armor shirt;
                // for the armor helmets, armortype 1 is always used.
                if p.armortype == 0 {
                    p.armortype = 1;
                }
                self.set_message(pn, "Picked up an armor bonus.");
            }
            info::SPR_SOUL => {
                let p = &mut self.players[pn];
                p.health += DEH_SOULSPHERE_HEALTH;
                if p.health > DEH_MAX_SOULSPHERE {
                    p.health = DEH_MAX_SOULSPHERE;
                }
                let h = p.health;
                self.mo_mut(toucher).health = h;
                self.set_message(pn, "Supercharge!");
                sound = sounds::SFX_GETPOW;
            }
            info::SPR_MEGA => {
                if self.gamemode != GameMode::Commercial {
                    return;
                }
                self.players[pn].health = DEH_MEGASPHERE_HEALTH;
                self.mo_mut(toucher).health = DEH_MEGASPHERE_HEALTH;
                // We always give armor type 2 for the megasphere; dehacked only
                // affects the MegaArmor.
                self.give_armor(pn, 2);
                self.set_message(pn, "MegaSphere!");
                sound = sounds::SFX_GETPOW;
            }
            // cards
            // leave cards for everyone
            info::SPR_BKEY
            | info::SPR_YKEY
            | info::SPR_RKEY
            | info::SPR_BSKU
            | info::SPR_YSKU
            | info::SPR_RSKU => {
                let (card, msg) = match ssprite {
                    info::SPR_BKEY => (IT_BLUECARD, "Picked up a blue keycard."),
                    info::SPR_YKEY => (IT_YELLOWCARD, "Picked up a yellow keycard."),
                    info::SPR_RKEY => (IT_REDCARD, "Picked up a red keycard."),
                    info::SPR_BSKU => (IT_BLUESKULL, "Picked up a blue skull key."),
                    info::SPR_YSKU => (IT_YELLOWSKULL, "Picked up a yellow skull key."),
                    _ => (IT_REDSKULL, "Picked up a red skull key."),
                };
                if self.players[pn].cards[card] == 0 {
                    self.set_message(pn, msg);
                }
                self.give_card(pn, card);
                if self.netgame {
                    return;
                }
            }
            // medikits, heals
            info::SPR_STIM => {
                if !self.give_body(pn, 10) {
                    return;
                }
                self.set_message(pn, "Picked up a stimpack.");
            }
            info::SPR_MEDI => {
                if !self.give_body(pn, 25) {
                    return;
                }
                if self.players[pn].health < 25 {
                    self.set_message(pn, "Picked up a medikit that you REALLY need!");
                } else {
                    self.set_message(pn, "Picked up a medikit.");
                }
            }
            // power ups
            info::SPR_PINV => {
                if !self.give_power(pn, PW_INVULNERABILITY) {
                    return;
                }
                self.set_message(pn, "Invulnerability!");
                sound = sounds::SFX_GETPOW;
            }
            info::SPR_PSTR => {
                if !self.give_power(pn, PW_STRENGTH) {
                    return;
                }
                self.set_message(pn, "Berserk!");
                if self.players[pn].readyweapon != WP_FIST {
                    self.players[pn].pendingweapon = WP_FIST;
                }
                sound = sounds::SFX_GETPOW;
            }
            info::SPR_PINS => {
                if !self.give_power(pn, PW_INVISIBILITY) {
                    return;
                }
                self.set_message(pn, "Partial Invisibility");
                sound = sounds::SFX_GETPOW;
            }
            info::SPR_SUIT => {
                if !self.give_power(pn, PW_IRONFEET) {
                    return;
                }
                self.set_message(pn, "Radiation Shielding Suit");
                sound = sounds::SFX_GETPOW;
            }
            info::SPR_PMAP => {
                if !self.give_power(pn, PW_ALLMAP) {
                    return;
                }
                self.set_message(pn, "Computer Area Map");
                sound = sounds::SFX_GETPOW;
            }
            info::SPR_PVIS => {
                if !self.give_power(pn, PW_INFRARED) {
                    return;
                }
                self.set_message(pn, "Light Amplification Visor");
                sound = sounds::SFX_GETPOW;
            }
            // ammo
            info::SPR_CLIP => {
                if !self.give_ammo(pn, AM_CLIP as i32, if dropped { 0 } else { 1 }) {
                    return;
                }
                self.set_message(pn, "Picked up a clip.");
            }
            info::SPR_AMMO => {
                if !self.give_ammo(pn, AM_CLIP as i32, 5) {
                    return;
                }
                self.set_message(pn, "Picked up a box of bullets.");
            }
            info::SPR_ROCK => {
                if !self.give_ammo(pn, AM_MISL, 1) {
                    return;
                }
                self.set_message(pn, "Picked up a rocket.");
            }
            info::SPR_BROK => {
                if !self.give_ammo(pn, AM_MISL, 5) {
                    return;
                }
                self.set_message(pn, "Picked up a box of rockets.");
            }
            info::SPR_CELL => {
                if !self.give_ammo(pn, AM_CELL, 1) {
                    return;
                }
                self.set_message(pn, "Picked up an energy cell.");
            }
            info::SPR_CELP => {
                if !self.give_ammo(pn, AM_CELL, 5) {
                    return;
                }
                self.set_message(pn, "Picked up an energy cell pack.");
            }
            info::SPR_SHEL => {
                if !self.give_ammo(pn, AM_SHELL, 1) {
                    return;
                }
                self.set_message(pn, "Picked up 4 shotgun shells.");
            }
            info::SPR_SBOX => {
                if !self.give_ammo(pn, AM_SHELL, 5) {
                    return;
                }
                self.set_message(pn, "Picked up a box of shotgun shells.");
            }
            info::SPR_BPAK => {
                if self.players[pn].backpack == 0 {
                    let p = &mut self.players[pn];
                    for m in p.maxammo.iter_mut() {
                        *m *= 2;
                    }
                    p.backpack = 1;
                }
                for i in 0..NUMAMMO as i32 {
                    self.give_ammo(pn, i, 1);
                }
                self.set_message(pn, "Picked up a backpack full of ammo!");
            }
            // weapons
            info::SPR_BFUG
            | info::SPR_MGUN
            | info::SPR_CSAW
            | info::SPR_LAUN
            | info::SPR_PLAS
            | info::SPR_SHOT
            | info::SPR_SGN2 => {
                let (weapon, drop, msg) = match ssprite {
                    info::SPR_BFUG => (WP_BFG, false, "You got the BFG9000!  Oh, yes."),
                    info::SPR_MGUN => (WP_CHAINGUN, dropped, "You got the chaingun!"),
                    info::SPR_CSAW => (WP_CHAINSAW, false, "A chainsaw!  Find some meat!"),
                    info::SPR_LAUN => (WP_MISSILE, false, "You got the rocket launcher!"),
                    info::SPR_PLAS => (WP_PLASMA, false, "You got the plasma gun!"),
                    info::SPR_SHOT => (WP_SHOTGUN, dropped, "You got the shotgun!"),
                    _ => (WP_SUPERSHOTGUN, dropped, "You got the super shotgun!"),
                };
                if !self.give_weapon(pn, weapon, drop) {
                    return;
                }
                self.set_message(pn, msg);
                sound = sounds::SFX_WPNUP;
            }
            _ => {
                self.missing("P_SpecialThing: Unknown gettable thing");
                return;
            }
        }
        if sflags & info::MF_COUNTITEM != 0 {
            self.players[pn].itemcount += 1;
        }
        self.remove_mobj(special);
        self.players[pn].bonuscount += BONUSADD;
        if pn == self.consoleplayer {
            self.start_sound(SoundOrigin::None, sound);
        }
    }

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
        let tflags = self.mo(target).flags;
        let tplayer = self.mo(target).player;
        let splayer = source.and_then(|s| self.mo(s).player);
        if let Some(sp) = splayer {
            // count for intermission
            if tflags & info::MF_COUNTKILL != 0 {
                self.players[sp].killcount += 1;
            }
            if let Some(tp) = tplayer {
                self.players[sp].frags[tp] += 1;
            }
        } else if !self.netgame && tflags & info::MF_COUNTKILL != 0 {
            // count all monster deaths,
            // even those caused by other monsters
            self.players[0].killcount += 1;
        }
        if let Some(tp) = tplayer {
            // count environment kills against you
            if source.is_none() {
                self.players[tp].frags[tp] += 1;
            }
            self.mo_mut(target).flags &= !info::MF_SOLID;
            self.players[tp].playerstate = PST_DEAD;
            self.drop_weapon(tp);
            // (the automap is never active here: no AM_Stop)
        }
        let ty = self.mo(target).type_;
        let inf = self.mobjinfo[ty as usize];
        if self.mo(target).health < -inf.spawnhealth && inf.xdeathstate != 0 {
            self.set_mobj_state(target, inf.xdeathstate);
        } else {
            self.set_mobj_state(target, inf.deathstate);
        }
        let r = self.rnd.p_random() & 3;
        let t = self.mo_mut(target);
        t.tics -= r;
        if t.tics < 1 {
            t.tics = 1;
        }
        // In Chex Quest, monsters don't drop items.
        if self.gameversion == GameVersion::Chex {
            return;
        }
        // Drop stuff.
        // This determines the kind of object spawned
        // during the death frame of a thing.
        let item = match ty {
            info::MT_WOLFSS | info::MT_POSSESSED => info::MT_CLIP,
            info::MT_SHOTGUY => info::MT_SHOTGUN,
            info::MT_CHAINGUY => info::MT_CHAINGUN,
            _ => return,
        };
        let (x, y) = (self.mo(target).x, self.mo(target).y);
        let mo = self.spawn_mobj(x, y, ONFLOORZ, item);
        self.mo_mut(mo).flags |= info::MF_DROPPED; // special versions of items
    }

    /// `P_DamageMobj`: damages both enemies and players. `inflictor` is the
    /// thing that caused the damage (creature or missile, None for slime
    /// etc.); `source` is the thing to target after taking damage.
    pub fn damage_mobj(&mut self, target: usize, inflictor: Option<usize>, source: Option<usize>, mut damage: i32) {
        if self.mo(target).flags & info::MF_SHOOTABLE == 0 {
            return; // shouldn't happen...
        }
        if self.mo(target).health <= 0 {
            return;
        }
        if self.mo(target).flags & info::MF_SKULLFLY != 0 {
            let t = self.mo_mut(target);
            t.momx = 0;
            t.momy = 0;
            t.momz = 0;
        }
        let player = self.mo(target).player;
        if player.is_some() && self.gameskill == SK_BABY {
            damage >>= 1; // take half damage in trainer mode
        }
        let tinfo = self.mobjinfo[self.mo(target).type_ as usize];
        // Some close combat weapons should not
        // inflict thrust and push the victim out of reach,
        // thus kick away unless using the chainsaw.
        if let Some(inf) = inflictor {
            let chainsaw = source
                .and_then(|s| self.mo(s).player)
                .is_some_and(|sp| self.players[sp].readyweapon == WP_CHAINSAW);
            if self.mo(target).flags & info::MF_NOCLIP == 0 && !chainsaw {
                let (ix, iy, iz) = {
                    let i = self.mo(inf);
                    (i.x, i.y, i.z)
                };
                let (tx, ty, tz, th) = {
                    let t = self.mo(target);
                    (t.x, t.y, t.z, t.health)
                };
                let mut ang = point_to_angle2(ix, iy, tx, ty);
                let mut thrust = damage.wrapping_mul(FRACUNIT >> 3).wrapping_mul(100) / tinfo.mass;
                // make fall forwards sometimes
                if damage < 40
                    && damage > th
                    && tz.wrapping_sub(iz) > 64 * FRACUNIT
                    && (self.rnd.p_random() & 1) != 0
                {
                    ang = ang.wrapping_add(ANG180);
                    thrust = thrust.wrapping_mul(4);
                }
                let a = (ang >> ANGLETOFINESHIFT) as usize;
                let t = self.mo_mut(target);
                t.momx = t.momx.wrapping_add(fixed_mul(thrust, finecosine(a)));
                t.momy = t.momy.wrapping_add(fixed_mul(thrust, finesine(a)));
            }
        }
        // player specific
        if let Some(pn) = player {
            // end of game hell hack
            let sec = self.level.subsectors[self.mo(target).subsector].sector;
            if self.level.sectors[sec].special == 11 && damage >= self.mo(target).health {
                damage = self.mo(target).health - 1;
            }
            // Below certain threshold,
            // ignore damage in GOD mode, or with INVUL power.
            let p = &mut self.players[pn];
            if damage < 1000 && (p.cheats & CF_GODMODE != 0 || p.powers[PW_INVULNERABILITY] != 0) {
                return;
            }
            if p.armortype != 0 {
                let mut saved = if p.armortype == 1 { damage / 3 } else { damage / 2 };
                if p.armorpoints <= saved {
                    // armor is used up
                    saved = p.armorpoints;
                    p.armortype = 0;
                }
                p.armorpoints -= saved;
                damage -= saved;
            }
            p.health -= damage; // mirror mobj health here for Dave
            if p.health < 0 {
                p.health = 0;
            }
            p.attacker = source;
            p.damagecount += damage; // add damage after armor / invuln
            if p.damagecount > 100 {
                p.damagecount = 100; // teleport stomp does 10k points...
            }
            // I_Tactile: no effect
        }
        // do the damage
        let t = self.mo_mut(target);
        t.health = t.health.wrapping_sub(damage);
        if t.health <= 0 {
            self.kill_mobj(source, target);
            return;
        }
        if self.rnd.p_random() < tinfo.painchance && self.mo(target).flags & info::MF_SKULLFLY == 0 {
            self.mo_mut(target).flags |= info::MF_JUSTHIT; // fight back!
            self.set_mobj_state(target, tinfo.painstate);
        }
        self.mo_mut(target).reactiontime = 0; // we're awake now...
        let (threshold, ttype) = (self.mo(target).threshold, self.mo(target).type_);
        if let Some(s) = source {
            if (threshold == 0 || ttype == info::MT_VILE) && s != target && self.mo(s).type_ != info::MT_VILE {
                // if not intent on another player,
                // chase after this one
                let t = self.mo_mut(target);
                t.target = Some(s);
                t.threshold = BASETHRESHOLD;
                if t.state == tinfo.spawnstate && tinfo.seestate != info::S_NULL {
                    self.set_mobj_state(target, tinfo.seestate);
                }
            }
        }
    }
}
