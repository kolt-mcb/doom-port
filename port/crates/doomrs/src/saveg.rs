//! Savegames (p_saveg.c): the header, the players, the world, the mobjs
//! and the specials, in the original's byte layout (so the vanilla size
//! limit trips at the same point). Pointers are written as the original
//! writes them, but only whether they are null is ever read back.
//!
//! The original's quirks are kept: loading puts every mobj before every
//! special in the thinker list, sets each mobj's floorz/ceilingz from its
//! sector, clears every target and tracer, and drops plats in stasis and
//! fire flickers, which it never saves.

use crate::level::MapThing;
use crate::wad::WadError;
use crate::world::{
    Ceiling, Door, FloorMove, Glow, LightFlash, Mobj, Plat, Player, PspDef, Strobe, ThinkerKind, TicCmd, World,
    MAXPLAYERS, NUMAMMO, NUMCARDS, NUMPOWERS, NUMPSPRITES, NUMWEAPONS,
};

/// `SAVESTRINGSIZE`.
pub const SAVESTRINGSIZE: usize = 24;
const VERSIONSIZE: usize = 16;
/// `SAVEGAMESIZE`: the vanilla limit (`vanilla_savegame_limit` is on).
pub const SAVEGAMESIZE: usize = 0x2c000;
const SAVEGAME_EOF: u8 = 0x1d;
/// "version 109".
const VERSION: &[u8] = b"version 109";

const TC_END: u8 = 0;
const TC_MOBJ: u8 = 1;
const TC_CEILING: u8 = 0;
const TC_DOOR: u8 = 1;
const TC_FLOOR: u8 = 2;
const TC_PLAT: u8 = 3;
const TC_FLASH: u8 = 4;
const TC_STROBE: u8 = 5;
const TC_GLOW: u8 = 6;
const TC_ENDSPECIALS: u8 = 7;

/// A non-null stand-in for a pointer the original writes.
const PTR: i32 = 1;

fn ptr(p: Option<usize>) -> i32 {
    match p {
        Some(i) => i as i32 + 1,
        None => 0,
    }
}

struct Writer {
    b: Vec<u8>,
}

impl Writer {
    fn w8(&mut self, v: u8) {
        self.b.push(v);
    }
    fn w16(&mut self, v: i16) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn w32(&mut self, v: i32) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn pad(&mut self) {
        while self.b.len() & 3 != 0 {
            self.b.push(0);
        }
    }
    /// `thinker_t`: prev, next, function.
    fn thinker(&mut self, function: i32) {
        self.w32(PTR);
        self.w32(PTR);
        self.w32(function);
    }
}

/// A savegame being read. Reading past the end gives zeros (the original
/// reads an uninitialised byte and prints a warning).
pub struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn r8(&mut self) -> u8 {
        let v = self.b.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        v
    }
    fn r16(&mut self) -> i16 {
        let lo = self.r8();
        let hi = self.r8();
        i16::from_le_bytes([lo, hi])
    }
    fn r32(&mut self) -> i32 {
        let a = [self.r8(), self.r8(), self.r8(), self.r8()];
        i32::from_le_bytes(a)
    }
    fn pad(&mut self) {
        while self.pos & 3 != 0 {
            self.r8();
        }
    }
    /// `thinker_t`: returns whether the function pointer was non-null.
    fn thinker(&mut self) -> bool {
        self.r32();
        self.r32();
        self.r32() != 0
    }
}

/// What `P_ReadSaveGameHeader` sets.
#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub skill: i32,
    pub episode: i32,
    pub map: i32,
    pub playeringame: [bool; MAXPLAYERS],
    pub leveltime: i32,
}

/// `P_ReadSaveGameHeader`: `None` for a bad version.
pub fn read_header(b: &[u8]) -> (Option<Header>, Reader<'_>) {
    let mut r = Reader { b, pos: 0 };
    for _ in 0..SAVESTRINGSIZE {
        r.r8();
    }
    let mut vcheck = [0u8; VERSIONSIZE];
    for v in vcheck.iter_mut() {
        *v = r.r8();
    }
    // strcmp: up to the first NUL of the read string
    let end = vcheck.iter().position(|&c| c == 0).unwrap_or(VERSIONSIZE);
    if &vcheck[..end] != VERSION || end == VERSIONSIZE {
        return (None, r);
    }
    let skill = i32::from(r.r8());
    let episode = i32::from(r.r8());
    let map = i32::from(r.r8());
    let mut playeringame = [false; MAXPLAYERS];
    for p in playeringame.iter_mut() {
        *p = r.r8() != 0;
    }
    let a = i32::from(r.r8());
    let bb = i32::from(r.r8());
    let c = i32::from(r.r8());
    (Some(Header { skill, episode, map, playeringame, leveltime: (a << 16) + (bb << 8) + c }), r)
}

