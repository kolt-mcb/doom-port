//! Trigonometry tables and angles: tables.c / tables.h.

pub use crate::tables_data::{FINESINE, FINETANGENT, GAMMATABLE, TANTOANGLE};
pub use crate::tables_past_end::{FINETANGENT_PAST_END, FROM_REFERENCE};

/// Binary angle: the full circle is 2^32.
pub type Angle = u32;

pub const FINEANGLES: usize = 8192;
pub const FINEMASK: usize = FINEANGLES - 1;
/// From an `Angle` to a fine-table index.
pub const ANGLETOFINESHIFT: u32 = 19;

pub const ANG45: Angle = 0x2000_0000;
pub const ANG90: Angle = 0x4000_0000;
pub const ANG180: Angle = 0x8000_0000;
pub const ANG270: Angle = 0xc000_0000;
pub const ANG_MAX: Angle = 0xffff_ffff;
pub const ANG1: Angle = ANG45 / 45;
pub const ANG60: Angle = ANG180 / 3;
pub const ANG1_X: Angle = 0x0100_0000;

pub const SLOPERANGE: u32 = 2048;
pub const SLOPEBITS: i32 = 11;
pub const DBITS: i32 = crate::fixed::FRACBITS - SLOPEBITS;

/// `finesine[i]`.
pub fn finesine(i: usize) -> i32 {
    FINESINE[i]
}

/// `finecosine[i]`, which is `finesine[i + FINEANGLES/4]`.
pub fn finecosine(i: usize) -> i32 {
    FINESINE[i + FINEANGLES / 4]
}

/// `finetangent[i]` as the C reads it for `i` up to FINEANGLES - 1: past
/// the array's 4096 entries it reads the reference build's read-only data
/// (`R_RenderSegLoop` does, with the view point almost on a wall's line).
pub fn finetangent(i: usize) -> i32 {
    match i.checked_sub(FINEANGLES / 2) {
        None => FINETANGENT[i],
        Some(j) => FINETANGENT_PAST_END[j],
    }
}

/// `SlopeDiv`: an index into `tantoangle` for num/den, at most SLOPERANGE.
pub fn slope_div(num: u32, den: u32) -> u32 {
    if den < 512 {
        SLOPERANGE
    } else {
        let ans = (num << 3) / (den >> 8);
        if ans <= SLOPERANGE {
            ans
        } else {
            SLOPERANGE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(FINESINE[0], 25);
        assert_eq!(FINESINE[10239], 65535);
        assert_eq!(finecosine(0), FINESINE[2048]);
        assert_eq!(FINETANGENT[0], -170910304);
        assert_eq!(FINETANGENT[4095], 170910304);
        assert_eq!(TANTOANGLE[0], 0);
        assert_eq!(TANTOANGLE[2048], 536870912);
        assert_eq!(GAMMATABLE[0][0], 1);
    }

    #[test]
    fn finetangent_past_end() {
        assert_eq!(finetangent(4095), 170910304);
        assert_eq!(finetangent(4096), FINETANGENT_PAST_END[0]);
        assert_eq!(finetangent(8191), FINETANGENT_PAST_END[4095]);
        if FROM_REFERENCE {
            // "Bad V" of "Bad V_DrawPatchFlipped", right after the array.
            assert_eq!(finetangent(4096), i32::from_le_bytes(*b"Bad "));
        }
    }

    /// The table must be the bytes after `finetangent` in the reference
    /// build; checked when `ref/build/doomref` exists (`sh ref/build.sh`)
    /// and the table is this architecture's.
    #[test]
    fn finetangent_past_end_matches_reference() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ref/build/doomref");
        let Ok(d) = std::fs::read(&p) else { return };
        if !FROM_REFERENCE {
            eprintln!("no finetangent past-end table for this architecture; not compared");
            return;
        }
        let u16_at = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize;
        let u32_at = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize;
        let u64_at = |o: usize| u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) as usize;
        assert_eq!(&d[..4], b"\x7fELF");
        assert_eq!(d[5], 1, "little-endian ELF");
        // ELF64 or ELF32: header, section, symbol and program header fields.
        let c64 = d[4] == 2;
        let word = |o: usize| if c64 { u64_at(o) } else { u32_at(o) };
        let (shoff, shentsize, shnum) = if c64 {
            (u64_at(0x28), u16_at(0x3a), u16_at(0x3c))
        } else {
            (u32_at(0x20), u16_at(0x2e), u16_at(0x30))
        };
        let (phoff, phentsize, phnum) = if c64 {
            (u64_at(0x20), u16_at(0x36), u16_at(0x38))
        } else {
            (u32_at(0x1c), u16_at(0x2a), u16_at(0x2c))
        };
        // sh_link, sh_offset, sh_size.
        let (sh_link, sh_off, sh_size) = if c64 { (40, 24, 32) } else { (24, 16, 20) };
        let sec = |i: usize| shoff + i * shentsize;
        let symtab = (0..shnum).map(sec).find(|&s| u32_at(s + 4) == 2).expect("symtab");
        let strtab = sec(u32_at(symtab + sh_link));
        let (stroff, symoff, symsize) = (word(strtab + sh_off), word(symtab + sh_off), word(symtab + sh_size));
        // Symbol entry size and st_value offset.
        let (sym_size, st_value) = if c64 { (24, 8) } else { (16, 4) };
        let addr = (symoff..symoff + symsize)
            .step_by(sym_size)
            .find(|&o| {
                let n = stroff + u32_at(o);
                d[n..].split(|&b| b == 0).next() == Some(b"finetangent")
            })
            .map(|o| word(o + st_value))
            .expect("finetangent symbol");
        // p_offset, p_vaddr, p_filesz.
        let (p_off, p_vaddr, p_filesz) = if c64 { (8, 16, 32) } else { (4, 8, 16) };
        let off = (0..phnum)
            .map(|i| phoff + i * phentsize)
            .find(|&h| {
                let (vaddr, filesz) = (word(h + p_vaddr), word(h + p_filesz));
                u32_at(h) == 1 && vaddr <= addr && addr + 2 * 4 * 4096 <= vaddr + filesz
            })
            .map(|h| addr - word(h + p_vaddr) + word(h + p_off))
            .expect("finetangent and the 16 KiB after it in one loaded segment");
        let word = |i: usize| i32::from_le_bytes(d[off + 4 * i..off + 4 * i + 4].try_into().unwrap());
        for i in 0..FINEANGLES {
            assert_eq!(finetangent(i), word(i), "finetangent[{i}]");
        }
    }

    #[test]
    fn slopes() {
        assert_eq!(slope_div(5, 511), SLOPERANGE);
        assert_eq!(slope_div(1 << 20, 1 << 20), SLOPERANGE);
        assert_eq!(slope_div(1 << 19, 1 << 20), 1024);
        // num << 3 wraps in 32 bits.
        assert_eq!(slope_div(0x2000_0001, 1 << 20), 0);
    }
}
