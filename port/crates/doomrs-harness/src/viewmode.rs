//! `view` mode: `start_engine` then `op_view` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::fixed::FRACUNIT;
use doomrs::game::{wipe_melt_frames, Game};
use doomrs::trace::Fnv64;
use doomrs::view::{animate, init_pic_anims, Renderer};
use doomrs::wad::{Wad, WadError};

use crate::levelmode::music_lines;
use crate::script::Script;
use crate::wadmode::Stop;

/// `strtol(s, &end, 10)` on a word: (value, digits consumed).
fn parse_long(w: &[u8]) -> Option<i64> {
    let mut i = 0;
    let mut neg = false;
    if i < w.len() && (w[i] == b'-' || w[i] == b'+') {
        neg = w[i] == b'-';
        i += 1;
    }
    let start = i;
    let mut v: i64 = 0;
    while i < w.len() && w[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add(i64::from(w[i] - b'0'));
        i += 1;
    }
    if i == start {
        return None;
    }
    Some(if neg { -v } else { v })
}

/// `sscanf(line, "view %d %u %d %d %d %d", ...)`: the six numbers.
fn parse_view(line: &[u8]) -> Option<(i32, u32, i32, i32, i32, i32)> {
    let mut words = line.split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty());
    if words.next()? != b"view" {
        return None;
    }
    let mut v = [0i64; 6];
    for x in v.iter_mut() {
        *x = parse_long(words.next()?)?;
    }
    Some((v[0] as i32, v[1] as u32, v[2] as i32, v[3] as i32, v[4] as i32, v[5] as i32))
}

/// Writes the mode's lines to `out`; `frames` gets the presented frames.
pub fn run(sc: &Script, out: &mut Vec<u8>, full: &mut Option<Vec<u8>>, frames: &mut i32) -> Result<(), Stop> {
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Error(WadError("Game mode indeterminate.".into())));
    }
    wad.generate_hash_table();
    let mut argv: Vec<Vec<u8>> = vec![b"doomref".to_vec(), b"-iwad".to_vec(), sc.wadpath.clone()];
    argv.extend(sc.args.iter().cloned());
    let mut g = match Game::start(wad, &sc.wadpath, &argv) {
        Ok(Some(g)) => g,
        Ok(None) => return Err(Stop::Die("view mode needs -warp")),
        Err(e) => return Err(Stop::Error(e)),
    };
    // P_Init: P_InitPicAnims.
    let anims = init_pic_anims(&g.rd, &g.wad)?;
    // The first doomgeneric_Tick: one tic, then D_Display draws the level
    // (screenblocks 10, high detail) and wipes to it.
    g.ticker_level();
    // P_UpdateSpecials ran during that tic with leveltime 0.
    animate(&mut g.rd, &anims, g.world.leveltime - 1);
    let mut r = Renderer::new(g.skytexture, g.skyflatnum);
    let cp = g.world.consoleplayer;
    r.render_player_view(&mut g.world, &mut g.rd, &mut g.wad, cp)?;
    *frames = wipe_melt_frames(&mut g.world.rnd, 320, 200);
    music_lines(out, &g.music);
    if let Some(what) = &g.world.unimplemented {
        return Err(Stop::Error(WadError(format!("not ported yet: {what}"))));
    }
    if !g.world.sounds.is_empty() {
        return Err(Stop::Error(WadError("not ported yet: sound effects".into())));
    }

    let mo = g.world.players[cp].mo.ok_or(Stop::Die("no player"))?;
    for (n, line) in sc.ops.iter().enumerate() {
        let Some((ss, ang, size, detail, extralight, fixedcm)) = parse_view(line) else {
            return Err(Stop::Die("bad view line"));
        };
        let nss = g.world.level.subsectors.len() as i32;
        let sub = g.world.level.subsectors[(((ss % nss) + nss) % nss) as usize];
        let (mut sx, mut sy) = (0i64, 0i64);
        for k in 0..sub.numlines.max(0) as usize {
            let seg = g.world.level.segs[sub.firstline as u16 as usize + k];
            sx += i64::from(g.world.level.vertexes[seg.v1].x);
            sy += i64::from(g.world.level.vertexes[seg.v1].y);
        }
        if sub.numlines <= 0 {
            return Err(Stop::Die("subsector without segs"));
        }
        let x = (sx / i64::from(sub.numlines)) as i32;
        let y = (sy / i64::from(sub.numlines)) as i32;
        g.world.unset_thing_position(mo);
        {
            let m = g.world.mo_mut(mo);
            m.x = x;
            m.y = y;
        }
        g.world.set_thing_position(mo);
        let ssi = g.world.mo(mo).subsector;
        let sec = g.world.level.subsectors[ssi].sector;
        let z = g.world.level.sectors[sec].floorheight;
        let ceil = g.world.level.sectors[sec].ceilingheight;
        {
            let m = g.world.mo_mut(mo);
            m.z = z;
            m.angle = ang;
        }
        let p = &mut g.world.players[cp];
        p.viewz = z.wrapping_add(41 * FRACUNIT);
        if p.viewz > ceil.wrapping_sub(4 * FRACUNIT) {
            p.viewz = ceil.wrapping_sub(4 * FRACUNIT);
        }
        p.extralight = extralight;
        p.fixedcolormap = fixedcm;
        r.set_view_size(size, detail);
        r.screen.fill(0);
        r.render_player_view(&mut g.world, &mut g.rd, &mut g.wad, cp)?;
        let h = Fnv64::hash(&r.screen);
        if let Some(f) = full {
            let _ = writeln!(f, "=== view {n}");
            f.extend_from_slice(&r.screen);
            f.push(b'\n');
        }
        let _ = writeln!(out, "V {n} {x} {y} {h:016x}");
    }
    Ok(())
}