/// The description at the start of a savegame (what `M_ReadSaveStrings`
/// reads), up to its NUL.
pub fn description(b: &[u8]) -> Vec<u8> {
    let d = &b[..b.len().min(SAVESTRINGSIZE)];
    d[..d.iter().position(|&c| c == 0).unwrap_or(d.len())].to_vec()
}

/// `G_DoSaveGame`'s writing: header, players, world, thinkers, specials and
/// the end marker.
pub fn write(w: &World, description: &[u8]) -> Vec<u8> {
    let mut s = Writer { b: Vec::new() };
    // P_WriteSaveGameHeader
    for i in 0..SAVESTRINGSIZE {
        s.w8(description.get(i).copied().unwrap_or(0));
    }
    for i in 0..VERSIONSIZE {
        s.w8(VERSION.get(i).copied().unwrap_or(0));
    }
    s.w8(w.gameskill as u8);
    s.w8(w.gameepisode as u8);
    s.w8(w.gamemap as u8);
    for i in 0..MAXPLAYERS {
        s.w8(w.playeringame[i] as u8);
    }
    s.w8(((w.leveltime >> 16) & 0xff) as u8);
    s.w8(((w.leveltime >> 8) & 0xff) as u8);
    s.w8((w.leveltime & 0xff) as u8);
    // P_ArchivePlayers
    for i in 0..MAXPLAYERS {
        if w.playeringame[i] {
            s.pad();
            write_player(&mut s, &w.players[i]);
        }
    }
    archive_world(&mut s, w);
    // P_ArchiveThinkers
    for t in w.thinkers.iter() {
        if t.removed || t.freed {
            continue;
        }
        if let ThinkerKind::Mobj(m) = &t.kind {
            s.w8(TC_MOBJ);
            s.pad();
            write_mobj(&mut s, m);
        }
    }
    s.w8(TC_END);
    archive_specials(&mut s, w);
    // P_WriteSaveGameEOF
    s.w8(SAVEGAME_EOF);
    s.b
}

fn write_player(s: &mut Writer, p: &Player) {
    s.w32(ptr(p.mo));
    s.w32(p.playerstate);
    // ticcmd_t
    s.w8(p.cmd.forwardmove as u8);
    s.w8(p.cmd.sidemove as u8);
    s.w16(p.cmd.angleturn);
    s.w16(0); // consistancy
    s.w8(p.cmd.chatchar);
    s.w8(p.cmd.buttons);
    s.w32(p.viewz);
    s.w32(p.viewheight);
    s.w32(p.deltaviewheight);
    s.w32(p.bob);
    s.w32(p.health);
    s.w32(p.armorpoints);
    s.w32(p.armortype);
    for v in p.powers {
        s.w32(v);
    }
    for v in p.cards {
        s.w32(v);
    }
    s.w32(p.backpack);
    for v in p.frags {
        s.w32(v);
    }
    s.w32(p.readyweapon);
    s.w32(p.pendingweapon);
    for v in p.weaponowned {
        s.w32(v);
    }
    for v in p.ammo {
        s.w32(v);
    }
    for v in p.maxammo {
        s.w32(v);
    }
    s.w32(p.attackdown);
    s.w32(p.usedown);
    s.w32(p.cheats);
    s.w32(p.refire);
    s.w32(p.killcount);
    s.w32(p.itemcount);
    s.w32(p.secretcount);
    s.w32(if p.message.is_some() { PTR } else { 0 });
    s.w32(p.damagecount);
    s.w32(p.bonuscount);
    s.w32(ptr(p.attacker));
    s.w32(p.extralight);
    s.w32(p.fixedcolormap);
    s.w32(p.colormap);
    for ps in p.psprites {
        s.w32(ps.state.unwrap_or(0));
        s.w32(ps.tics);
        s.w32(ps.sx);
        s.w32(ps.sy);
    }
    s.w32(p.didsecret);
}

