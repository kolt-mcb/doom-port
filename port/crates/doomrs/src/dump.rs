//! The text the harness hashes: `dump_state` and `dump_level` of
//! ref/harness/dg_harness.c, byte for byte.

use std::fmt::Write;

use crate::level::BackSector;
use crate::world::{ThinkerKind, World, MAXBUTTONS, NUMAMMO, NUMCARDS, NUMPOWERS, NUMPSPRITES, NUMWEAPONS};

/// `gamestate_t` values.
pub const GS_LEVEL: i32 = 0;

impl World {
    /// The thinker-list index of thinker `id` (`thinker_index`): -1 for
    /// none, -2 for a thinker no longer in the list.
    pub fn thinker_index(&self, id: Option<usize>) -> i32 {
        let Some(id) = id else { return -1 };
        if self.thinkers.get(id).is_none_or(|t| t.freed) {
            return -2;
        }
        self.thinkers[..id].iter().filter(|t| !t.freed).count() as i32
    }
}

/// Thinker ids in list order, with their list index.
fn list_index(w: &World) -> Vec<i32> {
    let mut idx = vec![-2; w.thinkers.len()];
    let mut i = 0;
    for (id, t) in w.thinkers.iter().enumerate() {
        if !t.freed {
            idx[id] = i;
            i += 1;
        }
    }
    idx
}

