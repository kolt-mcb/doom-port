//! The play simulation's state and the parts of it level start-up runs:
//! the thinker list (p_tick.c), mobj spawning and state changes (p_mobj.c,
//! p_maputl.c), the player (g_game.c `G_PlayerReborn`, p_user.c,
//! p_pspr.c), sector specials and lights (p_spec.c, p_lights.c,
//! p_doors.c), and monsters looking for players (p_enemy.c `A_Look`).
//!
//! Pointers become indices. Every thinker lives in `World::thinkers` at a
//! fixed id for the whole level; a thinker the original frees is marked
//! `freed` and skipped, so the ids of the others never move and the list
//! order is the original's.

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info::{self, Action, MobjInfo, State};
use crate::level::{Level, MapThing, MAPBLOCKSHIFT};
use crate::maputl::aprox_distance;
use crate::random::Random;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG270, ANG45, ANG90, ANGLETOFINESHIFT, FINEANGLES, FINEMASK};

pub const MAXPLAYERS: usize = 4;
pub const TICRATE: i32 = 35;
pub const VIEWHEIGHT: Fixed = 41 * FRACUNIT;
pub const MELEERANGE: Fixed = 64 * FRACUNIT;
pub const GRAVITY: Fixed = FRACUNIT;
pub const FLOATSPEED: Fixed = 4 * FRACUNIT;
pub const ONFLOORZ: Fixed = i32::MIN;
pub const ONCEILINGZ: Fixed = i32::MAX;
pub const MAXBUTTONS: usize = 16;
pub const MAXLINEANIMS: usize = 64;
pub const ITEMQUESIZE: usize = 128;

pub const NUMPOWERS: usize = 6;
pub const NUMCARDS: usize = 6;
pub const NUMWEAPONS: usize = 9;
pub const NUMAMMO: usize = 4;
pub const NUMPSPRITES: usize = 2;

pub const WP_FIST: i32 = 0;
pub const WP_PISTOL: i32 = 1;
pub const WP_SHOTGUN: i32 = 2;
pub const WP_CHAINGUN: i32 = 3;
pub const WP_MISSILE: i32 = 4;
pub const WP_PLASMA: i32 = 5;
pub const WP_BFG: i32 = 6;
pub const WP_CHAINSAW: i32 = 7;
pub const WP_SUPERSHOTGUN: i32 = 8;
pub const WP_NOCHANGE: i32 = 10;

pub const AM_CLIP: usize = 0;
pub const AM_NOAMMO: i32 = 5;

pub const PW_INVULNERABILITY: usize = 0;
pub const PW_STRENGTH: usize = 1;
pub const PW_INVISIBILITY: usize = 2;
pub const PW_IRONFEET: usize = 3;
pub const PW_INFRARED: usize = 5;

pub const PS_WEAPON: usize = 0;
pub const PS_FLASH: usize = 1;

pub const CF_NOCLIP: i32 = 1;
pub const CF_GODMODE: i32 = 2;
pub const CF_NOMOMENTUM: i32 = 4;

pub const BT_ATTACK: u8 = 1;
pub const BT_USE: u8 = 2;
pub const BT_SPECIAL: u8 = 128;
pub const BT_CHANGE: u8 = 4;
pub const BT_WEAPONMASK: u8 = 8 + 16 + 32;
pub const BT_WEAPONSHIFT: u8 = 3;

pub const MTF_AMBUSH: i16 = 8;

const MAXBOB: Fixed = 0x100000;
const WEAPONBOTTOM: Fixed = 128 * FRACUNIT;
const WEAPONTOP: Fixed = 32 * FRACUNIT;
const RAISESPEED: Fixed = FRACUNIT * 6;
const LOWERSPEED: Fixed = FRACUNIT * 6;
const INVERSECOLORMAP: i32 = 32;

const GLOWSPEED: i16 = 8;
const STROBEBRIGHT: i32 = 5;
const FASTDARK: i32 = 15;
const SLOWDARK: i32 = 35;
const VDOORSPEED: Fixed = FRACUNIT * 2;
const VDOORWAIT: i32 = 150;

/// `maxammo` of p_inter.c.
pub const MAXAMMO: [i32; NUMAMMO] = [200, 50, 300, 50];

/// `weaponinfo_t` (d_items.h).
#[derive(Clone, Copy, Debug)]
pub struct WeaponInfo {
    pub ammo: i32,
    pub upstate: i32,
    pub downstate: i32,
    pub readystate: i32,
    pub atkstate: i32,
    pub flashstate: i32,
}

const fn wi(ammo: i32, upstate: i32, downstate: i32, readystate: i32, atkstate: i32, flashstate: i32) -> WeaponInfo {
    WeaponInfo { ammo, upstate, downstate, readystate, atkstate, flashstate }
}

/// `weaponinfo` of d_items.c.
pub const WEAPONINFO: [WeaponInfo; NUMWEAPONS] = {
    use info::*;
    [
        wi(AM_NOAMMO, S_PUNCHUP, S_PUNCHDOWN, S_PUNCH, S_PUNCH1, S_NULL),
        wi(0, S_PISTOLUP, S_PISTOLDOWN, S_PISTOL, S_PISTOL1, S_PISTOLFLASH),
        wi(1, S_SGUNUP, S_SGUNDOWN, S_SGUN, S_SGUN1, S_SGUNFLASH1),
        wi(0, S_CHAINUP, S_CHAINDOWN, S_CHAIN, S_CHAIN1, S_CHAINFLASH1),
        wi(3, S_MISSILEUP, S_MISSILEDOWN, S_MISSILE, S_MISSILE1, S_MISSILEFLASH1),
        wi(2, S_PLASMAUP, S_PLASMADOWN, S_PLASMA, S_PLASMA1, S_PLASMAFLASH1),
        wi(2, S_BFGUP, S_BFGDOWN, S_BFG, S_BFG1, S_BFGFLASH1),
        wi(AM_NOAMMO, S_SAWUP, S_SAWDOWN, S_SAW, S_SAW1, S_NULL),
        wi(1, S_DSGUNUP, S_DSGUNDOWN, S_DSGUN, S_DSGUN1, S_DSGUNFLASH1),
    ]
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Shareware,
    Registered,
    Commercial,
    Retail,
    Indetermined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GameVersion {
    Doom12,
    Doom1666,
    Doom17,
    Doom18,
    Doom19,
    Hacx,
    Ultimate,
    Final,
    Final2,
    Chex,
}

pub const SK_BABY: i32 = 0;
pub const SK_NIGHTMARE: i32 = 4;

pub const PST_LIVE: i32 = 0;
pub const PST_DEAD: i32 = 1;
pub const PST_REBORN: i32 = 2;

/// `mobj_t`. Links to other mobjs are thinker ids.
#[derive(Clone, Debug, Default)]
pub struct Mobj {
    pub x: Fixed,
    pub y: Fixed,
    pub z: Fixed,
    pub snext: Option<usize>,
    pub sprev: Option<usize>,
    pub angle: u32,
    pub sprite: i32,
    pub frame: i32,
    pub bnext: Option<usize>,
    pub bprev: Option<usize>,
    pub subsector: usize,
    pub floorz: Fixed,
    pub ceilingz: Fixed,
    pub radius: Fixed,
    pub height: Fixed,
    pub momx: Fixed,
    pub momy: Fixed,
    pub momz: Fixed,
    pub validcount: i32,
    pub type_: i32,
    pub tics: i32,
    /// Index into `World::states`; `S_NULL` once removed.
    pub state: i32,
    pub flags: i32,
    pub health: i32,
    pub movedir: i32,
    pub movecount: i32,
    pub target: Option<usize>,
    pub reactiontime: i32,
    pub threshold: i32,
    /// Index into `World::players`.
    pub player: Option<usize>,
    pub lastlook: i32,
    pub spawnpoint: MapThing,
    pub tracer: Option<usize>,
}

/// `vldoor_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Door {
    pub type_: i32,
    pub sector: usize,
    pub topheight: Fixed,
    pub speed: Fixed,
    pub direction: i32,
    pub topwait: i32,
    pub topcountdown: i32,
}

