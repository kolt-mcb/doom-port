//! Starting a game from the command line: the parts of `D_DoomMain`
//! (d_main.c), `G_InitNew`/`G_DoLoadLevel`/`G_Ticker` (g_game.c),
//! `P_SetupLevel` (p_setup.c) and the music of `S_Init`/`S_Start`
//! (s_sound.c) that a `-warp` start runs, up to the first frame.

use crate::info;
use crate::level::Level;
use crate::rdata::RenderData;
use crate::sounds;
use crate::trace::Fnv64;
use crate::wad::{Wad, WadError};
use crate::world::{GameMode, GameVersion, World, MAXPLAYERS, PST_REBORN, SK_NIGHTMARE};

/// Something the sound and music device is told, in order (`M ...`
/// lines of the trace).
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_copy_implementations)]
pub enum MusicEvent {
    Volume(i32),
    Register { len: usize, hash: u64 },
    Play { looping: bool },
    Stop,
    Unregister,
}

/// The command-line options `D_DoomMain` reads for a game.
#[derive(Clone, Debug)]
pub struct Options {
    pub startskill: i32,
    pub startepisode: i32,
    pub startmap: i32,
    pub autostart: bool,
    pub nomonsters: bool,
    pub respawnparm: bool,
    pub fastparm: bool,
}

/// `M_CheckParmWithArgs`: index of `name` (case-insensitive) when it is
/// followed by at least `n` more arguments.
fn check_parm(args: &[Vec<u8>], name: &str, n: usize) -> Option<usize> {
    // myargv[0] is the program; the search starts at 1.
    (1..args.len()).find(|&i| args[i].eq_ignore_ascii_case(name.as_bytes()) && i + n < args.len())
}

/// `atoi`.
fn atoi(s: &[u8]) -> i32 {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let mut v: i32 = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add(i32::from(s[i] - b'0'));
        i += 1;
    }
    if neg {
        v.wrapping_neg()
    } else {
        v
    }
}

fn first_char(s: &[u8]) -> i32 {
    i32::from(s.first().copied().unwrap_or(0) as i8)
}

impl Options {
    /// The options of `argv` (`argv[0]` is the program name).
    pub fn parse(args: &[Vec<u8>], gamemode: GameMode) -> Options {
        let mut o = Options {
            startskill: 2, // sk_medium
            startepisode: 1,
            startmap: 1,
            autostart: false,
            nomonsters: check_parm(args, "-nomonsters", 0).is_some(),
            respawnparm: check_parm(args, "-respawn", 0).is_some(),
            fastparm: check_parm(args, "-fast", 0).is_some(),
        };
        if let Some(p) = check_parm(args, "-skill", 1) {
            o.startskill = first_char(&args[p + 1]) - i32::from(b'1');
            o.autostart = true;
        }
        if let Some(p) = check_parm(args, "-episode", 1) {
            o.startepisode = first_char(&args[p + 1]) - i32::from(b'0');
            o.startmap = 1;
            o.autostart = true;
        }
        if let Some(p) = check_parm(args, "-warp", 1) {
            if gamemode == GameMode::Commercial {
                o.startmap = atoi(&args[p + 1]);
            } else {
                o.startepisode = first_char(&args[p + 1]) - i32::from(b'0');
                o.startmap = if p + 2 < args.len() { first_char(&args[p + 2]) - i32::from(b'0') } else { 1 };
            }
            o.autostart = true;
        }
        o
    }
}