fn read_player(r: &mut Reader, p: &mut Player) {
    r.r32(); // mo (set to NULL)
    p.playerstate = r.r32();
    p.cmd = TicCmd {
        forwardmove: r.r8() as i8,
        sidemove: r.r8() as i8,
        angleturn: r.r16(),
        chatchar: {
            r.r16(); // consistancy
            r.r8()
        },
        buttons: r.r8(),
    };
    p.viewz = r.r32();
    p.viewheight = r.r32();
    p.deltaviewheight = r.r32();
    p.bob = r.r32();
    p.health = r.r32();
    p.armorpoints = r.r32();
    p.armortype = r.r32();
    for v in p.powers.iter_mut().take(NUMPOWERS) {
        *v = r.r32();
    }
    for v in p.cards.iter_mut().take(NUMCARDS) {
        *v = r.r32();
    }
    p.backpack = r.r32();
    for v in p.frags.iter_mut().take(MAXPLAYERS) {
        *v = r.r32();
    }
    p.readyweapon = r.r32();
    p.pendingweapon = r.r32();
    for v in p.weaponowned.iter_mut().take(NUMWEAPONS) {
        *v = r.r32();
    }
    for v in p.ammo.iter_mut().take(NUMAMMO) {
        *v = r.r32();
    }
    for v in p.maxammo.iter_mut().take(NUMAMMO) {
        *v = r.r32();
    }
    p.attackdown = r.r32();
    p.usedown = r.r32();
    p.cheats = r.r32();
    p.refire = r.r32();
    p.killcount = r.r32();
    p.itemcount = r.r32();
    p.secretcount = r.r32();
    r.r32(); // message (set to NULL)
    p.damagecount = r.r32();
    p.bonuscount = r.r32();
    r.r32(); // attacker (set to NULL)
    p.extralight = r.r32();
    p.fixedcolormap = r.r32();
    p.colormap = r.r32();
    for ps in p.psprites.iter_mut().take(NUMPSPRITES) {
        let state = r.r32();
        *ps = PspDef { state: if state > 0 { Some(state) } else { None }, tics: r.r32(), sx: r.r32(), sy: r.r32() };
    }
    p.didsecret = r.r32();
    p.mo = None;
    p.message = None;
    p.attacker = None;
}

fn archive_world(s: &mut Writer, w: &World) {
    for sec in w.level.sectors.iter() {
        s.w16((sec.floorheight >> 16) as i16);
        s.w16((sec.ceilingheight >> 16) as i16);
        s.w16(sec.floorpic);
        s.w16(sec.ceilingpic);
        s.w16(sec.lightlevel);
        s.w16(sec.special);
        s.w16(sec.tag);
    }
    for li in w.level.lines.iter() {
        s.w16(li.flags);
        s.w16(li.special);
        s.w16(li.tag);
        for j in 0..2 {
            if li.sidenum[j] == -1 {
                continue;
            }
            let si = &w.level.sides[li.sidenum[j] as u16 as usize];
            s.w16((si.textureoffset >> 16) as i16);
            s.w16((si.rowoffset >> 16) as i16);
            s.w16(si.toptexture);
            s.w16(si.bottomtexture);
            s.w16(si.midtexture);
        }
    }
}

fn unarchive_world(r: &mut Reader, w: &mut World) {
    for sec in w.level.sectors.iter_mut() {
        sec.floorheight = i32::from(r.r16()) << 16;
        sec.ceilingheight = i32::from(r.r16()) << 16;
        sec.floorpic = r.r16();
        sec.ceilingpic = r.r16();
        sec.lightlevel = r.r16();
        sec.special = r.r16();
        sec.tag = r.r16();
        sec.specialdata = None;
        sec.soundtarget = None;
    }
    for li in 0..w.level.lines.len() {
        let l = &mut w.level.lines[li];
        l.flags = r.r16();
        l.special = r.r16();
        l.tag = r.r16();
        let sidenum = l.sidenum;
        for sn in sidenum {
            if sn == -1 {
                continue;
            }
            let si = &mut w.level.sides[sn as u16 as usize];
            si.textureoffset = i32::from(r.r16()) << 16;
            si.rowoffset = i32::from(r.r16()) << 16;
            si.toptexture = r.r16();
            si.bottomtexture = r.r16();
            si.midtexture = r.r16();
        }
    }
}

