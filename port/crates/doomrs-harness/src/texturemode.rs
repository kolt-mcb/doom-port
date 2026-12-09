//! `texture` mode: `op_texture` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::rdata::RenderData;
use doomrs::trace::Fnv64;
use doomrs::wad::Wad;

use crate::script::{strtol0, Scan, Script};
use crate::wadmode::Stop;

/// `fnv(FNV0, d, n)` over `n` bytes of `d`, zeros past its end (the
/// zone's padding).
fn hash_padded(d: &[u8], n: usize) -> u64 {
    let mut h = Fnv64::new();
    if d.len() >= n {
        h.update(&d[..n]);
    } else {
        h.update(d);
        h.update(&vec![0u8; n - d.len()]);
    }
    h.0
}

/// Writes the mode's lines to `out`.
pub fn run(sc: &Script, out: &mut Vec<u8>) -> Result<(), Stop> {
    // data_init: Z_Init, W_AddFile, W_GenerateHashTable.
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Die("cannot open iwad"));
    }
    wad.generate_hash_table();
    let mut rd = RenderData::init(&mut wad)?;

    for line in &sc.ops {
        let mut s = Scan::new(line);
        let Some(op) = s.tok(31) else { continue };
        s.ws();
        // An argument sscanf did not fill is the zeroed local: "".
        let a = s.tok(63).unwrap_or_default();
        match &op[..] {
            b"counts" => {
                let _ = writeln!(
                    out,
                    "textures {} flats {} first {} spritelumps {} sprites {}",
                    rd.numtextures(),
                    rd.numflats,
                    rd.firstflat,
                    rd.numspritelumps,
                    rd.numsprites()
                );
            }
            b"texture" => {
                let t = rd.check_texture_num_for_name(&a);
                if t < 0 {
                    out.extend_from_slice(&a);
                    out.extend_from_slice(b" -1\n");
                    continue;
                }
                let tu = t as usize;
                let mut h = Fnv64::new();
                for c in 0..rd.texturecolumnlump[tu].len() {
                    let lump = i32::from(rd.texturecolumnlump[tu][c]);
                    let ofs = i32::from(rd.texturecolumnofs[tu][c]);
                    h.update(&lump.to_le_bytes());
                    h.update(&ofs.to_le_bytes());
                }
                if rd.texturecompositesize[tu] > 0 {
                    // R_GetColumn builds the composite when it reads a
                    // column that has no single patch (lump -1).
                    let width = rd.texturecolumnlump[tu].len();
                    let mut c = 0;
                    while c < width && rd.texturecomposite[tu].is_none() {
                        if rd.texturecolumnlump[tu][c] == -1 {
                            rd.get_column(&mut wad, tu, c as i32)?;
                        }
                        c += 1;
                    }
                    let Some(comp) = &rd.texturecomposite[tu] else {
                        return Err(Stop::Die("composite was not built"));
                    };
                    h.update(&comp[..rd.texturecompositesize[tu] as usize]);
                }
                let tx = &rd.textures[tu];
                out.extend_from_slice(&a);
                let _ = writeln!(
                    out,
                    " {} {} {} {} {} {} {:016x}",
                    t,
                    tx.width,
                    tx.height,
                    tx.patchcount(),
                    rd.texturewidthmask[tu],
                    rd.texturecompositesize[tu],
                    h.0
                );
            }
            b"flat" => {
                let f = if wad.check_num_for_name(&a) < 0 { -1 } else { rd.flat_num_for_name(&wad, &a)? };
                if f < 0 {
                    out.extend_from_slice(&a);
                    out.extend_from_slice(b" -1\n");
                } else {
                    let d = wad.cache_lump_num(rd.firstflat + f)?;
                    let h = hash_padded(d, 4096);
                    out.extend_from_slice(&a);
                    let _ = writeln!(out, " {f} {h:016x}");
                }
            }
            b"colormaps" => {
                let _ = writeln!(out, "colormaps {:016x}", hash_padded(&rd.colormaps, 34 * 256));
            }
            b"spritelump" => {
                let k = strtol0(&a) as i32;
                if k < 0 || k >= rd.numspritelumps {
                    return Err(Stop::Die("spritelump out of range"));
                }
                let k = k as usize;
                let _ = writeln!(
                    out,
                    "spritelump {} {} {} {}",
                    k, rd.spritewidth[k], rd.spriteoffset[k], rd.spritetopoffset[k]
                );
            }
            b"sprite" => {
                let k = strtol0(&a) as i32;
                if k < 0 || k >= rd.numsprites() {
                    return Err(Stop::Die("sprite out of range"));
                }
                let sd = &rd.sprites[k as usize];
                let _ = write!(out, "sprite {} {}", k, sd.numframes());
                for f in &sd.frames {
                    let _ = write!(out, " [{}", f.rotate);
                    for r in 0..8 {
                        let _ = write!(out, " {}/{}", f.lump[r], f.flip[r]);
                    }
                    out.push(b']');
                }
                out.push(b'\n');
            }
            _ => return Err(Stop::Die("unknown texture op")),
        }
    }
    Ok(())
}
