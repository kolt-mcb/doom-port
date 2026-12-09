//! Screen drawing: `v_video.c`.

/// `SCREENWIDTH` and `SCREENHEIGHT` of doomdef.h / i_video.h.
pub const SCREENWIDTH: usize = 320;
pub const SCREENHEIGHT: usize = 200;

/// Bytes the harness's zone allocator puts after every block (all zero), so
/// reads that run a little past the end of a lump read zeros.
const ZONE_PAD: usize = 256;

/// A byte of a cached lump as the C reads it: past the end it reads the
/// zone's zero padding.
fn byte_at(lump: &[u8], i: usize) -> u8 {
    lump.get(i).copied().unwrap_or(0)
}

fn short_at(lump: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([byte_at(lump, i), byte_at(lump, i + 1)])
}

fn long_at(lump: &[u8], i: usize) -> i32 {
    i32::from_le_bytes([byte_at(lump, i), byte_at(lump, i + 1), byte_at(lump, i + 2), byte_at(lump, i + 3)])
}

/// The header of a `patch_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchHeader {
    pub width: i16,
    pub height: i16,
    pub leftoffset: i16,
    pub topoffset: i16,
}

impl PatchHeader {
    pub fn read(patch: &[u8]) -> Self {
        PatchHeader {
            width: short_at(patch, 0),
            height: short_at(patch, 2),
            leftoffset: short_at(patch, 4),
            topoffset: short_at(patch, 6),
        }
    }
}

/// `V_DrawPatch` (`flipped == false`) and `V_DrawPatchFlipped` into a
/// `SCREENWIDTH * SCREENHEIGHT` buffer. `Err` is the `I_Error` message of
/// the RANGECHECK test.
pub fn draw_patch(screen: &mut [u8], x: i32, y: i32, patch: &[u8], flipped: bool) -> Result<(), String> {
    let h = PatchHeader::read(patch);
    let y = y.wrapping_sub(i32::from(h.topoffset));
    let x = x.wrapping_sub(i32::from(h.leftoffset));
    let w = i32::from(h.width);

    if x < 0
        || x.wrapping_add(w) > SCREENWIDTH as i32
        || y < 0
        || y.wrapping_add(i32::from(h.height)) > SCREENHEIGHT as i32
    {
        return Err(if flipped {
            "Bad V_DrawPatchFlipped".to_string()
        } else {
            format!(
                "Bad V_DrawPatch x={} y={} patch.width={} patch.height={} topoffset={} leftoffset={}",
                x, y, h.width, h.height, h.topoffset, h.leftoffset
            )
        });
    }

    // Past the zone padding the C would read other memory; stop there.
    let limit = patch.len() + ZONE_PAD;
    let mut desttop = (y as usize) * SCREENWIDTH + x as usize;
    for col in 0..w {
        let src_col = if flipped { w - 1 - col } else { col };
        let ofs = long_at(patch, 8 + 4 * src_col as usize);
        let mut column = ofs as u32 as usize;
        loop {
            if column >= limit {
                break;
            }
            let topdelta = byte_at(patch, column);
            if topdelta == 0xff {
                break;
            }
            let length = byte_at(patch, column + 1) as usize;
            let mut source = column + 3;
            let mut dest = desttop + topdelta as usize * SCREENWIDTH;
            for _ in 0..length {
                if let Some(d) = screen.get_mut(dest) {
                    *d = byte_at(patch, source);
                }
                source += 1;
                dest += SCREENWIDTH;
            }
            column += length + 4;
        }
        desttop += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x3 patch: column 0 has one post of 2 pixels at row 1, column 1
    /// has a post of 1 pixel at row 0 and one of 1 pixel at row 2.
    fn tiny_patch() -> Vec<u8> {
        let mut p = Vec::new();
        for v in [2i16, 3, 0, 0] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        let c0 = 16u32;
        let c1 = c0 + 4 + 2 + 1;
        p.extend_from_slice(&c0.to_le_bytes());
        p.extend_from_slice(&c1.to_le_bytes());
        p.extend_from_slice(&[1, 2, 0, 10, 11, 0, 0xff]);
        p.extend_from_slice(&[0, 1, 0, 20, 0, 2, 1, 0, 21, 0, 0xff]);
        p
    }

    #[test]
    fn draws_posts() {
        let mut s = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        draw_patch(&mut s, 5, 7, &tiny_patch(), false).unwrap();
        assert_eq!(s[8 * SCREENWIDTH + 5], 10);
        assert_eq!(s[9 * SCREENWIDTH + 5], 11);
        assert_eq!(s[7 * SCREENWIDTH + 6], 20);
        assert_eq!(s[9 * SCREENWIDTH + 6], 21);
        assert_eq!(s.iter().filter(|&&b| b != 0).count(), 4);
    }

    #[test]
    fn draws_flipped() {
        let mut s = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        draw_patch(&mut s, 5, 7, &tiny_patch(), true).unwrap();
        assert_eq!(s[8 * SCREENWIDTH + 6], 10);
        assert_eq!(s[7 * SCREENWIDTH + 5], 20);
    }

    #[test]
    fn range_check() {
        let mut s = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        assert!(draw_patch(&mut s, 319, 0, &tiny_patch(), false).is_err());
        assert!(draw_patch(&mut s, 0, -1, &tiny_patch(), true).is_err());
    }
}
