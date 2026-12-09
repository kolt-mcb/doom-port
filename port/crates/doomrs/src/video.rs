//! Patch drawing: `V_DrawPatch` and `V_DrawPatchFlipped` of v_video.c.

use crate::patch::PatchBytes;
use crate::wad::WadError;

pub const SCREENWIDTH: usize = 320;
pub const SCREENHEIGHT: usize = 200;

/// Draws `patch` (a picture-format lump) at (x, y) into the 320x200 `screen`,
/// mirrored left-right when `flipped`. Errors as the RANGECHECK build does
/// when the patch does not fit on the screen.
pub fn draw_patch(screen: &mut [u8], x: i32, y: i32, patch: &[u8], flipped: bool) -> Result<(), WadError> {
    let p = PatchBytes(patch);
    let width = p.short(0);
    let height = p.short(2);
    let leftoffset = p.short(4);
    let topoffset = p.short(6);
    let y = y.wrapping_sub(topoffset);
    let x = x.wrapping_sub(leftoffset);

    if x < 0
        || x.wrapping_add(width) > SCREENWIDTH as i32
        || y < 0
        || y.wrapping_add(height) > SCREENHEIGHT as i32
    {
        return Err(WadError(if flipped {
            "Bad V_DrawPatchFlipped".to_string()
        } else {
            format!(
                "Bad V_DrawPatch x={x} y={y} patch.width={width} patch.height={height} topoffset={topoffset} leftoffset={leftoffset}"
            )
        }));
    }

    let w = width;
    let desttop0 = y as i64 * SCREENWIDTH as i64 + x as i64;
    for col in 0..w.max(0) {
        let src_col = if flipped { w - 1 - col } else { col };
        let desttop = desttop0 + i64::from(col);
        let mut column = i64::from(p.long(8 + 4 * i64::from(src_col)));
        loop {
            let topdelta = p.byte(column);
            if topdelta == 0xff {
                break;
            }
            let length = p.byte(column + 1);
            let mut source = column + 3;
            let mut dest = desttop + i64::from(topdelta) * SCREENWIDTH as i64;
            for _ in 0..length {
                if let Some(d) = usize::try_from(dest).ok().and_then(|d| screen.get_mut(d)) {
                    *d = p.byte(source);
                }
                source += 1;
                dest += SCREENWIDTH as i64;
            }
            column += i64::from(length) + 4;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x3 patch: column 0 has a post at row 1 of length 2, column 1 a
    /// post at row 0 of length 1.
    fn tiny() -> Vec<u8> {
        let mut p = Vec::new();
        for v in [2i16, 3, 0, 0] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.extend_from_slice(&16i32.to_le_bytes());
        p.extend_from_slice(&23i32.to_le_bytes());
        p.extend_from_slice(&[1, 2, 0, 7, 8, 0, 0xff]);
        p.extend_from_slice(&[0, 1, 0, 9, 0, 0xff]);
        p
    }

    #[test]
    fn draws_and_flips() {
        let mut s = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        draw_patch(&mut s, 10, 20, &tiny(), false).unwrap();
        assert_eq!(s[21 * 320 + 10], 7);
        assert_eq!(s[22 * 320 + 10], 8);
        assert_eq!(s[20 * 320 + 11], 9);
        let mut f = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        draw_patch(&mut f, 10, 20, &tiny(), true).unwrap();
        assert_eq!(f[21 * 320 + 11], 7);
        assert_eq!(f[20 * 320 + 10], 9);
    }

    #[test]
    fn range_check() {
        let mut s = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        assert!(draw_patch(&mut s, 319, 0, &tiny(), false).is_err());
        assert!(draw_patch(&mut s, -1, 0, &tiny(), true).is_err());
        assert!(draw_patch(&mut s, 318, 197, &tiny(), false).is_ok());
    }
}