pub const VLD_NORMAL: i32 = 0;
pub const VLD_CLOSE30THENOPEN: i32 = 1;
pub const VLD_CLOSE: i32 = 2;
pub const VLD_OPEN: i32 = 3;
pub const VLD_RAISEIN5MINS: i32 = 4;
pub const VLD_BLAZERAISE: i32 = 5;
pub const VLD_BLAZEOPEN: i32 = 6;
pub const VLD_BLAZECLOSE: i32 = 7;

/// `lightflash_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct LightFlash {
    pub sector: usize,
    pub count: i32,
    pub maxlight: i32,
    pub minlight: i32,
    pub maxtime: i32,
    pub mintime: i32,
}

/// `strobe_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Strobe {
    pub sector: usize,
    pub count: i32,
    pub minlight: i32,
    pub maxlight: i32,
    pub darktime: i32,
    pub brighttime: i32,
}

/// `glow_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glow {
    pub sector: usize,
    pub minlight: i32,
    pub maxlight: i32,
    pub direction: i32,
}

/// `fireflicker_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FireFlicker {
    pub sector: usize,
    pub count: i32,
    pub maxlight: i32,
    pub minlight: i32,
}

#[derive(Clone, Debug)]
pub enum ThinkerKind {
    Mobj(Box<Mobj>),
    Door(Door),
    LightFlash(LightFlash),
    Strobe(Strobe),
    Glow(Glow),
    FireFlicker(FireFlicker),
    Ceiling(crate::spec::Ceiling),
    Floor(crate::spec::FloorMove),
    Plat(crate::spec::Plat),
}

#[derive(Clone, Debug)]
pub struct Thinker {
    pub kind: ThinkerKind,
    /// `function.acv == -1`: removed, freed at the next `P_RunThinkers`.
    pub removed: bool,
    /// Unlinked and freed: no longer in the list.
    pub freed: bool,
}

/// `pspdef_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PspDef {
    /// Index into `World::states`, `None` when not active.
    pub state: Option<i32>,
    pub tics: i32,
    pub sx: Fixed,
    pub sy: Fixed,
}

/// `ticcmd_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct TicCmd {
    pub forwardmove: i8,
    pub sidemove: i8,
    pub angleturn: i16,
    pub chatchar: u8,
    pub buttons: u8,
}

/// `player_t`.
#[derive(Clone, Debug, Default)]
pub struct Player {
    pub mo: Option<usize>,
    pub playerstate: i32,
    pub cmd: TicCmd,
    pub viewz: Fixed,
    pub viewheight: Fixed,
    pub deltaviewheight: Fixed,
    pub bob: Fixed,
    pub health: i32,
    pub armorpoints: i32,
    pub armortype: i32,
    pub powers: [i32; NUMPOWERS],
    pub cards: [i32; NUMCARDS],
    pub backpack: i32,
    pub frags: [i32; MAXPLAYERS],
    pub readyweapon: i32,
    pub pendingweapon: i32,
    pub weaponowned: [i32; NUMWEAPONS],
    pub ammo: [i32; NUMAMMO],
    pub maxammo: [i32; NUMAMMO],
    pub attackdown: i32,
    pub usedown: i32,
    pub cheats: i32,
    pub refire: i32,
    pub killcount: i32,
    pub itemcount: i32,
    pub secretcount: i32,
    pub message: Option<String>,
    pub damagecount: i32,
    pub bonuscount: i32,
    pub attacker: Option<usize>,
    pub extralight: i32,
    pub fixedcolormap: i32,
    pub colormap: i32,
    pub psprites: [PspDef; NUMPSPRITES],
    pub didsecret: i32,
}

/// `button_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Button {
    pub line: Option<usize>,
    pub where_: i32,
    pub btexture: i32,
    pub btimer: i32,
    /// `soundorg`: the front sector of the button's line.
    pub soundorg: Option<usize>,
}

/// Where a sound comes from (`S_StartSound`'s origin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundOrigin {
    None,
    Mobj(usize),
    Sector(usize),
    Button(usize),
}

/// A sound the simulation started, for the sound system to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundRequest {
    pub origin: SoundOrigin,
    pub sfx: i32,
}

/// The play state: level, thinkers, players and the globals of doomstat.
#[derive(Clone, Debug)]
pub struct World {
    pub level: Level,
    pub thinkers: Vec<Thinker>,
    pub players: [Player; MAXPLAYERS],
    pub playeringame: [bool; MAXPLAYERS],
    pub consoleplayer: usize,
    pub states: Vec<State>,
    pub mobjinfo: Vec<MobjInfo>,
    pub rnd: Random,
    pub gamemode: GameMode,
    pub gameversion: GameVersion,
    pub gameskill: i32,
    pub gameepisode: i32,
    pub gamemap: i32,
    pub deathmatch: i32,
    pub netgame: bool,
    pub nomonsters: bool,
    pub respawnmonsters: bool,
    pub leveltime: i32,
    pub totalkills: i32,
    pub totalitems: i32,
    pub totalsecret: i32,
    pub validcount: i32,
    pub deathmatchstarts: Vec<MapThing>,
    pub playerstarts: [MapThing; MAXPLAYERS],
    pub linespeciallist: Vec<usize>,
    pub buttonlist: [Button; MAXBUTTONS],
    pub itemrespawnque: [MapThing; ITEMQUESIZE],
    pub itemrespawntime: [i32; ITEMQUESIZE],
    pub iquehead: usize,
    pub iquetail: usize,
    /// Sounds started this tic, in order (drained by the caller).
    pub sounds: Vec<SoundRequest>,
    /// Set when the simulation reached code the port does not have yet.
    pub unimplemented: Option<String>,
    /// `onground` of p_user.c.
    onground: bool,
    /// Globals of p_map.c / p_maputl.c.
    pub pm: crate::pmap::MapGlobals,
    pub skyflatnum: i32,
    pub textureheight: Vec<i32>,
    pub switchlist: Vec<i32>,
    pub activeceilings: [Option<usize>; crate::spec::MAXCEILINGS],
    pub activeplats: [Option<usize>; crate::spec::MAXPLATS],
    /// `G_ExitLevel` (false) / `G_SecretExitLevel` (true) was called.
    pub exit_request: Option<bool>,
    pub bulletslope: Fixed,
    pub snd: crate::sound::SoundState,
    /// The harness's virtual clock (ms), for the sound device.
    pub vclock: u32,
    /// Trace lines (sound and music) in the order they happen.
    pub out: Vec<u8>,
}