fn write_mobj(s: &mut Writer, m: &Mobj) {
    s.thinker(PTR);
    s.w32(m.x);
    s.w32(m.y);
    s.w32(m.z);
    s.w32(ptr(m.snext));
    s.w32(ptr(m.sprev));
    s.w32(m.angle as i32);
    s.w32(m.sprite);
    s.w32(m.frame);
    s.w32(ptr(m.bnext));
    s.w32(ptr(m.bprev));
    s.w32(PTR); // subsector
    s.w32(m.floorz);
    s.w32(m.ceilingz);
    s.w32(m.radius);
    s.w32(m.height);
    s.w32(m.momx);
    s.w32(m.momy);
    s.w32(m.momz);
    s.w32(m.validcount);
    s.w32(m.type_);
    s.w32(PTR); // info
    s.w32(m.tics);
    s.w32(m.state);
    s.w32(m.flags);
    s.w32(m.health);
    s.w32(m.movedir);
    s.w32(m.movecount);
    s.w32(ptr(m.target));
    s.w32(m.reactiontime);
    s.w32(m.threshold);
    s.w32(match m.player {
        Some(p) => p as i32 + 1,
        None => 0,
    });
    s.w32(m.lastlook);
    let sp = m.spawnpoint;
    for v in [sp.x, sp.y, sp.angle, sp.type_, sp.options] {
        s.w16(v);
    }
    s.w32(ptr(m.tracer));
}

/// Reads a `mobj_t` into `m` (a fresh mobj); returns the player number.
fn read_mobj(r: &mut Reader, m: &mut Mobj) -> i32 {
    r.thinker();
    m.x = r.r32();
    m.y = r.r32();
    m.z = r.r32();
    r.r32(); // snext
    r.r32(); // sprev
    m.angle = r.r32() as u32;
    m.sprite = r.r32();
    m.frame = r.r32();
    r.r32(); // bnext
    r.r32(); // bprev
    r.r32(); // subsector
    m.floorz = r.r32();
    m.ceilingz = r.r32();
    m.radius = r.r32();
    m.height = r.r32();
    m.momx = r.r32();
    m.momy = r.r32();
    m.momz = r.r32();
    m.validcount = r.r32();
    m.type_ = r.r32();
    r.r32(); // info
    m.tics = r.r32();
    m.state = r.r32();
    m.flags = r.r32();
    m.health = r.r32();
    m.movedir = r.r32();
    m.movecount = r.r32();
    r.r32(); // target (set to NULL)
    m.reactiontime = r.r32();
    m.threshold = r.r32();
    let pl = r.r32();
    m.lastlook = r.r32();
    m.spawnpoint = MapThing { x: r.r16(), y: r.r16(), angle: r.r16(), type_: r.r16(), options: r.r16() };
    r.r32(); // tracer (set to NULL)
    m.target = None;
    m.tracer = None;
    pl
}