/// `dump_state`: the dynamic state of the level.
pub fn dump_state(w: &World, gamestate: i32) -> String {
    let idx = list_index(w);
    let ti = |id: Option<usize>| -> i32 { id.map_or(-1, |i| idx.get(i).copied().unwrap_or(-2)) };
    let mut s = String::new();
    let p = &w.players[w.consoleplayer];
    let _ = writeln!(
        s,
        "globals {} {} {} {} {} {} {} {} {} {}",
        gamestate,
        w.leveltime,
        w.rnd.prndindex,
        w.rnd.rndindex,
        w.totalkills,
        w.totalitems,
        w.totalsecret,
        w.gameepisode,
        w.gamemap,
        w.gameskill
    );
    let _ = writeln!(
        s,
        "player {} {} {} {} {} {} {} {} {} {} {}",
        ti(p.mo),
        p.playerstate,
        p.viewz,
        p.viewheight,
        p.deltaviewheight,
        p.bob,
        p.health,
        p.armorpoints,
        p.armortype,
        p.backpack,
        p.cheats
    );
    s.push_str("player.powers");
    for v in &p.powers[..NUMPOWERS] {
        let _ = write!(s, " {v}");
    }
    s.push_str("\nplayer.cards");
    for v in &p.cards[..NUMCARDS] {
        let _ = write!(s, " {v}");
    }
    let _ = write!(s, "\nplayer.weapons {} {}", p.readyweapon, p.pendingweapon);
    for v in &p.weaponowned[..NUMWEAPONS] {
        let _ = write!(s, " {v}");
    }
    s.push_str("\nplayer.ammo");
    for i in 0..NUMAMMO {
        let _ = write!(s, " {}/{}", p.ammo[i], p.maxammo[i]);
    }
    let _ = writeln!(
        s,
        "\nplayer.misc {} {} {} {} {} {} {} {} {} {} {} {}",
        p.attackdown,
        p.usedown,
        p.refire,
        p.killcount,
        p.itemcount,
        p.secretcount,
        p.damagecount,
        p.bonuscount,
        ti(p.attacker),
        p.extralight,
        p.fixedcolormap,
        p.didsecret
    );
    let _ = writeln!(s, "player.message {}", p.message.as_deref().unwrap_or("-"));
    for psp in &p.psprites[..NUMPSPRITES] {
        let _ = writeln!(s, "player.psp {} {} {} {}", psp.state.unwrap_or(-1), psp.tics, psp.sx, psp.sy);
    }

    let mut i = 0;
    for t in w.thinkers.iter().filter(|t| !t.freed) {
        if t.removed {
            let _ = writeln!(s, "{i} removed");
            i += 1;
            continue;
        }
        match &t.kind {
            ThinkerKind::Mobj(m) => {
                let _ = writeln!(
                    s,
                    "{} mobj {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
                    i,
                    m.type_,
                    m.x,
                    m.y,
                    m.z,
                    m.angle,
                    m.sprite,
                    m.frame,
                    m.subsector,
                    m.floorz,
                    m.ceilingz,
                    m.radius,
                    m.height,
                    m.momx,
                    m.momy,
                    m.momz,
                    m.tics,
                    m.state,
                    m.flags,
                    m.health,
                    m.movedir,
                    m.movecount,
                    ti(m.target),
                    m.reactiontime,
                    m.threshold,
                    m.lastlook,
                    ti(m.tracer)
                );
            }
            ThinkerKind::Door(d) => {
                let _ = writeln!(
                    s,
                    "{} door {} {} {} {} {} {} {}",
                    i, d.type_, d.sector, d.topheight, d.speed, d.direction, d.topwait, d.topcountdown
                );
            }
            ThinkerKind::LightFlash(l) => {
                let _ = writeln!(
                    s,
                    "{} lightflash {} {} {} {} {} {}",
                    i, l.sector, l.count, l.maxlight, l.minlight, l.maxtime, l.mintime
                );
            }
            ThinkerKind::Strobe(l) => {
                let _ = writeln!(
                    s,
                    "{} strobe {} {} {} {} {} {}",
                    i, l.sector, l.count, l.minlight, l.maxlight, l.darktime, l.brighttime
                );
            }
            ThinkerKind::Glow(g) => {
                let _ = writeln!(s, "{} glow {} {} {} {}", i, g.sector, g.minlight, g.maxlight, g.direction);
            }
            ThinkerKind::FireFlicker(f) => {
                let _ = writeln!(s, "{} flicker {} {} {} {}", i, f.sector, f.count, f.maxlight, f.minlight);
            }
            ThinkerKind::Ceiling(c) => {
                let _ = writeln!(
                    s,
                    "{} ceiling {} {} {} {} {} {} {} {} {} {}",
                    i,
                    i32::from(c.thinking),
                    c.type_,
                    c.sector,
                    c.bottomheight,
                    c.topheight,
                    c.speed,
                    i32::from(c.crush),
                    c.direction,
                    c.tag,
                    c.olddirection
                );
            }
            ThinkerKind::Floor(f) => {
                let _ = writeln!(
                    s,
                    "{} floor {} {} {} {} {} {} {} {}",
                    i,
                    f.type_,
                    i32::from(f.crush),
                    f.sector,
                    f.direction,
                    f.newspecial,
                    f.texture,
                    f.floordestheight,
                    f.speed
                );
            }
            ThinkerKind::Plat(q) => {
                let _ = writeln!(
                    s,
                    "{} plat {} {} {} {} {} {} {} {} {} {} {} {}",
                    i,
                    i32::from(q.thinking),
                    q.sector,
                    q.speed,
                    q.low,
                    q.high,
                    q.wait,
                    q.count,
                    q.status,
                    q.oldstatus,
                    i32::from(q.crush),
                    q.tag,
                    q.type_
                );
            }
        }
        i += 1;
    }

    let l = &w.level;
    for (i, sec) in l.sectors.iter().enumerate() {
        let _ = writeln!(
            s,
            "sector {} {} {} {} {} {} {} {} {} {}",
            i,
            sec.floorheight,
            sec.ceilingheight,
            sec.floorpic,
            sec.ceilingpic,
            sec.lightlevel,
            sec.special,
            sec.tag,
            sec.soundtraversed,
            ti(sec.specialdata)
        );
        let _ = writeln!(s, "sector.soundtarget {} {}", i, ti(sec.soundtarget));
    }
    for (i, line) in l.lines.iter().enumerate() {
        let _ = writeln!(s, "line {} {} {}", i, line.flags, line.special);
    }
    for (i, sd) in l.sides.iter().enumerate() {
        let _ = writeln!(
            s,
            "side {} {} {} {} {} {}",
            i, sd.textureoffset, sd.rowoffset, sd.toptexture, sd.bottomtexture, sd.midtexture
        );
    }
    for (i, b) in w.buttonlist[..MAXBUTTONS].iter().enumerate() {
        if b.btimer != 0 {
            let line = b.line.map_or(-1, |x| x as i32);
            let _ = writeln!(s, "button {} {} {} {} {}", i, line, b.where_, b.btexture, b.btimer);
        }
    }
    for (j, sec) in l.sectors.iter().enumerate() {
        let _ = write!(s, "sector.things {j}");
        let mut m = sec.thinglist;
        while let Some(id) = m {
            let _ = write!(s, " {}", ti(Some(id)));
            m = w.mo(id).snext;
        }
        s.push('\n');
    }
    s
}

/// One section of `dump_level`: its name, its count and its text.
pub struct Section {
    pub name: &'static str,
    pub count: usize,
    pub text: String,
}