impl World {
    /// An empty world with the tables of info.c.
    pub fn new(gamemode: GameMode, gameversion: GameVersion) -> World {
        World {
            level: Level::default(),
            thinkers: Vec::new(),
            players: Default::default(),
            playeringame: [true, false, false, false],
            consoleplayer: 0,
            states: info::STATES.to_vec(),
            mobjinfo: info::MOBJINFO.to_vec(),
            rnd: Random::new(),
            gamemode,
            gameversion,
            gameskill: 0,
            gameepisode: 0,
            gamemap: 0,
            deathmatch: 0,
            netgame: false,
            nomonsters: false,
            respawnmonsters: false,
            leveltime: 0,
            totalkills: 0,
            totalitems: 0,
            totalsecret: 0,
            validcount: 1,
            deathmatchstarts: Vec::new(),
            playerstarts: [MapThing::default(); MAXPLAYERS],
            linespeciallist: Vec::new(),
            buttonlist: [Button::default(); MAXBUTTONS],
            itemrespawnque: [MapThing::default(); ITEMQUESIZE],
            itemrespawntime: [0; ITEMQUESIZE],
            iquehead: 0,
            iquetail: 0,
            sounds: Vec::new(),
            unimplemented: None,
            onground: false,
            pm: Default::default(),
            skyflatnum: 0,
            textureheight: Vec::new(),
            switchlist: Vec::new(),
            activeceilings: [None; crate::spec::MAXCEILINGS],
            activeplats: [None; crate::spec::MAXPLATS],
            exit_request: None,
            bulletslope: 0,
            snd: Default::default(),
            vclock: 1000,
            out: Vec::new(),
        }
    }

    pub(crate) fn missing(&mut self, what: &str) {
        if self.unimplemented.is_none() {
            self.unimplemented = Some(what.to_string());
        }
    }

    // ------------------------------------------------------------ thinkers

    /// `P_InitThinkers`.
    pub fn init_thinkers(&mut self) {
        self.thinkers.clear();
    }

    /// `P_AddThinker`.
    pub fn add_thinker(&mut self, kind: ThinkerKind) -> usize {
        self.thinkers.push(Thinker { kind, removed: false, freed: false });
        self.thinkers.len() - 1
    }

    /// `P_RemoveThinker`.
    pub fn remove_thinker(&mut self, id: usize) {
        self.thinkers[id].removed = true;
    }

    pub fn mo(&self, id: usize) -> &Mobj {
        match &self.thinkers[id].kind {
            ThinkerKind::Mobj(m) => m,
            _ => panic!("thinker {id} is not a mobj"),
        }
    }

    pub fn mo_mut(&mut self, id: usize) -> &mut Mobj {
        match &mut self.thinkers[id].kind {
            ThinkerKind::Mobj(m) => m,
            _ => panic!("thinker {id} is not a mobj"),
        }
    }

    fn is_mobj(&self, id: usize) -> bool {
        matches!(self.thinkers[id].kind, ThinkerKind::Mobj(_))
    }

    /// `P_RunThinkers`.
    pub fn run_thinkers(&mut self) {
        let mut id = 0;
        // Thinkers added while running are appended and run this pass too.
        while id < self.thinkers.len() {
            if self.thinkers[id].freed {
                id += 1;
                continue;
            }
            if self.thinkers[id].removed {
                // time to remove it
                self.thinkers[id].freed = true;
            } else {
                match self.thinkers[id].kind {
                    ThinkerKind::Mobj(_) => self.mobj_thinker(id),
                    ThinkerKind::Door(_) => self.t_vertical_door(id),
                    ThinkerKind::LightFlash(_) => self.t_light_flash(id),
                    ThinkerKind::Strobe(_) => self.t_strobe_flash(id),
                    ThinkerKind::Glow(_) => self.t_glow(id),
                    ThinkerKind::FireFlicker(_) => self.t_fire_flicker(id),
                    ThinkerKind::Ceiling(c) => {
                        if c.active {
                            self.t_move_ceiling(id)
                        }
                    }
                    ThinkerKind::Floor(_) => self.t_move_floor(id),
                    ThinkerKind::Plat(p) => {
                        if p.active {
                            self.t_plat_raise(id)
                        }
                    }
                }
            }
            id += 1;
        }
    }

    /// `P_Ticker` (the game is neither paused nor in a menu).
    pub fn ticker(&mut self) {
        for i in 0..MAXPLAYERS {
            if self.playeringame[i] {
                self.player_think(i);
            }
        }
        self.run_thinkers();
        self.update_specials();
        self.respawn_specials();
        // for par times
        self.leveltime += 1;
    }

    // ------------------------------------------------------------ sound


    // ------------------------------------------------------------ mobjs

    /// `P_SetThingPosition`.
    pub fn set_thing_position(&mut self, id: usize) {
        let (x, y, flags) = {
            let m = self.mo(id);
            (m.x, m.y, m.flags)
        };
        // link into subsector
        let ss = self.level.point_in_subsector(x, y);
        self.mo_mut(id).subsector = ss;
        if flags & info::MF_NOSECTOR == 0 {
            // invisible things don't go into the sector links
            let sec = self.level.subsectors[ss].sector;
            let head = self.level.sectors[sec].thinglist;
            {
                let m = self.mo_mut(id);
                m.sprev = None;
                m.snext = head;
            }
            if let Some(h) = head {
                self.mo_mut(h).sprev = Some(id);
            }
            self.level.sectors[sec].thinglist = Some(id);
        }
        // link into blockmap
        if flags & info::MF_NOBLOCKMAP == 0 {
            // inert things don't need to be in blockmap
            let l = &self.level;
            let blockx = x.wrapping_sub(l.bmaporgx) >> MAPBLOCKSHIFT;
            let blocky = y.wrapping_sub(l.bmaporgy) >> MAPBLOCKSHIFT;
            if blockx >= 0 && blockx < l.bmapwidth && blocky >= 0 && blocky < l.bmapheight {
                let b = (blocky * l.bmapwidth + blockx) as usize;
                let head = self.level.blocklinks[b];
                {
                    let m = self.mo_mut(id);
                    m.bprev = None;
                    m.bnext = head;
                }
                if let Some(h) = head {
                    self.mo_mut(h).bprev = Some(id);
                }
                self.level.blocklinks[b] = Some(id);
            } else {
                // thing is off the map
                let m = self.mo_mut(id);
                m.bnext = None;
                m.bprev = None;
            }
        }
    }