fn archive_specials(s: &mut Writer, w: &World) {
    for (id, t) in w.thinkers.iter().enumerate() {
        if t.removed || t.freed {
            continue;
        }
        match &t.kind {
            ThinkerKind::Ceiling(c) => {
                // a ceiling in stasis has no function: saved only while it
                // is in activeceilings
                if !c.thinking && !w.sv.activeceilings.contains(&Some(id)) {
                    continue;
                }
                s.w8(TC_CEILING);
                s.pad();
                s.thinker(if c.thinking { PTR } else { 0 });
                s.w32(c.type_);
                s.w32(c.sector as i32);
                s.w32(c.bottomheight);
                s.w32(c.topheight);
                s.w32(c.speed);
                s.w32(c.crush as i32);
                s.w32(c.direction);
                s.w32(c.tag);
                s.w32(c.olddirection);
            }
            ThinkerKind::Door(d) => {
                s.w8(TC_DOOR);
                s.pad();
                s.thinker(PTR);
                s.w32(d.type_);
                s.w32(d.sector as i32);
                s.w32(d.topheight);
                s.w32(d.speed);
                s.w32(d.direction);
                s.w32(d.topwait);
                s.w32(d.topcountdown);
            }
            ThinkerKind::Floor(f) => {
                s.w8(TC_FLOOR);
                s.pad();
                s.thinker(PTR);
                s.w32(f.type_);
                s.w32(f.crush as i32);
                s.w32(f.sector as i32);
                s.w32(f.direction);
                s.w32(f.newspecial);
                s.w16(f.texture);
                s.w32(f.floordestheight);
                s.w32(f.speed);
            }
            ThinkerKind::Plat(p) => {
                // a plat in stasis has no function and is not saved
                if !p.thinking {
                    continue;
                }
                s.w8(TC_PLAT);
                s.pad();
                s.thinker(PTR);
                s.w32(p.sector as i32);
                s.w32(p.speed);
                s.w32(p.low);
                s.w32(p.high);
                s.w32(p.wait);
                s.w32(p.count);
                s.w32(p.status);
                s.w32(p.oldstatus);
                s.w32(p.crush as i32);
                s.w32(p.tag);
                s.w32(p.type_);
            }
            ThinkerKind::LightFlash(l) => {
                s.w8(TC_FLASH);
                s.pad();
                s.thinker(PTR);
                s.w32(l.sector as i32);
                s.w32(l.count);
                s.w32(l.maxlight);
                s.w32(l.minlight);
                s.w32(l.maxtime);
                s.w32(l.mintime);
            }
            ThinkerKind::Strobe(l) => {
                s.w8(TC_STROBE);
                s.pad();
                s.thinker(PTR);
                s.w32(l.sector as i32);
                s.w32(l.count);
                s.w32(l.minlight);
                s.w32(l.maxlight);
                s.w32(l.darktime);
                s.w32(l.brighttime);
            }
            ThinkerKind::Glow(l) => {
                s.w8(TC_GLOW);
                s.pad();
                s.thinker(PTR);
                s.w32(l.sector as i32);
                s.w32(l.minlight);
                s.w32(l.maxlight);
                s.w32(l.direction);
            }
            ThinkerKind::Mobj(_) | ThinkerKind::FireFlicker(_) => {}
        }
    }
    s.w8(TC_ENDSPECIALS);
}

fn sector(w: &World, r: &mut Reader) -> Result<usize, WadError> {
    let s = r.r32();
    if s < 0 || s as usize >= w.level.sectors.len() {
        return Err(WadError(format!("savegame: bad sector {s}")));
    }
    Ok(s as usize)
}