/// `dump_level` up to the reject line: the level as `P_SetupLevel` built it.
pub fn dump_level(w: &World) -> Vec<Section> {
    let l = &w.level;
    let mut out = Vec::new();

    let mut s = String::new();
    for v in &l.vertexes {
        let _ = writeln!(s, "{} {}", v.x, v.y);
    }
    out.push(Section { name: "vertexes", count: l.vertexes.len(), text: s });

    let mut s = String::new();
    for sec in &l.sectors {
        let _ = write!(
            s,
            "{} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            sec.floorheight,
            sec.ceilingheight,
            sec.floorpic,
            sec.ceilingpic,
            sec.lightlevel,
            sec.special,
            sec.tag,
            sec.linecount(),
            sec.blockbox[0],
            sec.blockbox[1],
            sec.blockbox[2],
            sec.blockbox[3],
            sec.soundorg.0,
            sec.soundorg.1
        );
        for li in &sec.lines {
            let _ = write!(s, " {li}");
        }
        s.push('\n');
    }
    out.push(Section { name: "sectors", count: l.sectors.len(), text: s });

    let mut s = String::new();
    for sd in &l.sides {
        let _ = writeln!(
            s,
            "{} {} {} {} {} {}",
            sd.textureoffset, sd.rowoffset, sd.toptexture, sd.bottomtexture, sd.midtexture, sd.sector
        );
    }
    out.push(Section { name: "sides", count: l.sides.len(), text: s });

    let sec = |x: Option<usize>| x.map_or(-1, |v| v as i64);
    let mut s = String::new();
    for li in &l.lines {
        let _ = writeln!(
            s,
            "{} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            li.v1,
            li.v2,
            li.dx,
            li.dy,
            li.flags,
            li.special,
            li.tag,
            li.sidenum[0],
            li.sidenum[1],
            li.bbox[0],
            li.bbox[1],
            li.bbox[2],
            li.bbox[3],
            li.slopetype as i32,
            sec(li.frontsector),
            sec(li.backsector)
        );
    }
    out.push(Section { name: "lines", count: l.lines.len(), text: s });

    let mut s = String::new();
    for sg in &l.segs {
        let back = match sg.backsector {
            BackSector::None => -1,
            BackSector::Sector(b) => b as i64,
            // A pointer outside `sectors`: the original prints its
            // distance from the array, which the port cannot know.
            BackSector::Null => i64::MIN,
        };
        let _ = writeln!(
            s,
            "{} {} {} {} {} {} {} {}",
            sg.v1, sg.v2, sg.offset, sg.angle, sg.sidedef, sg.linedef, sg.frontsector, back
        );
    }
    out.push(Section { name: "segs", count: l.segs.len(), text: s });

    let mut s = String::new();
    for ss in &l.subsectors {
        let _ = writeln!(s, "{} {} {}", ss.sector, ss.numlines, ss.firstline);
    }
    out.push(Section { name: "subsectors", count: l.subsectors.len(), text: s });

    let mut s = String::new();
    for n in &l.nodes {
        let _ = write!(s, "{} {} {} {}", n.x, n.y, n.dx, n.dy);
        for j in 0..4 {
            let _ = write!(s, " {}", n.bbox[0][j]);
        }
        for j in 0..4 {
            let _ = write!(s, " {}", n.bbox[1][j]);
        }
        let _ = writeln!(s, " {} {}", n.children[0], n.children[1]);
    }
    out.push(Section { name: "nodes", count: l.nodes.len(), text: s });

    // The blockmap after loading: origin, size, and every block's line
    // list (offsets resolved, -1 terminated lists as stored).
    let mut s = String::new();
    let _ = writeln!(s, "{} {} {} {}", l.bmaporgx, l.bmaporgy, l.bmapwidth, l.bmapheight);
    let nblocks = (l.bmapwidth * l.bmapheight).max(0) as usize;
    for i in 0..nblocks {
        let _ = write!(s, "{i}:");
        let mut k = i64::from(l.blockmap_offset(i));
        loop {
            let v = l.blockmap_short(k);
            // Past the lump the zone reads zeros for 256 bytes, and then
            // memory the port does not model: stop there.
            if v == -1 || k > l.blockmaplump.len() as i64 + 128 {
                break;
            }
            let _ = write!(s, " {v}");
            k += 1;
        }
        s.push('\n');
    }
    out.push(Section { name: "blockmap", count: nblocks, text: s });
    out
}
