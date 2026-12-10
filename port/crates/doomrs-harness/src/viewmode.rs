//! `view` mode: `start_engine` then `op_view` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::game::{wipe_melt_frames, Game};
use doomrs::render::{init_pic_anims, update_anims, Renderer};
use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};

use crate::script::{Scan, Script};
use crate::wadmode::Stop;

/// `sscanf(line, "view %d %u %d %d %d %d", ...)`.
fn parse_view(line: &[u8]) -> Option<[i64; 6]> {
    let mut s = Scan::new(line);
    if !s.lit(b"view") {
        return None;
    }
    s.ws();
    let mut v = [0i64; 6];
    for x in v.iter_mut() {
        *x = s.int()?;
    }
    Some(v)
}

/// Writes the mode's lines to `out`. `frames` counts the frames the start
/// presented (the wipe), also when a view then fails with I_Error.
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
    let anims = init_pic_anims(&g.rd, &g.wad).map_err(Stop::Error)?;
    let mut r = Renderer::new(&g.rd);
    // D_DoomLoop's first tic; its P_UpdateSpecials ran at leveltime - 1.
    g.ticker_level();
    update_anims(&anims, &mut g.rd, g.world.leveltime - 1);
    // D_Display: the level is drawn once before the wipe (screenblocks 10,
    // high detail).
    r.set_view_size(10, 0);
    let cp = g.world.consoleplayer;
    r.render_player_view(&mut g.world, &mut g.rd, &mut g.wad, g.skytexture, g.skyflatnum, cp).map_err(Stop::Error)?;
    *frames = wipe_melt_frames(&mut g.world.rnd, 320, 200);
    for l in g.world.snd.out.drain(..) {
        out.extend_from_slice(l.as_bytes());
        out.push(b'\n');
    }
    if let Some(what) = &g.world.unimplemented {
        return Err(Stop::Error(WadError(format!("not ported yet: {what}"))));
    }

    let mut n = 0;
    for line in &sc.ops {
        let Some([ss, ang, size, detail, extralight, fixedcm]) = parse_view(line) else {
            return Err(Stop::Die("bad view line"));
        };
        let w = &mut g.world;
        let ns = w.level.subsectors.len() as i64;
        let sub = w.level.subsectors[(((ss as i32 as i64) % ns + ns) % ns) as usize];
        let (mut sx, mut sy) = (0i64, 0i64);
        let first = sub.firstline as u16 as usize;
        for k in 0..sub.numlines as usize {
            let v = w.level.vertexes[w.level.segs[first + k].v1];
            sx += i64::from(v.x);
            sy += i64::from(v.y);
        }
        let x = (sx / i64::from(sub.numlines)) as i32;
        let y = (sy / i64::from(sub.numlines)) as i32;
        let mo = w.players[cp].mo.expect("player mobj");
        w.unset_thing_position(mo);
        w.mo_mut(mo).x = x;
        w.mo_mut(mo).y = y;
        w.set_thing_position(mo);
        let sec = w.level.subsectors[w.mo(mo).subsector].sector;
        let (fh, ch) = (w.level.sectors[sec].floorheight, w.level.sectors[sec].ceilingheight);
        w.mo_mut(mo).z = fh;
        w.mo_mut(mo).angle = ang as u32;
        let p = &mut w.players[cp];
        p.viewz = fh.wrapping_add(41 << 16);
        if p.viewz > ch.wrapping_sub(4 << 16) {
            p.viewz = ch.wrapping_sub(4 << 16);
        }
        p.extralight = extralight as i32;
        p.fixedcolormap = fixedcm as i32;
        r.set_view_size(size as i32, detail as i32);
        r.screen.fill(0);
        r.render_player_view(&mut g.world, &mut g.rd, &mut g.wad, g.skytexture, g.skyflatnum, cp)
            .map_err(Stop::Error)?;
        let h = Fnv64::hash(&r.screen);
        if let Some(f) = full {
            let _ = writeln!(f, "=== view {n}");
            f.extend_from_slice(&r.screen);
            f.push(b'\n');
        }
        let _ = writeln!(out, "V {n} {x} {y} {h:016x}");
        n += 1;
    }
    Ok(())
}