    /// `P_UnsetThingPosition`.
    pub fn unset_thing_position(&mut self, id: usize) {
        let m = self.mo(id).clone();
        if m.flags & info::MF_NOSECTOR == 0 {
            // inert things don't need to be in blockmap?
            // unlink from subsector
            if let Some(n) = m.snext {
                self.mo_mut(n).sprev = m.sprev;
            }
            if let Some(p) = m.sprev {
                self.mo_mut(p).snext = m.snext;
            } else {
                let sec = self.level.subsectors[m.subsector].sector;
                self.level.sectors[sec].thinglist = m.snext;
            }
        }
        if m.flags & info::MF_NOBLOCKMAP == 0 {
            // inert things don't need to be in blockmap
            // unlink from block map
            if let Some(n) = m.bnext {
                self.mo_mut(n).bprev = m.bprev;
            }
            if let Some(p) = m.bprev {
                self.mo_mut(p).bnext = m.bnext;
            } else {
                let l = &self.level;
                let blockx = m.x.wrapping_sub(l.bmaporgx) >> MAPBLOCKSHIFT;
                let blocky = m.y.wrapping_sub(l.bmaporgy) >> MAPBLOCKSHIFT;
                if blockx >= 0 && blockx < l.bmapwidth && blocky >= 0 && blocky < l.bmapheight {
                    let b = (blocky * l.bmapwidth + blockx) as usize;
                    self.level.blocklinks[b] = m.bnext;
                }
            }
        }
    }

    /// `P_SpawnMobj`.
    pub fn spawn_mobj(&mut self, x: Fixed, y: Fixed, z: Fixed, type_: i32) -> usize {
        let info = self.mobjinfo[type_ as usize];
        let mut m = Mobj {
            type_,
            x,
            y,
            radius: info.radius,
            height: info.height,
            flags: info.flags,
            health: info.spawnhealth,
            ..Mobj::default()
        };
        if self.gameskill != SK_NIGHTMARE {
            m.reactiontime = info.reactiontime;
        }
        m.lastlook = self.rnd.p_random() % MAXPLAYERS as i32;
        // do not set the state with P_SetMobjState,
        // because action routines can not be called yet
        let st = self.states[info.spawnstate as usize];
        m.state = info.spawnstate;
        m.tics = st.tics;
        m.sprite = st.sprite;
        m.frame = st.frame;
        let id = self.add_thinker(ThinkerKind::Mobj(Box::new(m)));
        // set subsector and/or block links
        self.set_thing_position(id);
        let sec = self.level.subsectors[self.mo(id).subsector].sector;
        let (fh, ch) = (self.level.sectors[sec].floorheight, self.level.sectors[sec].ceilingheight);
        let m = self.mo_mut(id);
        m.floorz = fh;
        m.ceilingz = ch;
        m.z = if z == ONFLOORZ {
            m.floorz
        } else if z == ONCEILINGZ {
            m.ceilingz.wrapping_sub(info.height)
        } else {
            z
        };
        id
    }

    /// `P_RemoveMobj` (single player: nothing is queued for respawning).
    pub fn remove_mobj(&mut self, id: usize) {
        let m = self.mo(id);
        if m.flags & info::MF_SPECIAL != 0
            && m.flags & info::MF_DROPPED == 0
            && m.type_ != info::MT_INV
            && m.type_ != info::MT_INS
        {
            let sp = m.spawnpoint;
            self.itemrespawnque[self.iquehead] = sp;
            self.itemrespawntime[self.iquehead] = self.leveltime;
            self.iquehead = (self.iquehead + 1) & (ITEMQUESIZE - 1);
            // lose one off the end?
            if self.iquehead == self.iquetail {
                self.iquetail = (self.iquetail + 1) & (ITEMQUESIZE - 1);
            }
        }
        // unlink from sector and block lists
        self.unset_thing_position(id);
        // stop any playing sound
        self.stop_sound(SoundOrigin::Mobj(id));
        // free block
        self.remove_thinker(id);
    }

    /// `P_SetMobjState`. Returns false if the mobj was removed.
    pub fn set_mobj_state(&mut self, id: usize, mut state: i32) -> bool {
        loop {
            if state == info::S_NULL {
                self.mo_mut(id).state = info::S_NULL;
                self.remove_mobj(id);
                return false;
            }
            let st = self.states[state as usize];
            {
                let m = self.mo_mut(id);
                m.state = state;
                m.tics = st.tics;
                m.sprite = st.sprite;
                m.frame = st.frame;
            }
            // Call action functions when the state is set
            self.mobj_action(st.action, id);
            state = st.nextstate;
            if self.mo(id).tics != 0 {
                break;
            }
        }
        true
    }

    fn mobj_action(&mut self, action: Action, id: usize) {
        match action {
            Action::None => {}
            Action::Look => self.a_look(id),
            other => {
                if !self.thing_action(other, id) {
                    self.missing(&format!("mobj action {other:?}"))
                }
            }
        }
    }