/// `D_IdentifyVersion` and the game version `D_SetGameVersion` picks for
/// an IWAD with no `-gameversion`.
pub fn identify_version(wad: &Wad, iwad_name: &[u8]) -> Result<(GameMode, GameVersion), WadError> {
    let base = iwad_name.rsplit(|&c| c == b'/').next().unwrap_or(iwad_name).to_ascii_lowercase();
    let doom2_names: [&[u8]; 4] = [b"doom2.wad", b"plutonia.wad", b"tnt.wad", b"freedoom2.wad"];
    let doom1_names: [&[u8]; 3] = [b"doom.wad", b"doom1.wad", b"freedoom1.wad"];
    let doom2 = if doom2_names.contains(&base.as_slice()) {
        true
    } else if doom1_names.contains(&base.as_slice()) {
        false
    } else {
        let mut found = None;
        for i in 0..wad.num_lumps() {
            let n = wad.lumps[i as usize].name_str().to_ascii_uppercase();
            if n == b"MAP01" {
                found = Some(true);
                break;
            } else if n == b"E1M1" {
                found = Some(false);
                break;
            }
        }
        found.ok_or_else(|| WadError("Unknown or invalid IWAD file.".into()))?
    };
    if doom2 {
        let version = if base == b"plutonia.wad" || base == b"tnt.wad" { GameVersion::Final } else { GameVersion::Doom19 };
        return Ok((GameMode::Commercial, version));
    }
    if wad.check_num_for_name(b"E4M1") > 0 {
        Ok((GameMode::Retail, GameVersion::Ultimate))
    } else if wad.check_num_for_name(b"E3M1") > 0 {
        Ok((GameMode::Registered, GameVersion::Doom19))
    } else {
        Ok((GameMode::Shareware, GameVersion::Doom19))
    }
}

/// A game in progress: the WAD, the renderer's tables, the world and the
/// music the game asked for.
pub struct Game {
    pub wad: Wad,
    pub rd: RenderData,
    pub world: World,
    pub opts: Options,
    pub music: Vec<MusicEvent>,
    /// `mus_playing`: the music number playing.
    pub mus_playing: Option<i32>,
    pub skytexture: i32,
    pub skyflatnum: i32,
    /// `gametic`.
    pub gametic: i32,
}

impl Game {
    /// `D_DoomMain` up to (not including) `D_DoomLoop`, for an IWAD that is
    /// already loaded. `args` is the whole command line. Returns `None`
    /// when the command line does not start a game (`D_StartTitle`).
    pub fn start(mut wad: Wad, iwad_name: &[u8], args: &[Vec<u8>]) -> Result<Option<Game>, WadError> {
        let (gamemode, gameversion) = identify_version(&wad, iwad_name)?;
        let opts = Options::parse(args, gamemode);
        // R_Init
        let rd = RenderData::init(&mut wad)?;
        let mut world = World::new(gamemode, gameversion);
        world.nomonsters = opts.nomonsters;
        // P_Init: P_InitSwitchList.
        world.switchlist = crate::spec::init_switch_list(&rd, gamemode)?;
        world.textureheight = rd.textureheight.clone();
        // The harness's sound device: each sfx's play time.
        for (i, sfx) in sounds::S_SFX.iter().enumerate().skip(1) {
            let name = format!("ds{}", sfx.name);
            let l = wad.check_num_for_name(name.as_bytes());
            if l >= 0 {
                let d = wad.cache_lump_num(l)?;
                if d.len() >= 8 {
                    let rate = u32::from(d[2]) | (u32::from(d[3]) << 8);
                    let samples = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
                    if rate != 0 {
                        world.snd.sfx_len[i] = ((u64::from(samples) * 1000) / u64::from(rate)) as u32;
                    }
                }
            }
        }
        let mut g = Game {
            wad,
            rd,
            world,
            opts,
            music: Vec::new(),
            mus_playing: None,
            skytexture: 0,
            skyflatnum: 0,
            gametic: 0,
        };
        // S_Init (sfxVolume * 8, musicVolume * 8) with the default config.
        g.push_music(MusicEvent::Volume(8 * 8));
        if !g.opts.autostart {
            return Ok(None);
        }
        let (skill, episode, map) = (g.opts.startskill, g.opts.startepisode, g.opts.startmap);
        g.init_new(skill, episode, map)?;
        Ok(Some(g))
    }

