//! The random number generators: m_random.c.
//!
//! One table, two indices: `P_Random` drives the game simulation (and is
//! part of demo sync), `M_Random` everything else.

use crate::tables_data::RNDTABLE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Random {
    /// `rndindex` (M_Random).
    pub rndindex: i32,
    /// `prndindex` (P_Random).
    pub prndindex: i32,
}

impl Random {
    pub const fn new() -> Self {
        Random { rndindex: 0, prndindex: 0 }
    }

    /// `P_Random`.
    pub fn p_random(&mut self) -> i32 {
        self.prndindex = (self.prndindex + 1) & 0xff;
        i32::from(RNDTABLE[self.prndindex as usize])
    }

    /// `M_Random`.
    pub fn m_random(&mut self) -> i32 {
        self.rndindex = (self.rndindex + 1) & 0xff;
        i32::from(RNDTABLE[self.rndindex as usize])
    }

    /// `M_ClearRandom`.
    pub fn clear(&mut self) {
        self.rndindex = 0;
        self.prndindex = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences() {
        let mut r = Random::new();
        assert_eq!(r.p_random(), 8);
        assert_eq!(r.p_random(), 109);
        assert_eq!(r.m_random(), 8);
        for _ in 0..254 {
            r.p_random();
        }
        assert_eq!(r.prndindex, 0);
        assert_eq!(r.p_random(), 8);
        r.clear();
        assert_eq!(r, Random::new());
    }
}
