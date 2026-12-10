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


use crate::fixed::{Fixed, FRACBITS, FRACUNIT};
use crate::info::{self, MobjInfo, State};
use crate::level::{Level, MapThing, MAPBLOCKSHIFT};

use crate::random::Random;

use crate::tables::ANG45;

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
pub const PW_ALLMAP: usize = 4;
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

pub const MAXBOB: Fixed = 0x100000;
pub const WEAPONBOTTOM: Fixed = 128 * FRACUNIT;
pub const WEAPONTOP: Fixed = 32 * FRACUNIT;
pub const RAISESPEED: Fixed = FRACUNIT * 6;
pub const LOWERSPEED: Fixed = FRACUNIT * 6;
pub const INVERSECOLORMAP: i32 = 32;

pub const GLOWSPEED: i16 = 8;
pub const STROBEBRIGHT: i32 = 5;
pub const FASTDARK: i32 = 15;
pub const SLOWDARK: i32 = 35;
pub const VDOORSPEED: Fixed = FRACUNIT * 2;
pub const VDOORWAIT: i32 = 150;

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

pub const GA_NOTHING: i32 = 0;
pub const GA_LOADLEVEL: i32 = 1;
pub const GA_NEWGAME: i32 = 2;
pub const GA_LOADGAME: i32 = 3;
pub const GA_SAVEGAME: i32 = 4;
pub const GA_PLAYDEMO: i32 = 5;
pub const GA_COMPLETED: i32 = 6;
pub const GA_VICTORY: i32 = 7;
pub const GA_WORLDDONE: i32 = 8;

pub const SK_BABY: i32 = 0;
pub const SK_EASY: i32 = 1;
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
    Ceiling(Ceiling),
    Floor(FloorMove),
    Plat(Plat),
}

/// `ceiling_t`. `thinking` is false while the original's thinker function
/// is NULL (in stasis).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ceiling {
    pub thinking: bool,
    pub type_: i32,
    pub sector: usize,
    pub bottomheight: Fixed,
    pub topheight: Fixed,
    pub speed: Fixed,
    pub crush: bool,
    pub direction: i32,
    pub tag: i32,
    pub olddirection: i32,
}

/// `floormove_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FloorMove {
    pub type_: i32,
    pub crush: bool,
    pub sector: usize,
    pub direction: i32,
    pub newspecial: i32,
    pub texture: i16,
    pub floordestheight: Fixed,
    pub speed: Fixed,
}

/// `plat_t`. `thinking` is false while the original's thinker function is
/// NULL (in stasis).
#[derive(Clone, Copy, Debug, Default)]
pub struct Plat {
    pub thinking: bool,
    pub sector: usize,
    pub speed: Fixed,
    pub low: Fixed,
    pub high: Fixed,
    pub wait: i32,
    pub count: i32,
    pub status: i32,
    pub oldstatus: i32,
    pub crush: bool,
    pub tag: i32,
    pub type_: i32,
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
    pub soundorg: (Fixed, Fixed),
}

/// Where a sound comes from (`S_StartSound`'s origin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundOrigin {
    None,
    Mobj(usize),
    Sector(usize),
    Button(usize),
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
    /// `fastparm` (-fast).
    pub fastparm: bool,
    /// `I_Quit` was called.
    pub quit: bool,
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
    /// Set when the simulation reached code the port does not have yet.
    pub unimplemented: Option<String>,
    /// `onground` of p_user.c.
    pub(crate) onground: bool,
    /// p_map.c / p_maputl.c globals (map.rs).
    pub mv: crate::map::MapVars,
    /// p_spec.c family globals: active ceilings and plats, switches (spec.rs).
    pub sv: crate::spec::SpecVars,
    /// The sound system (sound.rs).
    pub snd: crate::sound::SoundSystem,
    /// `skyflatnum`.
    pub skyflatnum: i32,
    /// `textureheight[]` of r_data.c (fixed point), by texture number.
    pub textureheight: Vec<Fixed>,
    /// `gameaction` requests the simulation makes (exit level, ...).
    pub gameaction: i32,
    /// `secretexit` of g_game.c.
    pub secretexit: bool,
    /// The IWAD has a MAP31 lump (for `G_SecretExitLevel`).
    pub has_map31: bool,
    /// `gametic` (the tic `G_Ticker` is running; `A_Tracer` reads it).
    pub gametic: i32,
    /// The boss brain's spawn targets and toggles (monsters.rs).
    pub brain: crate::monsters::BrainVars,
    /// `PIT_VileCheck`'s globals (monsters.rs).
    pub vile: crate::monsters::VileVars,
    /// `ST_Start` and `HU_Start` are due: `P_SpawnPlayer` spawned the
    /// console player, who owned these weapons then.
    pub st_start: Option<[i32; NUMWEAPONS]>,
    /// `automapactive` (kept by the main loop) and `P_KillMobj`'s request
    /// to stop the automap.
    pub automapactive: bool,
    pub am_stop: bool,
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
            fastparm: false,
            quit: false,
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
            unimplemented: None,
            onground: false,
            mv: Default::default(),
            sv: Default::default(),
            snd: Default::default(),
            skyflatnum: 0,
            textureheight: Vec::new(),
            gameaction: 0,
            secretexit: false,
            has_map31: false,
            gametic: 0,
            brain: Default::default(),
            vile: Default::default(),
            st_start: None,
            automapactive: false,
            am_stop: false,
        }
    }

    /// `I_Quit`: the run ends (the main loop stops as it does for a
    /// part that is not ported).
    pub fn quit(&mut self) {
        self.quit = true;
        self.missing("I_Quit");
    }

    pub(crate) fn missing(&mut self, what: &str) {
        if self.unimplemented.is_none() {
            self.unimplemented = Some(what.to_string());
        }
    }

    /// `G_ExitLevel`.
    pub fn exit_level(&mut self) {
        self.secretexit = false;
        self.gameaction = GA_COMPLETED;
    }

    /// `G_SecretExitLevel`.
    pub fn secret_exit_level(&mut self) {
        // IF NO WOLF3D LEVELS, NO SECRET EXIT!
        self.secretexit = !(self.gamemode == GameMode::Commercial && !self.has_map31);
        self.gameaction = GA_COMPLETED;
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

    pub(crate) fn is_mobj(&self, id: usize) -> bool {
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
                        if c.thinking {
                            self.t_move_ceiling(id)
                        }
                    }
                    ThinkerKind::Floor(_) => self.t_move_floor(id),
                    ThinkerKind::Plat(p) => {
                        if p.thinking {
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

    /// `P_RemoveMobj`.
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
        // wake up the status bar and the heads up text
        if pn == self.consoleplayer {
            self.st_start = Some(self.players[pn].weaponowned);
        }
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

}