    /// `G_InitNew`.
    pub fn init_new(&mut self, mut skill: i32, mut episode: i32, mut map: i32) -> Result<(), WadError> {
        let w = &mut self.world;
        if skill > SK_NIGHTMARE {
            skill = SK_NIGHTMARE;
        }
        if w.gameversion >= GameVersion::Ultimate {
            if episode == 0 {
                episode = 4;
            }
        } else {
            episode = episode.clamp(1, 3);
        }
        if episode > 1 && w.gamemode == GameMode::Shareware {
            episode = 1;
        }
        if map < 1 {
            map = 1;
        }
        if map > 9 && w.gamemode != GameMode::Commercial {
            map = 9;
        }
        w.rnd.clear();
        w.respawnmonsters = skill == SK_NIGHTMARE || self.opts.respawnparm;
        if self.opts.fastparm || (skill == SK_NIGHTMARE && w.gameskill != SK_NIGHTMARE) {
            for i in info::S_SARG_RUN1..=info::S_SARG_PAIN2 {
                w.states[i as usize].tics >>= 1;
            }
            w.mobjinfo[info::MT_BRUISERSHOT as usize].speed = 20 << 16;
            w.mobjinfo[info::MT_HEADSHOT as usize].speed = 20 << 16;
            w.mobjinfo[info::MT_TROOPSHOT as usize].speed = 20 << 16;
        } else if skill != SK_NIGHTMARE && w.gameskill == SK_NIGHTMARE {
            for i in info::S_SARG_RUN1..=info::S_SARG_PAIN2 {
                w.states[i as usize].tics <<= 1;
            }
            w.mobjinfo[info::MT_BRUISERSHOT as usize].speed = 15 << 16;
            w.mobjinfo[info::MT_HEADSHOT as usize].speed = 10 << 16;
            w.mobjinfo[info::MT_TROOPSHOT as usize].speed = 10 << 16;
        }
        // force players to be initialized upon first level load
        for p in w.players.iter_mut() {
            p.playerstate = PST_REBORN;
        }
        w.gameepisode = episode;
        w.gamemap = map;
        w.gameskill = skill;
        // Set the sky to use (the sky never changes in Doom II).
        let sky: &[u8] = if w.gamemode == GameMode::Commercial {
            if map < 12 {
                b"SKY1"
            } else if map < 21 {
                b"SKY2"
            } else {
                b"SKY3"
            }
        } else {
            match episode {
                2 => b"SKY2",
                3 => b"SKY3",
                4 => b"SKY4",
                _ => b"SKY1",
            }
        };
        self.skytexture = self.rd.texture_num_for_name(sky)?;
        self.do_load_level()
    }

    /// `G_DoLoadLevel`.
    pub fn do_load_level(&mut self) -> Result<(), WadError> {
        // Set the sky map.
        self.skyflatnum = self.rd.flat_num_for_name(&self.wad, b"F_SKY1")?;
        let w = &mut self.world;
        if w.gamemode == GameMode::Commercial
            && (w.gameversion == GameVersion::Final2 || w.gameversion == GameVersion::Chex)
        {
            let map = w.gamemap;
            let sky: &[u8] = if map < 12 {
                b"SKY1"
            } else if map < 21 {
                b"SKY2"
            } else {
                b"SKY3"
            };
            self.skytexture = self.rd.texture_num_for_name(sky)?;
        }
        let w = &mut self.world;
        for i in 0..MAXPLAYERS {
            if w.playeringame[i] && w.players[i].playerstate == crate::world::PST_DEAD {
                w.players[i].playerstate = PST_REBORN;
            }
            w.players[i].frags = [0; MAXPLAYERS];
        }
        let (episode, map) = (w.gameepisode, w.gamemap);
        self.setup_level(episode, map)
    }

