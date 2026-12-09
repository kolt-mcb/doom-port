//! `texture` mode: `op_texture` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::rdata::RData;
use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};

use crate::script::{strtol0, Scan, Script};
use crate::wadmode::Stop;

/// Writes the mode's lines to `out`.
pub fn run(sc: &Script, out: &mut Vec<u8>) -> Result<(), Stop> {
    // data_init: Z_Init, W_AddFile, W_GenerateHashTable.
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Die("cannot open iwad"));
    }
    wad.generate_hash_table();
    // R_InitData, then R_InitSprites.
    let mut rd = RData::new(&mut wad)?;

    for line in &sc.ops {
        let mut s = Scan::new(line);
        // sscanf("%31s %63s"): with no second word `a` stays empty.
        let op = match s.tok(31) {
            Some(op) => op,
            None => continue,
        };
        let a = s.tok(63).unwrap_or_default();
        match &op[..] {
            b"counts" => {
                let _ = writeln!(
                    out,
                    "textures {} flats {} first {} spritelumps {} sprites {}",
                    rd.textures.len(),
                    rd.numflats,
                    rd.firstflat,
                    rd.numspritelumps,
                    rd.sprites.len()
                );
                Ok(())
            }
            b"texture" => texture(&mut rd, &mut wad, out, &a),
            b"flat" => flat(&mut wad, &rd, out, &a).map_err(Stop::Error),
            b"colormaps" => {
                let _ = writeln!(out, "colormaps {:016x}", Fnv64::hash(&rd.colormaps));
                Ok(())
            }
            b"spritelump" => {
                let k = strtol0(&a);
                if k < 0 || k >= i64::from(rd.numspritelumps) {
                    return Err(Stop::Die("spritelump out of range"));
                }
                let k = k as usize;
                let _ = writeln!(
                    out,
                    "spritelump {} {} {} {}",
                    k,
                    rd.spritewidth[k],
                    rd.spriteoffset[k],
                    rd.spritetopoffset[k]
                );
                Ok(())
            }
            b"sprite" => {
                let k = strtol0(&a);
                if k < 0 || k >= rd.sprites.len() as i64 {
                    return Err(Stop::Die("sprite out of range"));
                }
                let sp = &rd.sprites[k as usize];
                let mut line = format!("sprite {} {}", k, sp.numframes);
                for f in &sp.frames {
                    line.push_str(&format!(" [{}", f.rotate));
                    for r in 0..8 {
                        line.push_str(&format!(" {}/{}", f.lump[r], f.flip[r]));
                    }
                    line.push(']');
                }
                line.push('\n');
                out.extend_from_slice(line.as_bytes());
                Ok(())
            }
            _ => Err(Stop::Die("unknown texture op")),
        }?;
    }
    Ok(())
}

/// `texture NAME`: the columns of one texture, then its composite when it has
/// one.
fn texture(rd: &mut RData, wad: &mut Wad, out: &mut Vec<u8>, a: &[u8]) -> Result<(), Stop> {
    let t = rd.check_texture_num_for_name(a);
    if t < 0 {
        let _ = writeln!(out, "{} -1", String::from_utf8_lossy(a));
        return Ok(());
    }
    let t = t as usize;
    let width = i32::from(rd.textures[t].width);
    let mut h = Fnv64::new();
    for c in 0..width {
        let at = c as usize;
        let lump = i32::from(rd.textures[t].columnlump[at]);
        let ofs = i32::from(rd.textures[t].columnofs[at]);
        h.update(&lump.to_le_bytes());
        h.update(&ofs.to_le_bytes());
    }
    if rd.textures[t].compositesize > 0 {
        // R_GetColumn builds the composite when it reads a column that has
        // no single patch of its own.
        let mut c = 0;
        while c < width && rd.textures[t].composite.is_none() {
            if rd.textures[t].columnlump[c as usize] == -1 {
                rd.get_column(wad, t, c)?;
            }
            c += 1;
        }
        match rd.textures[t].composite.as_ref() {
            Some(comp) => {
                let n = usize::try_from(rd.textures[t].compositesize).unwrap_or(0);
                h.update(&comp[..n.min(comp.len())]);
            }
            None => return Err(Stop::Die("composite was not built")),
        }
    }
    let tx = &rd.textures[t];
    let _ = writeln!(
        out,
        "{} {} {} {} {} {} {} {:016x}",
        String::from_utf8_lossy(a),
        t,
        tx.width,
        tx.height,
        tx.patchcount,
        tx.widthmask,
        tx.compositesize,
        h.0
    );
    Ok(())
}

/// `flat NAME`: the bytes of one flat lump.
fn flat(wad: &mut Wad, rd: &RData, out: &mut Vec<u8>, a: &[u8]) -> Result<(), WadError> {
    let n = wad.check_num_for_name(a);
    if n < 0 {
        let _ = writeln!(out, "{} -1", String::from_utf8_lossy(a));
        return Ok(());
    }
    let f = n - rd.firstflat;
    // fnv() reads 4096 bytes whatever the lump's size, and a cached lump is
    // followed by 256 zero bytes.
    let mut d = wad.cache_lump_num(rd.firstflat + f)?.to_vec();
    d.resize(4096, 0);
    let _ = writeln!(out, "{} {} {:016x}", String::from_utf8_lossy(a), f, Fnv64::hash(&d));
    Ok(())
}
