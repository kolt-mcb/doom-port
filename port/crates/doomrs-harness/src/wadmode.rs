//! `wad` mode: `op_wad` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};

use crate::script::{strtol0, Scan, Script};

/// Why the run stopped early: `die()` or an `I_Error` (both end the trace
/// with `END error`).
pub enum Stop {
    Die(&'static str),
    Error(WadError),
    /// The run reached code the port does not have yet: the mode is not
    /// implemented for this script (exit code 3).
    Unimplemented(String),
}

impl From<WadError> for Stop {
    fn from(e: WadError) -> Self {
        Stop::Error(e)
    }
}

/// Writes the mode's lines to `out`.
pub fn run(sc: &Script, out: &mut Vec<u8>) -> Result<(), Stop> {
    // data_init: Z_Init, W_AddFile, W_GenerateHashTable.
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Die("cannot open iwad"));
    }
    wad.generate_hash_table();
    let _ = writeln!(out, "numlumps {}", wad.num_lumps());
    for line in &sc.ops {
        let mut s = Scan::new(line);
        let op = s.tok(31);
        s.ws();
        let a = s.tok(63);
        let (op, a) = match (op, a) {
            (Some(op), Some(a)) => (op, a),
            _ => return Err(Stop::Die("bad wad line")),
        };
        match &op[..] {
            b"name" => {
                let n = wad.check_num_for_name(&a);
                if n < 0 {
                    out.extend_from_slice(&a);
                    out.extend_from_slice(b" -1\n");
                } else {
                    let len = wad.lump_length(n as u32)?;
                    let d = wad.cache_lump_num(n)?;
                    let h = Fnv64::hash(d);
                    out.extend_from_slice(&a);
                    let _ = writeln!(out, " {n} {len} {h:016x}");
                }
            }
            b"num" => {
                let n = strtol0(&a) as i32;
                if n < 0 || n as u32 >= wad.num_lumps() {
                    let _ = writeln!(out, "{n} -");
                } else {
                    let len = wad.lump_length(n as u32)?;
                    let name = wad.lumps[n as usize].name_str().to_vec();
                    let d = wad.cache_lump_num(n)?;
                    let h = Fnv64::hash(d);
                    let _ = write!(out, "{n} ");
                    if name.is_empty() {
                        out.push(b'-');
                    } else {
                        out.extend_from_slice(&name);
                    }
                    let _ = writeln!(out, " {len} {h:016x}");
                }
            }
            _ => return Err(Stop::Die("unknown wad op")),
        }
    }
    Ok(())
}
