//! Bytes of a cached lump, read the way the original's zone lets you read
//! them.

/// A cached lump, with the zero padding the original's zone gives it.
///
/// Like every zone block, a cached lump is followed by 256 zero bytes
/// (spec/HARNESS.md), so the reads that run just past its end give 0.
#[derive(Clone, Copy)]
pub struct PatchBytes<'a>(pub &'a [u8]);

impl<'a> PatchBytes<'a> {
    /// One byte of the lump: 0 in the padding, 0xff further past it.
    pub fn byte(&self, at: i64) -> u8 {
        if at < 0 {
            // Before the lump: never reached by a well-formed lump.
            return 0xff;
        }
        let at = at as u64;
        let len = self.0.len() as u64;
        if at < len {
            self.0[at as usize]
        } else if at < len + 256 {
            0
        } else {
            // Past the zero padding the C reads unrelated memory; a walk that
            // runs off the end stops there (0xff ends a column) rather than
            // loop forever.
            0xff
        }
    }

    /// A little-endian short, sign-extended to i32.
    pub fn short(&self, at: i64) -> i32 {
        i32::from(i16::from_le_bytes([self.byte(at), self.byte(at + 1)]))
    }

    /// A little-endian int.
    pub fn long(&self, at: i64) -> i32 {
        i32::from_le_bytes([self.byte(at), self.byte(at + 1), self.byte(at + 2), self.byte(at + 3)])
    }
}