    /// `P_MobjThinker`.
    fn mobj_thinker(&mut self, id: usize) {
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
            self.missing("P_NightmareRespawn");
        }
    }

    /// `P_ZMovement`.
    fn z_movement(&mut self, id: usize) {
        let mut m = self.mo(id).clone();
        // check for smooth step up
        if let Some(p) = m.player {
            if m.z < m.floorz {
                let pl = &mut self.players[p];
                pl.viewheight -= m.floorz.wrapping_sub(m.z);
                pl.deltaviewheight = (VIEWHEIGHT - pl.viewheight) >> 3;
            }
        }
        // adjust height
        m.z = m.z.wrapping_add(m.momz);
        if m.flags & info::MF_FLOAT != 0 && m.target.is_some() {
            self.missing("P_ZMovement: float towards target");
        }
        // clip movement
        if m.z <= m.floorz {
            // hit the floor
            let correct_lost_soul_bounce = self.gameversion >= GameVersion::Ultimate;
            if correct_lost_soul_bounce && m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                m.momz = -m.momz;
            }
            if m.momz < 0 {
                if let Some(p) = m.player {
                    if m.momz < -GRAVITY * 8 {
                        // Squat down.
                        self.players[p].deltaviewheight = m.momz >> 3;
                        self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_OOF);
                    }
                }
                m.momz = 0;
            }
            m.z = m.floorz;
            if !correct_lost_soul_bounce && m.flags & info::MF_SKULLFLY != 0 {
                m.momz = -m.momz;
            }
            if m.flags & info::MF_MISSILE != 0 && m.flags & info::MF_NOCLIP == 0 {
                *self.mo_mut(id) = m;
                self.explode_missile(id);
                return;
            }
        } else if m.flags & info::MF_NOGRAVITY == 0 {
            if m.momz == 0 {
                m.momz = -GRAVITY * 2;
            } else {
                m.momz -= GRAVITY;
            }
        }
        if m.z.wrapping_add(m.height) > m.ceilingz {
            // hit the ceiling
            if m.momz > 0 {
                m.momz = 0;
            }
            m.z = m.ceilingz.wrapping_sub(m.height);
            if m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                m.momz = -m.momz;
            }
            if m.flags & info::MF_MISSILE != 0 && m.flags & info::MF_NOCLIP == 0 {
                *self.mo_mut(id) = m;
                self.explode_missile(id);
                return;
            }
        }
        *self.mo_mut(id) = m;
    }

    /// `P_SpawnPlayer`.
    pub fn spawn_player(&mut self, mthing: &MapThing) {
        if mthing.type_ == 0 {
            return;
        }
        let pn = (mthing.type_ - 1) as usize;
        // not playing?
        if !self.playeringame[pn] {
            return;
        }
        if self.players[pn].playerstate == PST_REBORN {
            self.player_reborn(pn);
        }
        let x = i32::from(mthing.x) << FRACBITS;
        let y = i32::from(mthing.y) << FRACBITS;
        let mobj = self.spawn_mobj(x, y, ONFLOORZ, info::MT_PLAYER);
        let health = self.players[pn].health;
        {
            let m = self.mo_mut(mobj);
            // set color translations for player sprites
            if mthing.type_ > 1 {
                m.flags |= (i32::from(mthing.type_) - 1) << info::MF_TRANSSHIFT;
            }
            m.angle = ANG45.wrapping_mul((i32::from(mthing.angle) / 45) as u32);
            m.player = Some(pn);
            m.health = health;
        }
        let p = &mut self.players[pn];
        p.mo = Some(mobj);
        p.playerstate = PST_LIVE;
        p.refire = 0;
        p.message = None;
        p.damagecount = 0;
        p.bonuscount = 0;
        p.extralight = 0;
        p.fixedcolormap = 0;
        p.viewheight = VIEWHEIGHT;
        // setup gun psprite
        self.setup_psprites(pn);
        // give all cards in death match mode
        if self.deathmatch != 0 {
            self.players[pn].cards = [1; NUMCARDS];
        }
        // ST_Start and HU_Start for the console player: no simulation state.
    }

    /// `G_PlayerReborn`.
    pub fn player_reborn(&mut self, pn: usize) {
        let old = std::mem::take(&mut self.players[pn]);
        let p = &mut self.players[pn];
        p.frags = old.frags;
        p.killcount = old.killcount;
        p.itemcount = old.itemcount;
        p.secretcount = old.secretcount;
        p.usedown = 1;
        p.attackdown = 1; // don't do anything immediately
        p.playerstate = PST_LIVE;
        p.health = 100; // deh_initial_health
        p.readyweapon = WP_PISTOL;
        p.pendingweapon = WP_PISTOL;
        p.weaponowned[WP_FIST as usize] = 1;
        p.weaponowned[WP_PISTOL as usize] = 1;
        p.ammo[AM_CLIP] = 50; // deh_initial_bullets
        p.maxammo = MAXAMMO;
    }

    /// `P_SpawnMapThing`.
    pub fn spawn_map_thing(&mut self, mthing: &MapThing) {
        // count deathmatch start positions
        if mthing.type_ == 11 {
            if self.deathmatchstarts.len() < 10 {
                self.deathmatchstarts.push(*mthing);
            }
            return;
        }
        if mthing.type_ <= 0 {
            // Thing type 0 is actually "player -1 start".
            return;
        }
        // check for players specially
        if mthing.type_ <= 4 {
            // save spots for respawning in network games
            self.playerstarts[(mthing.type_ - 1) as usize] = *mthing;
            if self.deathmatch == 0 {
                self.spawn_player(mthing);
            }
            return;
        }
        // check for apropriate skill level
        if !self.netgame && mthing.options & 16 != 0 {
            return;
        }
        let bit = if self.gameskill == SK_BABY {
            1
        } else if self.gameskill == SK_NIGHTMARE {
            4
        } else {
            1 << (self.gameskill - 1)
        };
        if i32::from(mthing.options) & bit == 0 {
            return;
        }
        // find which type to spawn
        let Some(i) = self.mobjinfo.iter().position(|mi| mi.doomednum == i32::from(mthing.type_)) else {
            self.missing(&format!(
                "P_SpawnMapThing: Unknown type {} at ({}, {})",
                mthing.type_, mthing.x, mthing.y
            ));
            return;
        };
        let flags = self.mobjinfo[i].flags;
        // don't spawn keycards and players in deathmatch
        if self.deathmatch != 0 && flags & info::MF_NOTDMATCH != 0 {
            return;
        }
        // don't spawn any monsters if -nomonsters
        if self.nomonsters && (i as i32 == info::MT_SKULL || flags & info::MF_COUNTKILL != 0) {
            return;
        }
        // spawn it
        let x = i32::from(mthing.x) << FRACBITS;
        let y = i32::from(mthing.y) << FRACBITS;
        let z = if flags & info::MF_SPAWNCEILING != 0 { ONCEILINGZ } else { ONFLOORZ };
        let mobj = self.spawn_mobj(x, y, z, i as i32);
        self.mo_mut(mobj).spawnpoint = *mthing;
        let tics = self.mo(mobj).tics;
        if tics > 0 {
            let r = self.rnd.p_random();
            self.mo_mut(mobj).tics = 1 + (r % tics);
        }
        let mflags = self.mo(mobj).flags;
        if mflags & info::MF_COUNTKILL != 0 {
            self.totalkills += 1;
        }
        if mflags & info::MF_COUNTITEM != 0 {
            self.totalitems += 1;
        }
        let m = self.mo_mut(mobj);
        m.angle = ANG45.wrapping_mul((i32::from(mthing.angle) / 45) as u32);
        if mthing.options & MTF_AMBUSH != 0 {
            m.flags |= info::MF_AMBUSH;
        }
    }

    /// `P_LoadThings`: spawns the level's things.
    pub fn load_things(&mut self) {
        let things = std::mem::take(&mut self.level.things);
        for mt in &things {
            // Do not spawn cool, new monsters if !commercial
            if self.gamemode != GameMode::Commercial
                && matches!(mt.type_, 68 | 64 | 88 | 89 | 69 | 67 | 71 | 65 | 66 | 84)
            {
                // The original stops loading things here.
                break;
            }
            self.spawn_map_thing(mt);
        }
        self.level.things = things;
    }

    // ------------------------------------------------------------ player

    /// `P_Thrust`.
    fn thrust(&mut self, pn: usize, angle: u32, mv: Fixed) {
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        let mo = self.players[pn].mo.expect("player has a mobj");
        let m = self.mo_mut(mo);
        m.momx = m.momx.wrapping_add(fixed_mul(mv, finecosine(a)));
        m.momy = m.momy.wrapping_add(fixed_mul(mv, finesine(a)));
    }

    /// `P_CalcHeight`.
    fn calc_height(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        let m = self.mo(mo).clone();
        let leveltime = self.leveltime;
        let onground = self.onground;
        let p = &mut self.players[pn];
        p.bob = fixed_mul(m.momx, m.momx).wrapping_add(fixed_mul(m.momy, m.momy));
        p.bob >>= 2;
        if p.bob > MAXBOB {
            p.bob = MAXBOB;
        }
        if p.cheats & CF_NOMOMENTUM != 0 || !onground {
            p.viewz = m.z.wrapping_add(VIEWHEIGHT);
            if p.viewz > m.ceilingz.wrapping_sub(4 * FRACUNIT) {
                p.viewz = m.ceilingz.wrapping_sub(4 * FRACUNIT);
            }
            p.viewz = m.z.wrapping_add(p.viewheight);
            return;
        }
        let angle = ((FINEANGLES as i32 / 20).wrapping_mul(leveltime) as usize) & FINEMASK;
        let bob = fixed_mul(p.bob / 2, finesine(angle));
        // move viewheight
        if p.playerstate == PST_LIVE {
            p.viewheight += p.deltaviewheight;
            if p.viewheight > VIEWHEIGHT {
                p.viewheight = VIEWHEIGHT;
                p.deltaviewheight = 0;
            }
            if p.viewheight < VIEWHEIGHT / 2 {
                p.viewheight = VIEWHEIGHT / 2;
                if p.deltaviewheight <= 0 {
                    p.deltaviewheight = 1;
                }
            }
            if p.deltaviewheight != 0 {
                p.deltaviewheight += FRACUNIT / 4;
                if p.deltaviewheight == 0 {
                    p.deltaviewheight = 1;
                }
            }
        }
        p.viewz = m.z.wrapping_add(p.viewheight).wrapping_add(bob);
        if p.viewz > m.ceilingz.wrapping_sub(4 * FRACUNIT) {
            p.viewz = m.ceilingz.wrapping_sub(4 * FRACUNIT);
        }
    }

    /// `P_MovePlayer`.
    fn move_player(&mut self, pn: usize) {
        let cmd = self.players[pn].cmd;
        let mo = self.players[pn].mo.expect("player has a mobj");
        {
            let m = self.mo_mut(mo);
            m.angle = m.angle.wrapping_add((i32::from(cmd.angleturn) << 16) as u32);
        }
        // Do not let the player control movement
        //  if not onground.
        let (z, floorz, angle) = {
            let m = self.mo(mo);
            (m.z, m.floorz, m.angle)
        };
        self.onground = z <= floorz;
        if cmd.forwardmove != 0 && self.onground {
            self.thrust(pn, angle, i32::from(cmd.forwardmove) * 2048);
        }
        if cmd.sidemove != 0 && self.onground {
            self.thrust(pn, angle.wrapping_sub(ANG90), i32::from(cmd.sidemove) * 2048);
        }
        if (cmd.forwardmove != 0 || cmd.sidemove != 0) && self.mo(mo).state == info::S_PLAY {
            self.set_mobj_state(mo, info::S_PLAY_RUN1);
        }
    }

    /// `P_PlayerThink`.
    pub fn player_think(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        // fixme: do this in the cheat code
        let cheats = self.players[pn].cheats;
        {
            let m = self.mo_mut(mo);
            if cheats & CF_NOCLIP != 0 {
                m.flags |= info::MF_NOCLIP;
            } else {
                m.flags &= !info::MF_NOCLIP;
            }
        }
        // chain saw run forward
        if self.mo(mo).flags & info::MF_JUSTATTACKED != 0 {
            let p = &mut self.players[pn];
            p.cmd.angleturn = 0;
            p.cmd.forwardmove = (0xc800 / 512) as i8;
            p.cmd.sidemove = 0;
            self.mo_mut(mo).flags &= !info::MF_JUSTATTACKED;
        }
        if self.players[pn].playerstate == PST_DEAD {
            self.death_think(pn);
            return;
        }
        // Move around.
        // Reactiontime is used to prevent movement
        //  for a bit after a teleport.
        if self.mo(mo).reactiontime != 0 {
            self.mo_mut(mo).reactiontime -= 1;
        } else {
            self.move_player(pn);
        }
        self.calc_height(pn);
        let sec = self.level.subsectors[self.mo(mo).subsector].sector;
        if self.level.sectors[sec].special != 0 {
            self.player_in_special_sector(pn);
        }
        // Check for weapon change.
        let cmd = self.players[pn].cmd;
        if cmd.buttons & BT_SPECIAL != 0 {
            self.players[pn].cmd.buttons = 0;
        }
        let cmd = self.players[pn].cmd;
        if cmd.buttons & BT_SPECIAL == 0 && cmd.buttons & BT_CHANGE != 0 {
            self.weapon_change(pn);
        }
        // check for use
        if cmd.buttons & BT_USE != 0 {
            if self.players[pn].usedown == 0 {
                self.use_lines(pn);
                self.players[pn].usedown = 1;
            }
        } else {
            self.players[pn].usedown = 0;
        }
        // cycle psprites
        self.move_psprites(pn);
        // Counters, time dependend power ups.
        let p = &mut self.players[pn];
        // Strength counts up to diminish fade.
        if p.powers[PW_STRENGTH] != 0 {
            p.powers[PW_STRENGTH] += 1;
        }
        if p.powers[PW_INVULNERABILITY] != 0 {
            p.powers[PW_INVULNERABILITY] -= 1;
        }
        if p.powers[PW_INVISIBILITY] != 0 {
            p.powers[PW_INVISIBILITY] -= 1;
            if p.powers[PW_INVISIBILITY] == 0 {
                self.mo_mut(mo).flags &= !info::MF_SHADOW;
            }
        }
        let p = &mut self.players[pn];
        if p.powers[PW_INFRARED] != 0 {
            p.powers[PW_INFRARED] -= 1;
        }
        if p.powers[PW_IRONFEET] != 0 {
            p.powers[PW_IRONFEET] -= 1;
        }
        if p.damagecount != 0 {
            p.damagecount -= 1;
        }
        if p.bonuscount != 0 {
            p.bonuscount -= 1;
        }
        // Handling colormaps.
        if p.powers[PW_INVULNERABILITY] != 0 {
            if p.powers[PW_INVULNERABILITY] > 4 * 32 || p.powers[PW_INVULNERABILITY] & 8 != 0 {
                p.fixedcolormap = INVERSECOLORMAP;
            } else {
                p.fixedcolormap = 0;
            }
        } else if p.powers[PW_INFRARED] != 0 {
            if p.powers[PW_INFRARED] > 4 * 32 || p.powers[PW_INFRARED] & 8 != 0 {
                // almost full bright
                p.fixedcolormap = 1;
            } else {
                p.fixedcolormap = 0;
            }
        } else {
            p.fixedcolormap = 0;
        }
    }

    /// `P_PlayerInSpecialSector`.
    fn player_in_special_sector(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        let sec = self.level.subsectors[self.mo(mo).subsector].sector;
        // Falling, not all the way down yet?
        if self.mo(mo).z != self.level.sectors[sec].floorheight {
            return;
        }
        let ironfeet = self.players[pn].powers[PW_IRONFEET] != 0;
        let lt = self.leveltime;
        // Has hitten ground.
        match self.level.sectors[sec].special {
            5 | 7 => {
                // HELLSLIME / NUKAGE DAMAGE
                if !ironfeet && lt & 0x1f == 0 {
                    let d = if self.level.sectors[sec].special == 5 { 10 } else { 5 };
                    self.sector_damage(mo, d);
                }
            }
            16 | 4 => {
                // SUPER HELLSLIME DAMAGE / STROBE HURT
                if !ironfeet || self.rnd.p_random() < 5 {
                    if lt & 0x1f == 0 {
                        self.sector_damage(mo, 20);
                    }
                }
            }
            9 => {
                // SECRET SECTOR
                self.players[pn].secretcount += 1;
                self.level.sectors[sec].special = 0;
            }
            11 => {
                // EXIT SUPER DAMAGE! (for E1M8 finale)
                self.players[pn].cheats &= !CF_GODMODE;
                if lt & 0x1f == 0 {
                    self.sector_damage(mo, 20);
                }
                if self.players[pn].health <= 10 {
                    self.exit_level(false);
                }
            }
            s => self.missing(&format!("P_PlayerInSpecialSector: unknown special {s}")),
        }
    }

    // ------------------------------------------------------------ psprites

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

    fn psprite_action(&mut self, action: Action, pn: usize, position: usize) {
        match action {
            Action::Raise => self.a_raise(pn, position),
            Action::Lower => self.a_lower(pn, position),
            Action::WeaponReady => self.a_weapon_ready(pn, position),
            Action::Light0 => self.players[pn].extralight = 0,
            Action::Light1 => self.players[pn].extralight = 1,
            Action::Light2 => self.players[pn].extralight = 2,
            other => {
                if !self.weapon_action(other, pn, position) {
                    self.missing(&format!("weapon action {other:?}"))
                }
            }
        }
    }

    /// `P_BringUpWeapon`.
    fn bring_up_weapon(&mut self, pn: usize) {
        let p = &mut self.players[pn];
        if p.pendingweapon == WP_NOCHANGE {
            p.pendingweapon = p.readyweapon;
        }
        let pending = p.pendingweapon;
        if pending == WP_CHAINSAW {
            let mo = self.players[pn].mo.expect("player has a mobj");
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWUP);
        }
        let newstate = WEAPONINFO[pending as usize].upstate;
        let p = &mut self.players[pn];
        p.pendingweapon = WP_NOCHANGE;
        p.psprites[PS_WEAPON].sy = WEAPONBOTTOM;
        self.set_psprite(pn, PS_WEAPON, newstate);
    }

    /// `A_WeaponReady`.
    fn a_weapon_ready(&mut self, pn: usize, position: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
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
        p.psprites[position].sx = FRACUNIT + fixed_mul(p.bob, finecosine(angle));
        angle &= FINEANGLES / 2 - 1;
        p.psprites[position].sy = WEAPONTOP + fixed_mul(p.bob, finesine(angle));
    }

    /// `A_Lower`.
    fn a_lower(&mut self, pn: usize, position: usize) {
        let p = &mut self.players[pn];
        p.psprites[position].sy += LOWERSPEED;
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
    fn a_raise(&mut self, pn: usize, position: usize) {
        let p = &mut self.players[pn];
        p.psprites[position].sy -= RAISESPEED;
        if p.psprites[position].sy > WEAPONTOP {
            return;
        }
        p.psprites[position].sy = WEAPONTOP;
        // The weapon has been raised all the way,
        //  so change to the ready state.
        let newstate = WEAPONINFO[p.readyweapon as usize].readystate;
        self.set_psprite(pn, PS_WEAPON, newstate);
    }

    /// `P_SetupPsprites`.
    fn setup_psprites(&mut self, pn: usize) {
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
    fn move_psprites(&mut self, pn: usize) {
        for i in 0..NUMPSPRITES {
            // a null state means not active
            if let Some(st) = self.players[pn].psprites[i].state {
                // drop tic count and possibly change state
                // a -1 tic count never changes
                if self.players[pn].psprites[i].tics != -1 {
                    self.players[pn].psprites[i].tics -= 1;
                    if self.players[pn].psprites[i].tics == 0 {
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

    // ------------------------------------------------------------ specials

    /// `P_FindMinSurroundingLight`.
    fn find_min_surrounding_light(&self, sec: usize, max: i32) -> i32 {
        let mut min = max;
        for &line in &self.level.sectors[sec].lines {
            let Some(check) = self.level.next_sector(line, sec) else { continue };
            let l = i32::from(self.level.sectors[check].lightlevel);
            if l < min {
                min = l;
            }
        }
        min
    }

    /// `P_FindLowestCeilingSurrounding`.
    fn find_lowest_ceiling_surrounding(&self, sec: usize) -> Fixed {
        let mut height = i32::MAX;
        for &line in &self.level.sectors[sec].lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            if self.level.sectors[other].ceilingheight < height {
                height = self.level.sectors[other].ceilingheight;
            }
        }
        height
    }

    /// `P_SpawnSpecials`.
    pub fn spawn_specials(&mut self) {
        // levelTimer: no deathmatch time limit here.
        //  Init special SECTORs.
        for i in 0..self.level.sectors.len() {
            let special = self.level.sectors[i].special;
            match special {
                1 => self.spawn_light_flash(i),
                2 => self.spawn_strobe_flash(i, FASTDARK, false),
                3 => self.spawn_strobe_flash(i, SLOWDARK, false),
                4 => {
                    // STROBE FAST/DEATH SLIME
                    self.spawn_strobe_flash(i, FASTDARK, false);
                    self.level.sectors[i].special = 4;
                }
                8 => self.spawn_glowing_light(i),
                9 => self.totalsecret += 1,
                10 => self.spawn_door_close_in_30(i),
                12 => self.spawn_strobe_flash(i, SLOWDARK, true),
                13 => self.spawn_strobe_flash(i, FASTDARK, true),
                14 => self.spawn_door_raise_in_5_mins(i),
                17 => self.spawn_fire_flicker(i),
                _ => {}
            }
        }
        //  Init line EFFECTs
        self.linespeciallist.clear();
        for i in 0..self.level.lines.len() {
            if self.level.lines[i].special == 48 {
                if self.linespeciallist.len() >= MAXLINEANIMS {
                    self.missing("Too many scrolling wall linedefs! (Vanilla limit is 64)");
                    break;
                }
                self.linespeciallist.push(i);
            }
        }
        //  Init other misc stuff
        self.buttonlist = [Button::default(); MAXBUTTONS];
    }

    /// `P_UpdateSpecials` (the texture and flat animations only change the
    /// renderer's translation tables; see `RenderData`).
    pub fn update_specials(&mut self) {
        //  ANIMATE LINE SPECIALS
        for k in 0..self.linespeciallist.len() {
            let line = self.linespeciallist[k];
            if self.level.lines[line].special == 48 {
                // EFFECT FIRSTCOL SCROLL +
                let s = self.level.lines[line].sidenum[0] as u16 as usize;
                let side = &mut self.level.sides[s];
                side.textureoffset = side.textureoffset.wrapping_add(FRACUNIT);
            }
        }
        //  DO BUTTONS
        for i in 0..MAXBUTTONS {
            if self.buttonlist[i].btimer != 0 {
                self.buttonlist[i].btimer -= 1;
                if self.buttonlist[i].btimer == 0 {
                    let b = self.buttonlist[i];
                    if let Some(line) = b.line {
                        let sd = self.level.lines[line].sidenum[0] as u16 as usize;
                        match b.where_ {
                            0 => self.level.sides[sd].toptexture = b.btexture as i16,
                            1 => self.level.sides[sd].midtexture = b.btexture as i16,
                            2 => self.level.sides[sd].bottomtexture = b.btexture as i16,
                            _ => {}
                        }
                    }
                    self.start_sound(SoundOrigin::Button(i), sounds::SFX_SWTCHN);
                    self.buttonlist[i] = Button::default();
                }
            }
        }
    }

    /// `P_RespawnSpecials`: only respawns items in deathmatch 2.
    fn respawn_specials(&mut self) {
        if self.deathmatch != 2 {
            return;
        }
        self.missing("P_RespawnSpecials");
    }

    /// `P_SpawnFireFlicker`.
    fn spawn_fire_flicker(&mut self, sec: usize) {
        // Note that we are resetting sector attributes.
        // Nothing special about it during gameplay.
        self.level.sectors[sec].special = 0;
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let minlight = self.find_min_surrounding_light(sec, maxlight) + 16;
        self.add_thinker(ThinkerKind::FireFlicker(FireFlicker { sector: sec, count: 4, maxlight, minlight }));
    }

    /// `T_FireFlicker`.
    fn t_fire_flicker(&mut self, id: usize) {
        let ThinkerKind::FireFlicker(mut f) = self.thinkers[id].kind else { return };
        f.count -= 1;
        if f.count == 0 {
            let amount = (self.rnd.p_random() & 3) * 16;
            let s = &mut self.level.sectors[f.sector];
            if i32::from(s.lightlevel) - amount < f.minlight {
                s.lightlevel = f.minlight as i16;
            } else {
                s.lightlevel = (f.maxlight - amount) as i16;
            }
            f.count = 4;
        }
        self.thinkers[id].kind = ThinkerKind::FireFlicker(f);
    }

    /// `P_SpawnLightFlash`.
    fn spawn_light_flash(&mut self, sec: usize) {
        // nothing special about it during gameplay
        self.level.sectors[sec].special = 0;
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let minlight = self.find_min_surrounding_light(sec, maxlight);
        let id = self.add_thinker(ThinkerKind::LightFlash(LightFlash {
            sector: sec,
            count: 0,
            maxlight,
            minlight,
            maxtime: 64,
            mintime: 7,
        }));
        let count = (self.rnd.p_random() & 64) + 1;
        if let ThinkerKind::LightFlash(f) = &mut self.thinkers[id].kind {
            f.count = count;
        }
    }

    /// `T_LightFlash`.
    fn t_light_flash(&mut self, id: usize) {
        let ThinkerKind::LightFlash(mut f) = self.thinkers[id].kind else { return };
        f.count -= 1;
        if f.count == 0 {
            if i32::from(self.level.sectors[f.sector].lightlevel) == f.maxlight {
                self.level.sectors[f.sector].lightlevel = f.minlight as i16;
                f.count = (self.rnd.p_random() & f.mintime) + 1;
            } else {
                self.level.sectors[f.sector].lightlevel = f.maxlight as i16;
                f.count = (self.rnd.p_random() & f.maxtime) + 1;
            }
        }
        self.thinkers[id].kind = ThinkerKind::LightFlash(f);
    }

    /// `P_SpawnStrobeFlash`.
    pub(crate) fn spawn_strobe_flash(&mut self, sec: usize, fast_or_slow: i32, in_sync: bool) {
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let mut minlight = self.find_min_surrounding_light(sec, maxlight);
        if minlight == maxlight {
            minlight = 0;
        }
        // nothing special about it during gameplay
        self.level.sectors[sec].special = 0;
        let id = self.add_thinker(ThinkerKind::Strobe(Strobe {
            sector: sec,
            count: 0,
            minlight,
            maxlight,
            darktime: fast_or_slow,
            brighttime: STROBEBRIGHT,
        }));
        let count = if !in_sync { (self.rnd.p_random() & 7) + 1 } else { 1 };
        if let ThinkerKind::Strobe(f) = &mut self.thinkers[id].kind {
            f.count = count;
        }
    }

    /// `T_StrobeFlash`.
    fn t_strobe_flash(&mut self, id: usize) {
        let ThinkerKind::Strobe(mut f) = self.thinkers[id].kind else { return };
        f.count -= 1;
        if f.count == 0 {
            let s = &mut self.level.sectors[f.sector];
            if i32::from(s.lightlevel) == f.minlight {
                s.lightlevel = f.maxlight as i16;
                f.count = f.brighttime;
            } else {
                s.lightlevel = f.minlight as i16;
                f.count = f.darktime;
            }
        }
        self.thinkers[id].kind = ThinkerKind::Strobe(f);
    }

    /// `P_SpawnGlowingLight`.
    fn spawn_glowing_light(&mut self, sec: usize) {
        let maxlight = i32::from(self.level.sectors[sec].lightlevel);
        let minlight = self.find_min_surrounding_light(sec, maxlight);
        self.add_thinker(ThinkerKind::Glow(Glow { sector: sec, minlight, maxlight, direction: -1 }));
        self.level.sectors[sec].special = 0;
    }

    /// `T_Glow`.
    fn t_glow(&mut self, id: usize) {
        let ThinkerKind::Glow(mut g) = self.thinkers[id].kind else { return };
        let s = &mut self.level.sectors[g.sector];
        match g.direction {
            -1 => {
                // DOWN
                s.lightlevel = s.lightlevel.wrapping_sub(GLOWSPEED);
                if i32::from(s.lightlevel) <= g.minlight {
                    s.lightlevel = s.lightlevel.wrapping_add(GLOWSPEED);
                    g.direction = 1;
                }
            }
            1 => {
                // UP
                s.lightlevel = s.lightlevel.wrapping_add(GLOWSPEED);
                if i32::from(s.lightlevel) >= g.maxlight {
                    s.lightlevel = s.lightlevel.wrapping_sub(GLOWSPEED);
                    g.direction = -1;
                }
            }
            _ => {}
        }
        self.thinkers[id].kind = ThinkerKind::Glow(g);
    }

    /// `P_SpawnDoorCloseIn30`.
    fn spawn_door_close_in_30(&mut self, sec: usize) {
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
    fn spawn_door_raise_in_5_mins(&mut self, sec: usize) {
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

    // ------------------------------------------------------------ enemies

    /// `P_LookForPlayers`.
    fn look_for_players(&mut self, actor: usize, allaround: bool) -> bool {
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
    fn a_look(&mut self, actor: usize) {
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
}

impl World {
    pub(crate) fn move_psprites_pub(&mut self, pn: usize) {
        self.move_psprites(pn);
    }
    pub(crate) fn calc_height_pub(&mut self, pn: usize) {
        self.calc_height(pn);
    }
    pub(crate) fn set_onground(&mut self, v: bool) {
        self.onground = v;
    }
    pub(crate) fn spawn_strobe_flash_pub(&mut self, sec: usize, fast_or_slow: i32, in_sync: bool) {
        self.spawn_strobe_flash(sec, fast_or_slow, in_sync);
    }
}