    /// `P_SetupLevel`.
    pub fn setup_level(&mut self, episode: i32, map: i32) -> Result<(), WadError> {
        let w = &mut self.world;
        w.totalkills = 0;
        w.totalitems = 0;
        w.totalsecret = 0;
        for p in w.players.iter_mut() {
            p.killcount = 0;
            p.secretcount = 0;
            p.itemcount = 0;
        }
        // Initial height of PointOfView
        // will be set by player think.
        let cp = w.consoleplayer;
        w.players[cp].viewz = 1;
        // Make sure all sounds are stopped before Z_FreeTags.
        self.s_start()?;
        let w = &mut self.world;
        w.init_thinkers();
        // find map name
        let lumpname = if w.gamemode == GameMode::Commercial {
            if map < 10 {
                format!("map0{map}")
            } else {
                format!("map{map}")
            }
        } else {
            let e = (b'0' as i32 + episode) as u8 as char;
            let m = (b'0' as i32 + map) as u8 as char;
            format!("E{e}M{m}")
        };
        let lumpnum = self.wad.get_num_for_name(lumpname.as_bytes())?;
        self.world.leveltime = 0;
        // note: most of this ordering is important
        self.world.level = Level::load(&mut self.wad, &self.rd, lumpnum)?;
        let w = &mut self.world;
        w.deathmatchstarts.clear();
        w.load_things();
        // clear special respawning que
        w.iquehead = 0;
        w.iquetail = 0;
        // set up world state
        w.spawn_specials();
        w.activeceilings = [None; crate::spec::MAXCEILINGS];
        w.buttonlist = [crate::world::Button::default(); crate::world::MAXBUTTONS];
        w.activeplats = [None; crate::spec::MAXPLATS];
        w.skyflatnum = self.skyflatnum;
        Ok(())
    }

    /// `S_Start`: the level's music (no sound is playing at a level start
    /// from the command line).
    fn s_start(&mut self) -> Result<(), WadError> {
        // kill all playing sounds at start of level
        self.world.stop_all_channels();
        let w = &self.world;
        let mnum = if w.gamemode == GameMode::Commercial {
            sounds::MUS_RUNNIN + w.gamemap - 1
        } else {
            const SPMUS: [i32; 9] = [
                sounds::MUS_E3M4, // American     e4m1
                sounds::MUS_E3M2, // Romero       e4m2
                sounds::MUS_E3M3, // Shawn        e4m3
                sounds::MUS_E1M5, // American     e4m4
                sounds::MUS_E2M7, // Tim          e4m5
                sounds::MUS_E2M4, // Romero       e4m6
                sounds::MUS_E2M6, // J.Anderson   e4m7 CHIRON.WAD
                sounds::MUS_E2M5, // Shawn        e4m8
                sounds::MUS_E1M9, // Tim          e4m9
            ];
            if w.gameepisode < 4 {
                sounds::MUS_E1M1 + (w.gameepisode - 1) * 9 + w.gamemap - 1
            } else {
                SPMUS[(w.gamemap - 1) as usize]
            }
        };
        self.change_music(mnum, true)
    }

    /// `S_ChangeMusic`.
    pub fn change_music(&mut self, mut musicnum: i32, looping: bool) -> Result<(), WadError> {
        // The OPL device plays d_introa for d_intro.
        if musicnum == sounds::MUS_INTRO {
            musicnum = sounds::MUS_INTROA;
        }
        if musicnum <= sounds::MUS_NONE || musicnum >= sounds::NUMMUSIC as i32 {
            return Err(WadError(format!("Bad music number {musicnum}")));
        }
        if self.mus_playing == Some(musicnum) {
            return Ok(());
        }
        // shutdown old music
        self.stop_music();
        let name = format!("d_{}", sounds::S_MUSIC_NAMES[musicnum as usize]);
        let lump = self.wad.get_num_for_name(name.as_bytes())?;
        let data = self.wad.cache_lump_num(lump)?;
        let ev = MusicEvent::Register { len: data.len(), hash: Fnv64::hash(data) };
        self.push_music(ev);
        self.push_music(MusicEvent::Play { looping });
        self.mus_playing = Some(musicnum);
        Ok(())
    }

    /// `S_StopMusic`.
    pub fn stop_music(&mut self) {
        if self.mus_playing.is_some() {
            self.push_music(MusicEvent::Stop);
            self.push_music(MusicEvent::Unregister);
            self.mus_playing = None;
        }
    }

    /// `G_Ticker` for a level with no input: every player's ticcmd is
    /// empty, then `P_Ticker`, and `ST_Ticker`'s draw of `M_Random` (the
    /// status bar face's random number).
    pub fn ticker_level(&mut self) {
        for p in self.world.players.iter_mut() {
            p.cmd = Default::default();
        }
        self.world.ticker();
        // ST_Ticker: st_randomnumber = M_Random ()
        self.world.rnd.m_random();
        self.gametic += 1;
    }
}

