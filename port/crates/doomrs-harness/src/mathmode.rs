//! `math` mode: `op_math` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::angle::{point_to_angle2, point_to_dist};
use doomrs::fixed::{fixed_div, fixed_mul};
use doomrs::maputl::{aprox_distance, point_on_divline_side, DivLine};
use doomrs::random::Random;
use doomrs::tables::{slope_div, FINEANGLES, FINESINE, FINETANGENT, TANTOANGLE};

use crate::script::{Scan, Script};

/// Writes the mode's lines to `out`. `Err` is the message of `die()`.
pub fn run(sc: &Script, out: &mut Vec<u8>) -> Result<(), &'static str> {
    let mut rnd = Random::new();
    for line in &sc.ops {
        // sscanf(line, "%31s %lld %lld %lld %lld %lld %lld", ...): stops at
        // the first conversion that fails; the rest stay 0.
        let mut s = Scan::new(line);
        let op = match s.tok(31) {
            Some(op) => op,
            None => continue,
        };
        let mut a = [0i64; 6];
        for x in a.iter_mut() {
            match s.int() {
                Some(v) => *x = v,
                None => break,
            }
        }
        let f = |i: usize| a[i] as i32;
        match &op[..] {
            b"fixedmul" => writeln!(out, "{}", fixed_mul(f(0), f(1))),
            b"fixeddiv" => writeln!(out, "{}", fixed_div(f(0), f(1))),
            b"pointtoangle" => writeln!(out, "{}", point_to_angle2(f(0), f(1), f(2), f(3))),
            b"pointtodist" => writeln!(out, "{}", point_to_dist(f(0), f(1), f(2), f(3))),
            b"aproxdist" => writeln!(out, "{}", aprox_distance(f(0), f(1))),
            b"slopediv" => writeln!(out, "{}", slope_div(a[0] as u32, a[1] as u32)),
            b"finesine" => {
                let n = (5 * FINEANGLES / 4) as i64;
                writeln!(out, "{}", FINESINE[((a[0] % n + n) % n) as usize])
            }
            b"finetangent" => writeln!(out, "{}", FINETANGENT[(a[0] & (FINEANGLES / 2 - 1) as i64) as usize]),
            b"tantoangle" => writeln!(out, "{}", TANTOANGLE[(a[0] & 2047) as usize]),
            b"divlineside" => {
                let d = DivLine { x: f(2), y: f(3), dx: f(4), dy: f(5) };
                writeln!(out, "{}", point_on_divline_side(f(0), f(1), &d))
            }
            b"prandom" | b"mrandom" => {
                let mut k: i64 = 0;
                while k < a[0] {
                    let v = if op[0] == b'p' { rnd.p_random() } else { rnd.m_random() };
                    let sep = if k + 1 < a[0] { ' ' } else { '\n' };
                    let _ = write!(out, "{v}{sep}");
                    k += 1;
                }
                Ok(())
            }
            b"clearrandom" => {
                rnd.clear();
                writeln!(out, "ok")
            }
            _ => return Err("unknown math op"),
        }
        .expect("writing to a Vec cannot fail");
    }
    Ok(())
}