/// `P_UnArchivePlayers`, `P_UnArchiveWorld`, `P_UnArchiveThinkers`,
/// `P_UnArchiveSpecials` and `P_ReadSaveGameEOF`, after the header and
/// `G_InitNew`.
pub fn read_rest(r: &mut Reader, w: &mut World) -> Result<(), WadError> {
    // P_UnArchivePlayers
    for i in 0..MAXPLAYERS {
        if w.playeringame[i] {
            r.pad();
            read_player(r, &mut w.players[i]);
        }
    }
    unarchive_world(r, w);
    // P_UnArchiveThinkers: remove all the current thinkers
    for id in 0..w.thinkers.len() {
        let t = &w.thinkers[id];
        if !t.removed && !t.freed && matches!(t.kind, ThinkerKind::Mobj(_)) {
            w.remove_mobj(id);
        }
    }
    w.init_thinkers();
    loop {
        match r.r8() {
            TC_END => break,
            TC_MOBJ => {
                r.pad();
                let mut m = Mobj::default();
                let pl = read_mobj(r, &mut m);
                let id = w.add_thinker(ThinkerKind::Mobj(Box::new(m)));
                if pl > 0 {
                    let p = (pl - 1) as usize;
                    if p >= MAXPLAYERS {
                        return Err(WadError(format!("savegame: bad player {pl}")));
                    }
                    w.mo_mut(id).player = Some(p);
                    w.players[p].mo = Some(id);
                }
                w.set_thing_position(id);
                let sec = w.level.subsectors[w.mo(id).subsector].sector;
                let (f, c) = (w.level.sectors[sec].floorheight, w.level.sectors[sec].ceilingheight);
                let m = w.mo_mut(id);
                m.floorz = f;
                m.ceilingz = c;
            }
            t => return Err(WadError(format!("Unknown tclass {t} in savegame"))),
        }
    }
    // P_UnArchiveSpecials
    loop {
        match r.r8() {
            TC_ENDSPECIALS => break,
            TC_CEILING => {
                r.pad();
                let thinking = r.thinker();
                let c = Ceiling {
                    thinking,
                    type_: r.r32(),
                    sector: sector(w, r)?,
                    bottomheight: r.r32(),
                    topheight: r.r32(),
                    speed: r.r32(),
                    crush: r.r32() != 0,
                    direction: r.r32(),
                    tag: r.r32(),
                    olddirection: r.r32(),
                };
                let sec = c.sector;
                let id = w.add_thinker(ThinkerKind::Ceiling(c));
                w.level.sectors[sec].specialdata = Some(id);
                w.add_active_ceiling(id);
            }
            TC_DOOR => {
                r.pad();
                r.thinker();
                let d = Door {
                    type_: r.r32(),
                    sector: sector(w, r)?,
                    topheight: r.r32(),
                    speed: r.r32(),
                    direction: r.r32(),
                    topwait: r.r32(),
                    topcountdown: r.r32(),
                };
                let sec = d.sector;
                let id = w.add_thinker(ThinkerKind::Door(d));
                w.level.sectors[sec].specialdata = Some(id);
            }
            TC_FLOOR => {
                r.pad();
                r.thinker();
                let type_ = r.r32();
                let crush = r.r32() != 0;
                let sec = sector(w, r)?;
                let f = FloorMove {
                    type_,
                    crush,
                    sector: sec,
                    direction: r.r32(),
                    newspecial: r.r32(),
                    texture: r.r16(),
                    floordestheight: r.r32(),
                    speed: r.r32(),
                };
                let id = w.add_thinker(ThinkerKind::Floor(f));
                w.level.sectors[sec].specialdata = Some(id);
            }
            TC_PLAT => {
                r.pad();
                let thinking = r.thinker();
                let p = Plat {
                    thinking,
                    sector: sector(w, r)?,
                    speed: r.r32(),
                    low: r.r32(),
                    high: r.r32(),
                    wait: r.r32(),
                    count: r.r32(),
                    status: r.r32(),
                    oldstatus: r.r32(),
                    crush: r.r32() != 0,
                    tag: r.r32(),
                    type_: r.r32(),
                };
                let sec = p.sector;
                let id = w.add_thinker(ThinkerKind::Plat(p));
                w.level.sectors[sec].specialdata = Some(id);
                w.add_active_plat(id);
            }
            TC_FLASH => {
                r.pad();
                r.thinker();
                let l = LightFlash {
                    sector: sector(w, r)?,
                    count: r.r32(),
                    maxlight: r.r32(),
                    minlight: r.r32(),
                    maxtime: r.r32(),
                    mintime: r.r32(),
                };
                w.add_thinker(ThinkerKind::LightFlash(l));
            }
            TC_STROBE => {
                r.pad();
                r.thinker();
                let l = Strobe {
                    sector: sector(w, r)?,
                    count: r.r32(),
                    minlight: r.r32(),
                    maxlight: r.r32(),
                    darktime: r.r32(),
                    brighttime: r.r32(),
                };
                w.add_thinker(ThinkerKind::Strobe(l));
            }
            TC_GLOW => {
                r.pad();
                r.thinker();
                let l = Glow { sector: sector(w, r)?, minlight: r.r32(), maxlight: r.r32(), direction: r.r32() };
                w.add_thinker(ThinkerKind::Glow(l));
            }
            t => return Err(WadError(format!("P_UnarchiveSpecials:Unknown tclass {t} in savegame"))),
        }
    }
    // P_ReadSaveGameEOF
    if r.r8() != SAVEGAME_EOF {
        return Err(WadError("Bad savegame".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trip() {
        let mut w = World::new(crate::world::GameMode::Commercial, crate::world::GameVersion::Doom19);
        w.gameskill = 3;
        w.gameepisode = 2;
        w.gamemap = 7;
        w.playeringame[0] = true;
        w.leveltime = 0x012345;
        let b = write(&w, b"slot");
        assert_eq!(description(&b), b"slot");
        let (h, _) = read_header(&b);
        let h = h.expect("version matches");
        assert_eq!((h.skill, h.episode, h.map, h.leveltime), (3, 2, 7, 0x012345));
        assert_eq!(h.playeringame, [true, false, false, false]);
        // header, one padded player, the end markers
        assert_eq!(b[b.len() - 1], SAVEGAME_EOF);
    }

    #[test]
    fn bad_version_is_refused() {
        let mut b = vec![0u8; 64];
        b[SAVESTRINGSIZE..SAVESTRINGSIZE + 11].copy_from_slice(b"version 110");
        assert!(read_header(&b).0.is_none());
    }
}