/// The screen melt of f_wipe.c, without the pixels: how many frames
/// `D_Display`'s wipe loop presents when every call advances one tic.
/// Draws the 320 `M_Random`s of `wipe_initMelt`.
pub fn wipe_melt_frames(rnd: &mut crate::random::Random, width: i32, height: i32) -> i32 {
    // wipe_initMelt: setup initial column positions
    // (y<0 => not ready to scroll yet)
    let w = width as usize;
    let mut y = vec![0i32; w];
    y[0] = -(rnd.m_random() % 16);
    for i in 1..w {
        let r = (rnd.m_random() % 3) - 1;
        y[i] = y[i - 1] + r;
        if y[i] > 0 {
            y[i] = 0;
        } else if y[i] == -16 {
            y[i] = -15;
        }
    }
    // wipe_doMelt with ticks = 1, once per frame, on width/2 columns.
    let mut frames = 0;
    loop {
        frames += 1;
        let mut done = true;
        for yi in y.iter_mut().take(w / 2) {
            if *yi < 0 {
                *yi += 1;
                done = false;
            } else if *yi < height {
                let mut dy = if *yi < 16 { *yi + 1 } else { 8 };
                if *yi + dy >= height {
                    dy = height - *yi;
                }
                *yi += dy;
                done = false;
            }
        }
        if done {
            return frames;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::Random;

    fn args(a: &[&str]) -> Vec<Vec<u8>> {
        a.iter().map(|s| s.as_bytes().to_vec()).collect()
    }

    #[test]
    fn command_line() {
        let o = Options::parse(&args(&["doomref", "-iwad", "x.wad", "-warp", "1", "7", "-skill", "5"]), GameMode::Retail);
        assert_eq!((o.startepisode, o.startmap, o.startskill, o.autostart), (1, 7, 4, true));
        let o = Options::parse(&args(&["doomref", "-warp", "12", "-nomonsters"]), GameMode::Commercial);
        assert_eq!((o.startmap, o.startskill, o.nomonsters), (12, 2, true));
        assert!(!Options::parse(&args(&["doomref"]), GameMode::Commercial).autostart);
        assert_eq!(atoi(b" -42x"), -42);
    }

    #[test]
    fn melt() {
        // After G_InitNew's M_ClearRandom and one ST_Ticker draw.
        let mut r = Random::new();
        r.m_random();
        assert_eq!(wipe_melt_frames(&mut r, 320, 200), 42);
        assert_eq!(r.rndindex, 65);
    }

    #[test]
    fn start_map12() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ref/wads/freedoom2.wad");
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let a = args(&["doomref", "-iwad", path, "-warp", "12", "-skill", "4"]);
        let mut g = Game::start(wad, path.as_bytes(), &a).unwrap().unwrap();
        assert_eq!(g.music[0], MusicEvent::Volume(64));
        let w = &g.world;
        assert_eq!((w.gamemap, w.gameskill, w.gamemode), (12, 3, GameMode::Commercial));
        assert_eq!((w.level.vertexes.len(), w.level.sectors.len(), w.level.lines.len()), (6778, 863, 7245));
        assert_eq!((w.totalkills, w.totalitems, w.totalsecret), (188, 43, 5));
        g.ticker_level();
        assert_eq!(g.world.leveltime, 1);
        assert_eq!((g.world.rnd.prndindex, g.world.rnd.rndindex), (110, 1));
        assert!(g.world.unimplemented.is_none());
    }
}

impl Game {
    /// Records a music device call, and writes its line to the trace
    /// stream in order with the sound lines.
    pub fn push_music(&mut self, ev: MusicEvent) {
        let line = match ev {
            MusicEvent::Volume(v) => format!("M volume {v}\n"),
            MusicEvent::Register { len, hash } => format!("M register {len} {hash:016x}\n"),
            MusicEvent::Play { looping } => format!("M play {}\n", i32::from(looping)),
            MusicEvent::Stop => "M stop\n".to_string(),
            MusicEvent::Unregister => "M unregister\n".to_string(),
        };
        self.world.out.extend_from_slice(line.as_bytes());
        self.music.push(ev);
    }
}
