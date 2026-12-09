//! Movement, collision, shooting and using: p_map.c and the level parts of
//! p_maputl.c (blockmap iterators, path traversal, line openings).
//!
//! The original's callbacks (`PIT_*`, `PTR_*`) are `fn(&mut World, ...)`
//! values, and its file-level globals live in [`MapVars`] (`World::mv`).

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info;
use crate::level::{SlopeType, BOXBOTTOM, BOXLEFT, BOXRIGHT, BOXTOP, MAPBLOCKSHIFT, MAXRADIUS, ML_BLOCKING, ML_TWOSIDED};
use crate::maputl::{aprox_distance, point_on_divline_side, DivLine};
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANGLETOFINESHIFT};
use crate::world::*;

pub const ML_BLOCKMONSTERS: i16 = 2;
pub const MAPBLOCKUNITS: i32 = 128;
pub const MAPBLOCKSIZE: Fixed = MAPBLOCKUNITS * FRACUNIT;
pub const MAPBTOFRAC: i32 = MAPBLOCKSHIFT - FRACBITS;
pub const MAXMOVE: Fixed = 30 * FRACUNIT;
pub const USERANGE: Fixed = 64 * FRACUNIT;
pub const MISSILERANGE: Fixed = 32 * 64 * FRACUNIT;

pub const PT_ADDLINES: i32 = 1;
pub const PT_ADDTHINGS: i32 = 2;
pub const PT_EARLYOUT: i32 = 4;

const MAXINTERCEPTS_ORIGINAL: usize = 128;
const MAXSPECIALCROSS_ORIGINAL: usize = 8;

/// `DEFAULT_SPECHIT_MAGIC`: the base address `SpechitOverrun` uses.
const DEFAULT_SPECHIT_MAGIC: u32 = 0x01C0_9C98;

/// What an intercept hit (`intercept_t.d`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterceptKind {
    Line(usize),
    Thing(usize),
}

/// `intercept_t`.
#[derive(Clone, Copy, Debug)]
pub struct Intercept {
    pub frac: Fixed,
    pub d: InterceptKind,
}

impl Intercept {
    pub fn isaline(&self) -> bool {
        matches!(self.d, InterceptKind::Line(_))
    }
}

/// The globals p_map.c and p_maputl.c share between calls (`tmthing`,
/// `tmfloorz`, `linetarget`, `opentop`, ...).
#[derive(Clone, Debug, Default)]
pub struct MapVars {
    /// `linetarget`: the mobj the last `P_AimLineAttack`/`P_LineAttack` hit.
    pub linetarget: Option<usize>,
    // p_maputl.c
    pub opentop: Fixed,
    pub openbottom: Fixed,
    pub openrange: Fixed,
    pub lowfloor: Fixed,
    pub intercepts: Vec<Intercept>,
    pub trace: DivLine,
    pub earlyout: bool,
    /// `bulletslope` of p_pspr.c: kept here because the intercepts overrun
    /// emulation writes to it.
    pub bulletslope: Fixed,
    // p_map.c
    pub tmbbox: [Fixed; 4],
    pub tmthing: usize,
    pub tmflags: i32,
    pub tmx: Fixed,
    pub tmy: Fixed,
    pub floatok: bool,
    pub tmfloorz: Fixed,
    pub tmceilingz: Fixed,
    pub tmdropoffz: Fixed,
    pub ceilingline: Option<usize>,
    pub spechit: Vec<usize>,
    pub bestslidefrac: Fixed,
    pub secondslidefrac: Fixed,
    pub bestslideline: Option<usize>,
    pub secondslideline: Option<usize>,
    pub slidemo: usize,
    pub tmxmove: Fixed,
    pub tmymove: Fixed,
    pub shootthing: usize,
    pub shootz: Fixed,
    pub la_damage: i32,
    pub attackrange: Fixed,
    pub aimslope: Fixed,
    pub topslope: Fixed,
    pub bottomslope: Fixed,
    pub usething: usize,
    pub bombsource: Option<usize>,
    pub bombspot: usize,
    pub bombdamage: i32,
    /// `crushchange` (a boolean the spechit overrun can set to any value).
    pub crushchange: i32,
    /// `nofit` (a boolean the spechit overrun can set to any value).
    pub nofit: i32,
}

/// A `PIT_*` thing callback.
pub type ThingFn = fn(&mut World, usize) -> bool;
/// A `PIT_*` line callback.
pub type LineFn = fn(&mut World, usize) -> bool;
/// A `PTR_*` traverser.
pub type TravFn = fn(&mut World, &Intercept) -> bool;

impl World {
    // ------------------------------------------------------------ p_maputl

    /// `P_PointOnLineSide`: 0 (front) or 1 (back).
    pub fn point_on_line_side(&self, x: Fixed, y: Fixed, line: usize) -> i32 {
        let ld = &self.level.lines[line];
        let v1 = self.level.vertexes[ld.v1];
        if ld.dx == 0 {
            if x <= v1.x {
                return i32::from(ld.dy > 0);
            }
            return i32::from(ld.dy < 0);
        }
        if ld.dy == 0 {
            if y <= v1.y {
                return i32::from(ld.dx < 0);
            }
            return i32::from(ld.dx > 0);
        }
        let dx = x.wrapping_sub(v1.x);
        let dy = y.wrapping_sub(v1.y);
        let left = fixed_mul(ld.dy >> FRACBITS, dx);
        let right = fixed_mul(dy, ld.dx >> FRACBITS);
        if right < left {
            0 // front side
        } else {
            1 // back side
        }
    }

    /// `P_BoxOnLineSide`: 0 or 1, -1 if the box crosses the line.
    pub fn box_on_line_side(&self, tmbox: &[Fixed; 4], line: usize) -> i32 {
        let ld = &self.level.lines[line];
        let v1 = self.level.vertexes[ld.v1];
        let (p1, p2);
        match ld.slopetype {
            SlopeType::Horizontal => {
                let mut a = i32::from(tmbox[BOXTOP] > v1.y);
                let mut b = i32::from(tmbox[BOXBOTTOM] > v1.y);
                if ld.dx < 0 {
                    a ^= 1;
                    b ^= 1;
                }
                p1 = a;
                p2 = b;
            }
            SlopeType::Vertical => {
                let mut a = i32::from(tmbox[BOXRIGHT] < v1.x);
                let mut b = i32::from(tmbox[BOXLEFT] < v1.x);
                if ld.dy < 0 {
                    a ^= 1;
                    b ^= 1;
                }
                p1 = a;
                p2 = b;
            }
            SlopeType::Positive => {
                p1 = self.point_on_line_side(tmbox[BOXLEFT], tmbox[BOXTOP], line);
                p2 = self.point_on_line_side(tmbox[BOXRIGHT], tmbox[BOXBOTTOM], line);
            }
            SlopeType::Negative => {
                p1 = self.point_on_line_side(tmbox[BOXRIGHT], tmbox[BOXTOP], line);
                p2 = self.point_on_line_side(tmbox[BOXLEFT], tmbox[BOXBOTTOM], line);
            }
        }
        if p1 == p2 {
            p1
        } else {
            -1
        }
    }

    /// `P_MakeDivline`.
    pub fn make_divline(&self, line: usize) -> DivLine {
        let li = &self.level.lines[line];
        let v1 = self.level.vertexes[li.v1];
        DivLine { x: v1.x, y: v1.y, dx: li.dx, dy: li.dy }
    }

    /// `P_LineOpening`: sets `opentop`, `openbottom`, `openrange` and
    /// `lowfloor` for the window through a two sided line.
    pub fn line_opening(&mut self, line: usize) {
        let ld = &self.level.lines[line];
        if ld.sidenum[1] == -1 {
            // single sided line
            self.mv.openrange = 0;
            return;
        }
        let (Some(fs), Some(bs)) = (ld.frontsector, ld.backsector) else {
            self.missing("P_LineOpening: two-sided line without sectors");
            self.mv.openrange = 0;
            return;
        };
        let front = &self.level.sectors[fs];
        let back = &self.level.sectors[bs];
        self.mv.opentop =
            if front.ceilingheight < back.ceilingheight { front.ceilingheight } else { back.ceilingheight };
        if front.floorheight > back.floorheight {
            self.mv.openbottom = front.floorheight;
            self.mv.lowfloor = back.floorheight;
        } else {
            self.mv.openbottom = back.floorheight;
            self.mv.lowfloor = front.floorheight;
        }
        self.mv.openrange = self.mv.opentop.wrapping_sub(self.mv.openbottom);
    }

    /// `P_BlockLinesIterator`.
    pub fn block_lines_iterator(&mut self, x: i32, y: i32, func: LineFn) -> bool {
        let l = &self.level;
        if x < 0 || y < 0 || x >= l.bmapwidth || y >= l.bmapheight {
            return true;
        }
        let offset = (y * l.bmapwidth + x) as usize;
        let mut list = i64::from(l.blockmap_offset(offset));
        loop {
            let v = self.level.blockmap_short(list);
            if v == -1 {
                break;
            }
            if list >= self.level.blockmaplump.len() as i64 + 128 {
                // ran off the end of the lump and its zero padding
                self.missing("P_BlockLinesIterator: unterminated block list");
                break;
            }
            list += 1;
            let ld = v as usize;
            if v < 0 || ld >= self.level.lines.len() {
                self.missing("P_BlockLinesIterator: bad line number");
                return true;
            }
            if self.level.lines[ld].validcount == self.validcount {
                continue; // line has already been checked
            }
            self.level.lines[ld].validcount = self.validcount;
            if !func(self, ld) {
                return false;
            }
        }
        true // everything was checked
    }

    /// `P_BlockThingsIterator`.
    pub fn block_things_iterator(&mut self, x: i32, y: i32, func: ThingFn) -> bool {
        let l = &self.level;
        if x < 0 || y < 0 || x >= l.bmapwidth || y >= l.bmapheight {
            return true;
        }
        let mut mobj = l.blocklinks[(y * l.bmapwidth + x) as usize];
        while let Some(m) = mobj {
            if !func(self, m) {
                return false;
            }
            mobj = self.mo(m).bnext;
        }
        true
    }

    /// `InterceptsOverrun`: what vanilla Doom overwrote when more than 128
    /// intercepts were added (from PrBoom-plus, as doomgeneric has it).
    fn intercepts_overrun(&mut self, num_intercepts: usize, intercept: Intercept) {
        if num_intercepts <= MAXINTERCEPTS_ORIGINAL {
            // No overrun
            return;
        }
        let location = ((num_intercepts - MAXINTERCEPTS_ORIGINAL - 1) * 12) as i32;
        // Overwrite memory that is overwritten in Vanilla Doom, using
        // the values from the intercept structure.
        self.intercepts_memory_overrun(location, intercept.frac);
        self.intercepts_memory_overrun(location + 4, i32::from(intercept.isaline()));
        // The original writes the low 32 bits of the thing/line pointer
        // here, an address this port does not have; it writes 0.
        self.intercepts_memory_overrun(location + 8, 0);
    }

    /// `InterceptsMemoryOverrun`.
    fn intercepts_memory_overrun(&mut self, location: i32, value: i32) {
        // (len, which) in vanilla's memory order; None: not emulated.
        const TABLE: [(i32, u8); 22] = [
            (4, 0),
            (4, 0),  // earlyout
            (4, 0),  // intercept_p
            (4, 1),  // lowfloor
            (4, 2),  // openbottom
            (4, 3),  // opentop
            (4, 4),  // openrange
            (4, 0),
            (120, 0), // activeplats
            (8, 0),
            (4, 5),  // bulletslope
            (4, 0),  // swingx
            (4, 0),  // swingy
            (4, 0),
            (40, 6), // playerstarts (int16 array)
            (4, 0),  // blocklinks
            (4, 7),  // bmapwidth
            (4, 0),  // blockmap
            (4, 8),  // bmaporgx
            (4, 9),  // bmaporgy
            (4, 0),  // blockmaplump
            (4, 10), // bmapheight
        ];
        let mut offset = 0;
        for &(len, which) in TABLE.iter() {
            if offset + len > location {
                match which {
                    1 => self.mv.lowfloor = value,
                    2 => self.mv.openbottom = value,
                    3 => self.mv.opentop = value,
                    4 => self.mv.openrange = value,
                    5 => self.mv.bulletslope = value,
                    6 => {
                        let index = ((location - offset) / 2) as usize;
                        self.set_playerstart_short(index, (value & 0xffff) as i16);
                        self.set_playerstart_short(index + 1, ((value >> 16) & 0xffff) as i16);
                    }
                    7 => self.level.bmapwidth = value,
                    8 => self.level.bmaporgx = value,
                    9 => self.level.bmaporgy = value,
                    10 => self.level.bmapheight = value,
                    _ => {}
                }
                return;
            }
            offset += len;
        }
    }

    /// Writes short `index` of `playerstarts` viewed as an array of shorts.
    fn set_playerstart_short(&mut self, index: usize, v: i16) {
        let (p, f) = (index / 5, index % 5);
        let Some(mt) = self.playerstarts.get_mut(p) else { return };
        match f {
            0 => mt.x = v,
            1 => mt.y = v,
            2 => mt.angle = v,
            3 => mt.type_ = v,
            _ => mt.options = v,
        }
    }

    /// `PIT_AddLineIntercepts`.
    fn pit_add_line_intercepts(&mut self, ld: usize) -> bool {
        let trace = self.mv.trace;
        let (s1, s2);
        // avoid precision problems with two routines
        if trace.dx > FRACUNIT * 16 || trace.dy > FRACUNIT * 16 || trace.dx < -FRACUNIT * 16 || trace.dy < -FRACUNIT * 16
        {
            let line = &self.level.lines[ld];
            let v1 = self.level.vertexes[line.v1];
            let v2 = self.level.vertexes[line.v2];
            s1 = point_on_divline_side(v1.x, v1.y, &trace);
            s2 = point_on_divline_side(v2.x, v2.y, &trace);
        } else {
            s1 = self.point_on_line_side(trace.x, trace.y, ld);
            s2 = self.point_on_line_side(trace.x.wrapping_add(trace.dx), trace.y.wrapping_add(trace.dy), ld);
        }
        if s1 == s2 {
            return true; // line isn't crossed
        }
        // hit the line
        let dl = self.make_divline(ld);
        let frac = intercept_vector(&trace, &dl);
        if frac < 0 {
            return true; // behind source
        }
        // try to early out the check
        if self.mv.earlyout && frac < FRACUNIT && self.level.lines[ld].backsector.is_none() {
            return false; // stop checking
        }
        let ic = Intercept { frac, d: InterceptKind::Line(ld) };
        let n = self.mv.intercepts.len();
        self.mv.intercepts.push(ic);
        self.intercepts_overrun(n, ic);
        true // continue
    }

    /// `PIT_AddThingIntercepts`.
    fn pit_add_thing_intercepts(&mut self, thing: usize) -> bool {
        let trace = self.mv.trace;
        let (tx, ty, r) = {
            let t = self.mo(thing);
            (t.x, t.y, t.radius)
        };
        let tracepositive = (trace.dx ^ trace.dy) > 0;
        // check a corner to corner crossection for hit
        let (x1, y1, x2, y2) = if tracepositive {
            (tx.wrapping_sub(r), ty.wrapping_add(r), tx.wrapping_add(r), ty.wrapping_sub(r))
        } else {
            (tx.wrapping_sub(r), ty.wrapping_sub(r), tx.wrapping_add(r), ty.wrapping_add(r))
        };
        let s1 = point_on_divline_side(x1, y1, &trace);
        let s2 = point_on_divline_side(x2, y2, &trace);
        if s1 == s2 {
            return true; // line isn't crossed
        }
        let dl = DivLine { x: x1, y: y1, dx: x2.wrapping_sub(x1), dy: y2.wrapping_sub(y1) };
        let frac = intercept_vector(&trace, &dl);
        if frac < 0 {
            return true; // behind source
        }
        let ic = Intercept { frac, d: InterceptKind::Thing(thing) };
        let n = self.mv.intercepts.len();
        self.mv.intercepts.push(ic);
        self.intercepts_overrun(n, ic);
        true // keep going
    }

    /// `P_TraverseIntercepts`: true if the traverser returned true for
    /// every intercept up to `maxfrac`.
    pub fn traverse_intercepts(&mut self, func: TravFn, maxfrac: Fixed) -> bool {
        let count = self.mv.intercepts.len();
        let mut in_ = 0usize;
        for _ in 0..count {
            let mut dist = i32::MAX;
            for (i, scan) in self.mv.intercepts.iter().enumerate() {
                if scan.frac < dist {
                    dist = scan.frac;
                    in_ = i;
                }
            }
            if dist > maxfrac {
                return true; // checked everything in range
            }
            let ic = self.mv.intercepts[in_];
            if !func(self, &ic) {
                return false; // don't bother going farther
            }
            self.mv.intercepts[in_].frac = i32::MAX;
        }
        true // everything was traversed
    }

    /// `P_PathTraverse`: traces a line from (x1, y1) to (x2, y2), calling
    /// the traverser for each intercept.
    pub fn path_traverse(&mut self, mut x1: Fixed, mut y1: Fixed, mut x2: Fixed, mut y2: Fixed, flags: i32, trav: TravFn) -> bool {
        self.mv.earlyout = flags & PT_EARLYOUT != 0;
        self.validcount = self.validcount.wrapping_add(1);
        self.mv.intercepts.clear();
        let (orgx, orgy) = (self.level.bmaporgx, self.level.bmaporgy);
        if x1.wrapping_sub(orgx) & (MAPBLOCKSIZE - 1) == 0 {
            x1 = x1.wrapping_add(FRACUNIT); // don't side exactly on a line
        }
        if y1.wrapping_sub(orgy) & (MAPBLOCKSIZE - 1) == 0 {
            y1 = y1.wrapping_add(FRACUNIT); // don't side exactly on a line
        }
        self.mv.trace = DivLine { x: x1, y: y1, dx: x2.wrapping_sub(x1), dy: y2.wrapping_sub(y1) };
        x1 = x1.wrapping_sub(orgx);
        y1 = y1.wrapping_sub(orgy);
        let xt1 = x1 >> MAPBLOCKSHIFT;
        let yt1 = y1 >> MAPBLOCKSHIFT;
        x2 = x2.wrapping_sub(orgx);
        y2 = y2.wrapping_sub(orgy);
        let xt2 = x2 >> MAPBLOCKSHIFT;
        let yt2 = y2 >> MAPBLOCKSHIFT;
        let (mapxstep, mut partial, ystep);
        if xt2 > xt1 {
            mapxstep = 1;
            partial = FRACUNIT - ((x1 >> MAPBTOFRAC) & (FRACUNIT - 1));
            ystep = fixed_div(y2.wrapping_sub(y1), x2.wrapping_sub(x1).wrapping_abs());
        } else if xt2 < xt1 {
            mapxstep = -1;
            partial = (x1 >> MAPBTOFRAC) & (FRACUNIT - 1);
            ystep = fixed_div(y2.wrapping_sub(y1), x2.wrapping_sub(x1).wrapping_abs());
        } else {
            mapxstep = 0;
            partial = FRACUNIT;
            ystep = 256 * FRACUNIT;
        }
        let mut yintercept = (y1 >> MAPBTOFRAC).wrapping_add(fixed_mul(partial, ystep));
        let (mapystep, xstep);
        if yt2 > yt1 {
            mapystep = 1;
            partial = FRACUNIT - ((y1 >> MAPBTOFRAC) & (FRACUNIT - 1));
            xstep = fixed_div(x2.wrapping_sub(x1), y2.wrapping_sub(y1).wrapping_abs());
        } else if yt2 < yt1 {
            mapystep = -1;
            partial = (y1 >> MAPBTOFRAC) & (FRACUNIT - 1);
            xstep = fixed_div(x2.wrapping_sub(x1), y2.wrapping_sub(y1).wrapping_abs());
        } else {
            mapystep = 0;
            partial = FRACUNIT;
            xstep = 256 * FRACUNIT;
        }
        let mut xintercept = (x1 >> MAPBTOFRAC).wrapping_add(fixed_mul(partial, xstep));
        // Step through map blocks.
        // Count is present to prevent a round off error
        // from skipping the break.
        let mut mapx = xt1;
        let mut mapy = yt1;
        for _ in 0..64 {
            if flags & PT_ADDLINES != 0 && !self.block_lines_iterator(mapx, mapy, World::pit_add_line_intercepts) {
                return false; // early out
            }
            if flags & PT_ADDTHINGS != 0 && !self.block_things_iterator(mapx, mapy, World::pit_add_thing_intercepts) {
                return false; // early out
            }
            if mapx == xt2 && mapy == yt2 {
                break;
            }
            if (yintercept >> FRACBITS) == mapy {
                yintercept = yintercept.wrapping_add(ystep);
                mapx = mapx.wrapping_add(mapxstep);
            } else if (xintercept >> FRACBITS) == mapx {
                xintercept = xintercept.wrapping_add(xstep);
                mapy = mapy.wrapping_add(mapystep);
            }
        }
        // go through the sorted list
        self.traverse_intercepts(trav, FRACUNIT)
    }

    // ------------------------------------------------------------ teleport move

    /// `PIT_StompThing`.
    fn pit_stomp_thing(&mut self, thing: usize) -> bool {
        let t = self.mo(thing);
        if t.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        let tm = self.mv.tmthing;
        let blockdist = t.radius.wrapping_add(self.mo(tm).radius);
        if t.x.wrapping_sub(self.mv.tmx).wrapping_abs() >= blockdist
            || t.y.wrapping_sub(self.mv.tmy).wrapping_abs() >= blockdist
        {
            // didn't hit it
            return true;
        }
        // don't clip against self
        if thing == tm {
            return true;
        }
        // monsters don't stomp things except on boss level
        if self.mo(tm).player.is_none() && self.gamemap != 30 {
            return false;
        }
        self.damage_mobj(thing, Some(tm), Some(tm), 10000);
        true
    }

    /// Sets up `tmthing`, `tmbbox`, `tmfloorz` ... for a check at (x, y),
    /// as `P_TeleportMove` and `P_CheckPosition` both start.
    fn set_tm(&mut self, thing: usize, x: Fixed, y: Fixed) {
        let (flags, radius) = {
            let m = self.mo(thing);
            (m.flags, m.radius)
        };
        self.mv.tmthing = thing;
        self.mv.tmflags = flags;
        self.mv.tmx = x;
        self.mv.tmy = y;
        self.mv.tmbbox[BOXTOP] = y.wrapping_add(radius);
        self.mv.tmbbox[BOXBOTTOM] = y.wrapping_sub(radius);
        self.mv.tmbbox[BOXRIGHT] = x.wrapping_add(radius);
        self.mv.tmbbox[BOXLEFT] = x.wrapping_sub(radius);
        let newsubsec = self.level.point_in_subsector(x, y);
        self.mv.ceilingline = None;
        // The base floor / ceiling is from the subsector
        // that contains the point.
        // Any contacted lines the step closer together
        // will adjust them.
        let sec = &self.level.sectors[self.level.subsectors[newsubsec].sector];
        self.mv.tmfloorz = sec.floorheight;
        self.mv.tmdropoffz = sec.floorheight;
        self.mv.tmceilingz = sec.ceilingheight;
        self.validcount = self.validcount.wrapping_add(1);
        self.mv.spechit.clear();
    }

    /// The block range of `tmbbox`, widened by `widen` (MAXRADIUS for
    /// things).
    fn tm_blocks(&self, widen: Fixed) -> (i32, i32, i32, i32) {
        let b = &self.mv.tmbbox;
        let (ox, oy) = (self.level.bmaporgx, self.level.bmaporgy);
        let xl = b[BOXLEFT].wrapping_sub(ox).wrapping_sub(widen) >> MAPBLOCKSHIFT;
        let xh = b[BOXRIGHT].wrapping_sub(ox).wrapping_add(widen) >> MAPBLOCKSHIFT;
        let yl = b[BOXBOTTOM].wrapping_sub(oy).wrapping_sub(widen) >> MAPBLOCKSHIFT;
        let yh = b[BOXTOP].wrapping_sub(oy).wrapping_add(widen) >> MAPBLOCKSHIFT;
        (xl, xh, yl, yh)
    }

    /// `P_TeleportMove`.
    pub fn teleport_move(&mut self, thing: usize, x: Fixed, y: Fixed) -> bool {
        // kill anything occupying the position
        self.set_tm(thing, x, y);
        // stomp on any things contacted
        let (xl, xh, yl, yh) = self.tm_blocks(MAXRADIUS);
        for bx in xl..=xh {
            for by in yl..=yh {
                if !self.block_things_iterator(bx, by, World::pit_stomp_thing) {
                    return false;
                }
            }
        }
        // the move is ok,
        // so link the thing into its new position
        self.unset_thing_position(thing);
        let (fz, cz) = (self.mv.tmfloorz, self.mv.tmceilingz);
        let m = self.mo_mut(thing);
        m.floorz = fz;
        m.ceilingz = cz;
        m.x = x;
        m.y = y;
        self.set_thing_position(thing);
        true
    }

    // ------------------------------------------------------------ movement clipping

    /// `SpechitOverrun`: emulates vanilla's writes past `spechit[8]`.
    fn spechit_overrun(&mut self, ld: usize) {
        // Calculate address used in doom2.exe
        let addr = DEFAULT_SPECHIT_MAGIC.wrapping_add((ld as u32).wrapping_mul(0x3E)) as i32;
        let n = self.mv.spechit.len();
        match n {
            9..=12 => self.mv.tmbbox[n - 9] = addr,
            13 => self.mv.crushchange = addr,
            14 => self.mv.nofit = addr,
            _ => {} // unable to emulate
        }
    }

    /// `PIT_CheckLine`: adjusts `tmfloorz` and `tmceilingz` as lines are
    /// contacted.
    fn pit_check_line(&mut self, ld: usize) -> bool {
        let tmbbox = self.mv.tmbbox;
        {
            let l = &self.level.lines[ld];
            if tmbbox[BOXRIGHT] <= l.bbox[BOXLEFT]
                || tmbbox[BOXLEFT] >= l.bbox[BOXRIGHT]
                || tmbbox[BOXTOP] <= l.bbox[BOXBOTTOM]
                || tmbbox[BOXBOTTOM] >= l.bbox[BOXTOP]
            {
                return true;
            }
        }
        if self.box_on_line_side(&tmbbox, ld) != -1 {
            return true;
        }
        // A line has been hit
        //
        // The moving thing's destination position will cross
        // the given line.
        // If this should not be allowed, return false.
        // If the line is special, keep track of it
        // to process later if the move is proven ok.
        // NOTE: specials are NOT sorted by order,
        // so two special lines that are only 8 pixels apart
        // could be crossed in either order.
        let (backsector, lflags, special) = {
            let l = &self.level.lines[ld];
            (l.backsector, l.flags, l.special)
        };
        if backsector.is_none() {
            return false; // one sided line
        }
        let tm = self.mo(self.mv.tmthing);
        if tm.flags & info::MF_MISSILE == 0 {
            if lflags & ML_BLOCKING != 0 {
                return false; // explicitly blocking everything
            }
            if tm.player.is_none() && lflags & ML_BLOCKMONSTERS != 0 {
                return false; // block monsters only
            }
        }
        // set openrange, opentop, openbottom
        self.line_opening(ld);
        // adjust floor / ceiling heights
        if self.mv.opentop < self.mv.tmceilingz {
            self.mv.tmceilingz = self.mv.opentop;
            self.mv.ceilingline = Some(ld);
        }
        if self.mv.openbottom > self.mv.tmfloorz {
            self.mv.tmfloorz = self.mv.openbottom;
        }
        if self.mv.lowfloor < self.mv.tmdropoffz {
            self.mv.tmdropoffz = self.mv.lowfloor;
        }
        // if contacted a special line, add it to the list
        if special != 0 {
            self.mv.spechit.push(ld);
            // fraggle: spechits overrun emulation code from prboom-plus
            if self.mv.spechit.len() > MAXSPECIALCROSS_ORIGINAL {
                self.spechit_overrun(ld);
            }
        }
        true
    }

    /// `PIT_CheckThing`.
    fn pit_check_thing(&mut self, thing: usize) -> bool {
        let th = self.mo(thing).clone();
        if th.flags & (info::MF_SOLID | info::MF_SPECIAL | info::MF_SHOOTABLE) == 0 {
            return true;
        }
        let tmi = self.mv.tmthing;
        let tm = self.mo(tmi).clone();
        let blockdist = th.radius.wrapping_add(tm.radius);
        if th.x.wrapping_sub(self.mv.tmx).wrapping_abs() >= blockdist
            || th.y.wrapping_sub(self.mv.tmy).wrapping_abs() >= blockdist
        {
            // didn't hit it
            return true;
        }
        // don't clip against self
        if thing == tmi {
            return true;
        }
        // check for skulls slamming into things
        if tm.flags & info::MF_SKULLFLY != 0 {
            let damage = ((self.rnd.p_random() % 8) + 1) * self.mobjinfo[tm.type_ as usize].damage;
            self.damage_mobj(thing, Some(tmi), Some(tmi), damage);
            {
                let m = self.mo_mut(tmi);
                m.flags &= !info::MF_SKULLFLY;
                m.momx = 0;
                m.momy = 0;
                m.momz = 0;
            }
            let ss = self.mobjinfo[self.mo(tmi).type_ as usize].spawnstate;
            self.set_mobj_state(tmi, ss);
            return false; // stop moving
        }
        // missiles can hit other things
        if tm.flags & info::MF_MISSILE != 0 {
            // see if it went over / under
            if tm.z > th.z.wrapping_add(th.height) {
                return true; // overhead
            }
            if tm.z.wrapping_add(tm.height) < th.z {
                return true; // underneath
            }
            if let Some(tgt) = tm.target {
                let tt = self.mo(tgt).type_;
                if tt == th.type_
                    || (tt == info::MT_KNIGHT && th.type_ == info::MT_BRUISER)
                    || (tt == info::MT_BRUISER && th.type_ == info::MT_KNIGHT)
                {
                    // Don't hit same species as originator.
                    if thing == tgt {
                        return true;
                    }
                    // deh_species_infighting is 0.
                    if th.type_ != info::MT_PLAYER {
                        // Explode, but do no damage.
                        // Let players missile other players.
                        return false;
                    }
                }
            }
            if th.flags & info::MF_SHOOTABLE == 0 {
                // didn't do any damage
                return th.flags & info::MF_SOLID == 0;
            }
            // damage / explode
            let damage = ((self.rnd.p_random() % 8) + 1) * self.mobjinfo[tm.type_ as usize].damage;
            self.damage_mobj(thing, Some(tmi), tm.target, damage);
            // don't traverse any more
            return false;
        }
        // check for special pickup
        if th.flags & info::MF_SPECIAL != 0 {
            let solid = th.flags & info::MF_SOLID != 0;
            if self.mv.tmflags & info::MF_PICKUP != 0 {
                // can remove thing
                self.touch_special_thing(thing, tmi);
            }
            return !solid;
        }
        th.flags & info::MF_SOLID == 0
    }

    /// `P_CheckPosition`: purely informative, except that things are
    /// picked up. Sets `tmfloorz`, `tmceilingz`, `tmdropoffz` and the
    /// special lines contacted.
    pub fn check_position(&mut self, thing: usize, x: Fixed, y: Fixed) -> bool {
        self.set_tm(thing, x, y);
        if self.mv.tmflags & info::MF_NOCLIP != 0 {
            return true;
        }
        // Check things first, possibly picking things up.
        // The bounding box is extended by MAXRADIUS
        // because mobj_ts are grouped into mapblocks
        // based on their origin point, and can overlap
        // into adjacent blocks by up to MAXRADIUS units.
        let (xl, xh, yl, yh) = self.tm_blocks(MAXRADIUS);
        for bx in xl..=xh {
            for by in yl..=yh {
                if !self.block_things_iterator(bx, by, World::pit_check_thing) {
                    return false;
                }
            }
        }
        // check lines
        let (xl, xh, yl, yh) = self.tm_blocks(0);
        for bx in xl..=xh {
            for by in yl..=yh {
                if !self.block_lines_iterator(bx, by, World::pit_check_line) {
                    return false;
                }
            }
        }
        true
    }

    /// `P_TryMove`: attempt to move to a new position, crossing special
    /// lines unless MF_TELEPORT is set.
    pub fn try_move(&mut self, thing: usize, x: Fixed, y: Fixed) -> bool {
        self.mv.floatok = false;
        if !self.check_position(thing, x, y) {
            return false; // solid wall or thing
        }
        let m = self.mo(thing);
        let (flags, height, z) = (m.flags, m.height, m.z);
        if flags & info::MF_NOCLIP == 0 {
            let (fz, cz, dz) = (self.mv.tmfloorz, self.mv.tmceilingz, self.mv.tmdropoffz);
            if cz.wrapping_sub(fz) < height {
                return false; // doesn't fit
            }
            self.mv.floatok = true;
            if flags & info::MF_TELEPORT == 0 && cz.wrapping_sub(z) < height {
                return false; // mobj must lower itself to fit
            }
            if flags & info::MF_TELEPORT == 0 && fz.wrapping_sub(z) > 24 * FRACUNIT {
                return false; // too big a step up
            }
            if flags & (info::MF_DROPOFF | info::MF_FLOAT) == 0 && fz.wrapping_sub(dz) > 24 * FRACUNIT {
                return false; // don't stand over a dropoff
            }
        }
        // the move is ok,
        // so link the thing into its new position
        self.unset_thing_position(thing);
        let (oldx, oldy) = (self.mo(thing).x, self.mo(thing).y);
        let (fz, cz) = (self.mv.tmfloorz, self.mv.tmceilingz);
        {
            let m = self.mo_mut(thing);
            m.floorz = fz;
            m.ceilingz = cz;
            m.x = x;
            m.y = y;
        }
        self.set_thing_position(thing);
        // if any special lines were hit, do the effect
        if self.mo(thing).flags & (info::MF_TELEPORT | info::MF_NOCLIP) == 0 {
            while let Some(ld) = self.mv.spechit.pop() {
                // see if the line was crossed
                let (tx, ty) = (self.mo(thing).x, self.mo(thing).y);
                let side = self.point_on_line_side(tx, ty, ld);
                let oldside = self.point_on_line_side(oldx, oldy, ld);
                if side != oldside && self.level.lines[ld].special != 0 {
                    self.cross_special_line(ld, oldside, thing);
                }
            }
        }
        true
    }

    /// `P_ThingHeightClip`: adjusts floorz, ceilingz and possibly z after
    /// a sector changed height. False if the thing doesn't fit.
    pub fn thing_height_clip(&mut self, thing: usize) -> bool {
        let (x, y) = (self.mo(thing).x, self.mo(thing).y);
        let onfloor = self.mo(thing).z == self.mo(thing).floorz;
        self.check_position(thing, x, y);
        // what about stranding a monster partially off an edge?
        let (fz, cz) = (self.mv.tmfloorz, self.mv.tmceilingz);
        let m = self.mo_mut(thing);
        m.floorz = fz;
        m.ceilingz = cz;
        if onfloor {
            // walking monsters rise and fall with the floor
            m.z = m.floorz;
        } else {
            // don't adjust a floating monster unless forced to
            if m.z.wrapping_add(m.height) > m.ceilingz {
                m.z = m.ceilingz.wrapping_sub(m.height);
            }
        }
        m.ceilingz.wrapping_sub(m.floorz) >= m.height
    }

    // ------------------------------------------------------------ slide move

    /// `P_HitSlideLine`: adjusts the xmove / ymove so that the next move
    /// will slide along the wall.
    fn hit_slide_line(&mut self, ld: usize) {
        let slopetype = self.level.lines[ld].slopetype;
        if slopetype == SlopeType::Horizontal {
            self.mv.tmymove = 0;
            return;
        }
        if slopetype == SlopeType::Vertical {
            self.mv.tmxmove = 0;
            return;
        }
        let sm = self.mo(self.mv.slidemo);
        let side = self.point_on_line_side(sm.x, sm.y, ld);
        let (dx, dy) = (self.level.lines[ld].dx, self.level.lines[ld].dy);
        let mut lineangle = point_to_angle2(0, 0, dx, dy);
        if side == 1 {
            lineangle = lineangle.wrapping_add(ANG180);
        }
        let moveangle = point_to_angle2(0, 0, self.mv.tmxmove, self.mv.tmymove);
        let mut deltaangle = moveangle.wrapping_sub(lineangle);
        if deltaangle > ANG180 {
            deltaangle = deltaangle.wrapping_add(ANG180);
        }
        let lineangle = (lineangle >> ANGLETOFINESHIFT) as usize;
        let deltaangle = (deltaangle >> ANGLETOFINESHIFT) as usize;
        let movelen = aprox_distance(self.mv.tmxmove, self.mv.tmymove);
        let newlen = fixed_mul(movelen, finecosine(deltaangle));
        self.mv.tmxmove = fixed_mul(newlen, finecosine(lineangle));
        self.mv.tmymove = fixed_mul(newlen, finesine(lineangle));
    }

    /// `PTR_SlideTraverse`.
    fn ptr_slide_traverse(&mut self, in_: &Intercept) -> bool {
        let InterceptKind::Line(li) = in_.d else {
            self.missing("PTR_SlideTraverse: not a line?");
            return false;
        };
        let sm = self.mo(self.mv.slidemo).clone();
        let blocking = if self.level.lines[li].flags & ML_TWOSIDED == 0 {
            if self.point_on_line_side(sm.x, sm.y, li) != 0 {
                // don't hit the back side
                return true;
            }
            true
        } else {
            // set openrange, opentop, openbottom
            self.line_opening(li);
            self.mv.openrange < sm.height // doesn't fit
                || self.mv.opentop.wrapping_sub(sm.z) < sm.height // mobj is too high
                || self.mv.openbottom.wrapping_sub(sm.z) > 24 * FRACUNIT // too big a step up
        };
        if !blocking {
            // this line doesn't block movement
            return true;
        }
        // the line does block movement,
        // see if it is closer than best so far
        if in_.frac < self.mv.bestslidefrac {
            self.mv.secondslidefrac = self.mv.bestslidefrac;
            self.mv.secondslideline = self.mv.bestslideline;
            self.mv.bestslidefrac = in_.frac;
            self.mv.bestslideline = Some(li);
        }
        false // stop
    }

    /// `P_SlideMove`: the momx / momy move is bad, so try to slide along a
    /// wall.
    pub fn slide_move(&mut self, mo: usize) {
        self.mv.slidemo = mo;
        let mut hitcount = 0;
        'retry: loop {
            hitcount += 1;
            if hitcount == 3 {
                self.stairstep(mo); // don't loop forever
                return;
            }
            // trace along the three leading corners
            let m = self.mo(mo).clone();
            let (leadx, trailx) = if m.momx > 0 {
                (m.x.wrapping_add(m.radius), m.x.wrapping_sub(m.radius))
            } else {
                (m.x.wrapping_sub(m.radius), m.x.wrapping_add(m.radius))
            };
            let (leady, traily) = if m.momy > 0 {
                (m.y.wrapping_add(m.radius), m.y.wrapping_sub(m.radius))
            } else {
                (m.y.wrapping_sub(m.radius), m.y.wrapping_add(m.radius))
            };
            self.mv.bestslidefrac = FRACUNIT + 1;
            let f = World::ptr_slide_traverse as TravFn;
            self.path_traverse(leadx, leady, leadx.wrapping_add(m.momx), leady.wrapping_add(m.momy), PT_ADDLINES, f);
            self.path_traverse(trailx, leady, trailx.wrapping_add(m.momx), leady.wrapping_add(m.momy), PT_ADDLINES, f);
            self.path_traverse(leadx, traily, leadx.wrapping_add(m.momx), traily.wrapping_add(m.momy), PT_ADDLINES, f);
            // move up to the wall
            if self.mv.bestslidefrac == FRACUNIT + 1 {
                // the move most have hit the middle, so stairstep
                self.stairstep(mo);
                return;
            }
            // fudge a bit to make sure it doesn't hit
            self.mv.bestslidefrac = self.mv.bestslidefrac.wrapping_sub(0x800);
            if self.mv.bestslidefrac > 0 {
                let m = self.mo(mo);
                let newx = fixed_mul(m.momx, self.mv.bestslidefrac);
                let newy = fixed_mul(m.momy, self.mv.bestslidefrac);
                let (tx, ty) = (m.x.wrapping_add(newx), m.y.wrapping_add(newy));
                if !self.try_move(mo, tx, ty) {
                    self.stairstep(mo);
                    return;
                }
            }
            // Now continue along the wall.
            // First calculate remainder.
            self.mv.bestslidefrac = FRACUNIT.wrapping_sub(self.mv.bestslidefrac.wrapping_add(0x800));
            if self.mv.bestslidefrac > FRACUNIT {
                self.mv.bestslidefrac = FRACUNIT;
            }
            if self.mv.bestslidefrac <= 0 {
                return;
            }
            let (momx, momy) = (self.mo(mo).momx, self.mo(mo).momy);
            self.mv.tmxmove = fixed_mul(momx, self.mv.bestslidefrac);
            self.mv.tmymove = fixed_mul(momy, self.mv.bestslidefrac);
            match self.mv.bestslideline {
                Some(l) => self.hit_slide_line(l), // clip the moves
                None => self.missing("P_SlideMove: no slide line"),
            }
            let (tmx, tmy) = (self.mv.tmxmove, self.mv.tmymove);
            {
                let m = self.mo_mut(mo);
                m.momx = tmx;
                m.momy = tmy;
            }
            let m = self.mo(mo);
            let (tx, ty) = (m.x.wrapping_add(tmx), m.y.wrapping_add(tmy));
            if !self.try_move(mo, tx, ty) {
                continue 'retry;
            }
            return;
        }
    }

    /// The `stairstep:` label of `P_SlideMove`.
    fn stairstep(&mut self, mo: usize) {
        let m = self.mo(mo);
        let (x, y) = (m.x, m.y.wrapping_add(m.momy));
        if !self.try_move(mo, x, y) {
            let m = self.mo(mo);
            let (x, y) = (m.x.wrapping_add(m.momx), m.y);
            self.try_move(mo, x, y);
        }
    }

    // ------------------------------------------------------------ line attacks

    /// `PTR_AimTraverse`: sets `linetarget` and `aimslope` when a target is
    /// aimed at.
    fn ptr_aim_traverse(&mut self, in_: &Intercept) -> bool {
        match in_.d {
            InterceptKind::Line(li) => {
                if self.level.lines[li].flags & ML_TWOSIDED == 0 {
                    return false; // stop
                }
                // Crosses a two sided line.
                // A two sided line will restrict
                // the possible target ranges.
                self.line_opening(li);
                if self.mv.openbottom >= self.mv.opentop {
                    return false; // stop
                }
                let dist = fixed_mul(self.mv.attackrange, in_.frac);
                let (fs, bs) = (self.level.lines[li].frontsector, self.level.lines[li].backsector);
                let fsec = fs.map(|s| &self.level.sectors[s]);
                let bsec = bs.map(|s| &self.level.sectors[s]);
                let floor_differs = match (fsec, bsec) {
                    (Some(f), Some(b)) => f.floorheight != b.floorheight,
                    _ => true,
                };
                let ceil_differs = match (fsec, bsec) {
                    (Some(f), Some(b)) => f.ceilingheight != b.ceilingheight,
                    _ => true,
                };
                if floor_differs {
                    let slope = fixed_div(self.mv.openbottom.wrapping_sub(self.mv.shootz), dist);
                    if slope > self.mv.bottomslope {
                        self.mv.bottomslope = slope;
                    }
                }
                if ceil_differs {
                    let slope = fixed_div(self.mv.opentop.wrapping_sub(self.mv.shootz), dist);
                    if slope < self.mv.topslope {
                        self.mv.topslope = slope;
                    }
                }
                if self.mv.topslope <= self.mv.bottomslope {
                    return false; // stop
                }
                true // shot continues
            }
            InterceptKind::Thing(th) => {
                // shoot a thing
                if th == self.mv.shootthing {
                    return true; // can't shoot self
                }
                let t = self.mo(th);
                if t.flags & info::MF_SHOOTABLE == 0 {
                    return true; // corpse or something
                }
                // check angles to see if the thing can be aimed at
                let dist = fixed_mul(self.mv.attackrange, in_.frac);
                let mut thingtopslope = fixed_div(t.z.wrapping_add(t.height).wrapping_sub(self.mv.shootz), dist);
                if thingtopslope < self.mv.bottomslope {
                    return true; // shot over the thing
                }
                let mut thingbottomslope = fixed_div(t.z.wrapping_sub(self.mv.shootz), dist);
                if thingbottomslope > self.mv.topslope {
                    return true; // shot under the thing
                }
                // this thing can be hit!
                if thingtopslope > self.mv.topslope {
                    thingtopslope = self.mv.topslope;
                }
                if thingbottomslope < self.mv.bottomslope {
                    thingbottomslope = self.mv.bottomslope;
                }
                self.mv.aimslope = thingtopslope.wrapping_add(thingbottomslope) / 2;
                self.mv.linetarget = Some(th);
                false // don't go any farther
            }
        }
    }

    /// `PTR_ShootTraverse`.
    fn ptr_shoot_traverse(&mut self, in_: &Intercept) -> bool {
        match in_.d {
            InterceptKind::Line(li) => {
                if self.level.lines[li].special != 0 {
                    let st = self.mv.shootthing;
                    self.shoot_special_line(st, li);
                }
                let mut hit = self.level.lines[li].flags & ML_TWOSIDED == 0;
                if !hit {
                    // crosses a two sided line
                    self.line_opening(li);
                    let dist = fixed_mul(self.mv.attackrange, in_.frac);
                    let (fs, bs) = (self.level.lines[li].frontsector, self.level.lines[li].backsector);
                    let (floor_differs, ceil_differs) = match (fs, bs) {
                        (Some(f), Some(b)) => {
                            let (f, b) = (&self.level.sectors[f], &self.level.sectors[b]);
                            (f.floorheight != b.floorheight, f.ceilingheight != b.ceilingheight)
                        }
                        // e6y: emulation of missed back side on two-sided lines.
                        _ => (true, true),
                    };
                    if floor_differs {
                        let slope = fixed_div(self.mv.openbottom.wrapping_sub(self.mv.shootz), dist);
                        if slope > self.mv.aimslope {
                            hit = true;
                        }
                    }
                    if !hit && ceil_differs {
                        let slope = fixed_div(self.mv.opentop.wrapping_sub(self.mv.shootz), dist);
                        if slope < self.mv.aimslope {
                            hit = true;
                        }
                    }
                    if !hit {
                        // shot continues
                        return true;
                    }
                }
                // hit line
                // position a bit closer
                let frac = in_.frac.wrapping_sub(fixed_div(4 * FRACUNIT, self.mv.attackrange));
                let t = self.mv.trace;
                let x = t.x.wrapping_add(fixed_mul(t.dx, frac));
                let y = t.y.wrapping_add(fixed_mul(t.dy, frac));
                let z = self
                    .mv
                    .shootz
                    .wrapping_add(fixed_mul(self.mv.aimslope, fixed_mul(frac, self.mv.attackrange)));
                if let Some(fs) = self.level.lines[li].frontsector {
                    let front = &self.level.sectors[fs];
                    if i32::from(front.ceilingpic) == self.skyflatnum {
                        // don't shoot the sky!
                        if z > front.ceilingheight {
                            return false;
                        }
                        // it's a sky hack wall
                        if let Some(bs) = self.level.lines[li].backsector {
                            if i32::from(self.level.sectors[bs].ceilingpic) == self.skyflatnum {
                                return false;
                            }
                        }
                    }
                }
                // Spawn bullet puffs.
                self.spawn_puff(x, y, z);
                // don't go any farther
                false
            }
            InterceptKind::Thing(th) => {
                // shoot a thing
                if th == self.mv.shootthing {
                    return true; // can't shoot self
                }
                let t = self.mo(th).clone();
                if t.flags & info::MF_SHOOTABLE == 0 {
                    return true; // corpse or something
                }
                // check angles to see if the thing can be aimed at
                let dist = fixed_mul(self.mv.attackrange, in_.frac);
                let thingtopslope = fixed_div(t.z.wrapping_add(t.height).wrapping_sub(self.mv.shootz), dist);
                if thingtopslope < self.mv.aimslope {
                    return true; // shot over the thing
                }
                let thingbottomslope = fixed_div(t.z.wrapping_sub(self.mv.shootz), dist);
                if thingbottomslope > self.mv.aimslope {
                    return true; // shot under the thing
                }
                // hit thing
                // position a bit closer
                let frac = in_.frac.wrapping_sub(fixed_div(10 * FRACUNIT, self.mv.attackrange));
                let tr = self.mv.trace;
                let x = tr.x.wrapping_add(fixed_mul(tr.dx, frac));
                let y = tr.y.wrapping_add(fixed_mul(tr.dy, frac));
                let z = self
                    .mv
                    .shootz
                    .wrapping_add(fixed_mul(self.mv.aimslope, fixed_mul(frac, self.mv.attackrange)));
                // Spawn bullet puffs or blod spots,
                // depending on target type.
                if t.flags & info::MF_NOBLOOD != 0 {
                    self.spawn_puff(x, y, z);
                } else {
                    let d = self.mv.la_damage;
                    self.spawn_blood(x, y, z, d);
                }
                if self.mv.la_damage != 0 {
                    let (st, d) = (self.mv.shootthing, self.mv.la_damage);
                    self.damage_mobj(th, Some(st), Some(st), d);
                }
                // don't go any farther
                false
            }
        }
    }

    /// `P_AimLineAttack`: returns the slope; sets `mv.linetarget`.
    pub fn aim_line_attack(&mut self, t1: usize, angle: u32, distance: Fixed) -> Fixed {
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        self.mv.shootthing = t1;
        let m = self.mo(t1).clone();
        let x2 = m.x.wrapping_add((distance >> FRACBITS).wrapping_mul(finecosine(a)));
        let y2 = m.y.wrapping_add((distance >> FRACBITS).wrapping_mul(finesine(a)));
        self.mv.shootz = m.z.wrapping_add(m.height >> 1).wrapping_add(8 * FRACUNIT);
        // can't shoot outside view angles
        self.mv.topslope = 100 * FRACUNIT / 160;
        self.mv.bottomslope = -100 * FRACUNIT / 160;
        self.mv.attackrange = distance;
        self.mv.linetarget = None;
        self.path_traverse(m.x, m.y, x2, y2, PT_ADDLINES | PT_ADDTHINGS, World::ptr_aim_traverse);
        if self.mv.linetarget.is_some() {
            self.mv.aimslope
        } else {
            0
        }
    }

    /// `P_LineAttack`. If damage == 0, it is just a test trace that will
    /// leave linetarget set.
    pub fn line_attack(&mut self, t1: usize, angle: u32, distance: Fixed, slope: Fixed, damage: i32) {
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        self.mv.shootthing = t1;
        self.mv.la_damage = damage;
        let m = self.mo(t1).clone();
        let x2 = m.x.wrapping_add((distance >> FRACBITS).wrapping_mul(finecosine(a)));
        let y2 = m.y.wrapping_add((distance >> FRACBITS).wrapping_mul(finesine(a)));
        self.mv.shootz = m.z.wrapping_add(m.height >> 1).wrapping_add(8 * FRACUNIT);
        self.mv.attackrange = distance;
        self.mv.aimslope = slope;
        self.path_traverse(m.x, m.y, x2, y2, PT_ADDLINES | PT_ADDTHINGS, World::ptr_shoot_traverse);
    }

    // ------------------------------------------------------------ use lines

    /// `PTR_UseTraverse`.
    fn ptr_use_traverse(&mut self, in_: &Intercept) -> bool {
        let InterceptKind::Line(li) = in_.d else {
            // only lines are added
            return true;
        };
        let ut = self.mv.usething;
        if self.level.lines[li].special == 0 {
            self.line_opening(li);
            if self.mv.openrange <= 0 {
                self.start_sound(SoundOrigin::Mobj(ut), sounds::SFX_NOWAY);
                // can't use through a wall
                return false;
            }
            // not a special line, but keep checking
            return true;
        }
        let (x, y) = (self.mo(ut).x, self.mo(ut).y);
        let side = i32::from(self.point_on_line_side(x, y, li) == 1);
        self.use_special_line(ut, li, side);
        // can't use for than one special line in a row
        false
    }

    /// `P_UseLines`: looks for special lines in front of the player to
    /// activate.
    pub fn use_lines(&mut self, pn: usize) {
        let Some(mo) = self.players[pn].mo else { return };
        self.mv.usething = mo;
        let m = self.mo(mo);
        let angle = (m.angle >> ANGLETOFINESHIFT) as usize;
        let (x1, y1) = (m.x, m.y);
        let x2 = x1.wrapping_add((USERANGE >> FRACBITS).wrapping_mul(finecosine(angle)));
        let y2 = y1.wrapping_add((USERANGE >> FRACBITS).wrapping_mul(finesine(angle)));
        self.path_traverse(x1, y1, x2, y2, PT_ADDLINES, World::ptr_use_traverse);
    }

    // ------------------------------------------------------------ radius attack

    /// `PIT_RadiusAttack`: "bombsource" is the creature that caused the
    /// explosion at "bombspot".
    fn pit_radius_attack(&mut self, thing: usize) -> bool {
        let t = self.mo(thing).clone();
        if t.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        // Boss spider and cyborg
        // take no damage from concussion.
        if t.type_ == info::MT_CYBORG || t.type_ == info::MT_SPIDER {
            return true;
        }
        let spot = self.mv.bombspot;
        let (sx, sy) = (self.mo(spot).x, self.mo(spot).y);
        let dx = t.x.wrapping_sub(sx).wrapping_abs();
        let dy = t.y.wrapping_sub(sy).wrapping_abs();
        let mut dist = if dx > dy { dx } else { dy };
        dist = dist.wrapping_sub(t.radius) >> FRACBITS;
        if dist < 0 {
            dist = 0;
        }
        if dist >= self.mv.bombdamage {
            return true; // out of range
        }
        if self.check_sight(thing, spot) {
            // must be in direct path
            let (src, dmg) = (self.mv.bombsource, self.mv.bombdamage);
            self.damage_mobj(thing, Some(spot), src, dmg - dist);
        }
        true
    }

    /// `P_RadiusAttack`: source is the creature that caused the explosion
    /// at spot.
    pub fn radius_attack(&mut self, spot: usize, source: Option<usize>, damage: i32) {
        let dist = damage.wrapping_add(MAXRADIUS) << FRACBITS;
        let (sx, sy) = (self.mo(spot).x, self.mo(spot).y);
        let (ox, oy) = (self.level.bmaporgx, self.level.bmaporgy);
        let yh = sy.wrapping_add(dist).wrapping_sub(oy) >> MAPBLOCKSHIFT;
        let yl = sy.wrapping_sub(dist).wrapping_sub(oy) >> MAPBLOCKSHIFT;
        let xh = sx.wrapping_add(dist).wrapping_sub(ox) >> MAPBLOCKSHIFT;
        let xl = sx.wrapping_sub(dist).wrapping_sub(ox) >> MAPBLOCKSHIFT;
        self.mv.bombspot = spot;
        self.mv.bombsource = source;
        self.mv.bombdamage = damage;
        for y in yl..=yh {
            for x in xl..=xh {
                self.block_things_iterator(x, y, World::pit_radius_attack);
            }
        }
    }

    // ------------------------------------------------------------ sector height changing

    /// `PIT_ChangeSector`.
    fn pit_change_sector(&mut self, thing: usize) -> bool {
        if self.thing_height_clip(thing) {
            // keep checking
            return true;
        }
        // crunch bodies to giblets
        if self.mo(thing).health <= 0 {
            self.set_mobj_state(thing, info::S_GIBS);
            let m = self.mo_mut(thing);
            m.flags &= !info::MF_SOLID;
            m.height = 0;
            m.radius = 0;
            // keep checking
            return true;
        }
        // crunch dropped items
        if self.mo(thing).flags & info::MF_DROPPED != 0 {
            self.remove_mobj(thing);
            // keep checking
            return true;
        }
        if self.mo(thing).flags & info::MF_SHOOTABLE == 0 {
            // assume it is bloody gibs or something
            return true;
        }
        self.mv.nofit = 1;
        if self.mv.crushchange != 0 && self.leveltime & 3 == 0 {
            self.damage_mobj(thing, None, None, 10);
            // spray blood in a random direction
            let t = self.mo(thing);
            let (x, y, z) = (t.x, t.y, t.z.wrapping_add(t.height / 2));
            let mo = self.spawn_mobj(x, y, z, info::MT_BLOOD);
            let mx = (self.rnd.p_random() - self.rnd.p_random()) << 12;
            let my = (self.rnd.p_random() - self.rnd.p_random()) << 12;
            let m = self.mo_mut(mo);
            m.momx = mx;
            m.momy = my;
        }
        // keep checking (crush other things)
        true
    }

    /// `P_ChangeSector`: returns `nofit` (compared with `true`, as the
    /// original's callers do).
    pub fn change_sector(&mut self, sector: usize, crunch: bool) -> bool {
        self.mv.nofit = 0;
        self.mv.crushchange = i32::from(crunch);
        // re-check heights for all things near the moving sector
        let bb = self.level.sectors[sector].blockbox;
        for x in bb[BOXLEFT]..=bb[BOXRIGHT] {
            for y in bb[BOXBOTTOM]..=bb[BOXTOP] {
                self.block_things_iterator(x, y, World::pit_change_sector);
            }
        }
        self.mv.nofit == 1
    }
}

/// `P_InterceptVector`: the fractional intercept point along the first
/// divline.
pub fn intercept_vector(v2: &DivLine, v1: &DivLine) -> Fixed {
    let den = fixed_mul(v1.dy >> 8, v2.dx).wrapping_sub(fixed_mul(v1.dx >> 8, v2.dy));
    if den == 0 {
        return 0;
    }
    let num = fixed_mul(v1.x.wrapping_sub(v2.x) >> 8, v1.dy).wrapping_add(fixed_mul(v2.y.wrapping_sub(v1.y) >> 8, v1.dx));
    fixed_div(num, den)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Game;
    use crate::wad::Wad;

    #[test]
    fn intercepts() {
        let trace = DivLine { x: 0, y: 0, dx: 100 << 16, dy: 0 };
        let wall = DivLine { x: 50 << 16, y: -(10 << 16), dx: 0, dy: 20 << 16 };
        assert_eq!(intercept_vector(&trace, &wall), FRACUNIT / 2);
    }

    #[test]
    fn player_moves_on_map01() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ref/wads/freedoom2.wad");
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let a: Vec<Vec<u8>> =
            ["doomref", "-iwad", path, "-warp", "1", "-nomonsters"].iter().map(|s| s.as_bytes().to_vec()).collect();
        let mut g = Game::start(wad, path.as_bytes(), &a).unwrap().unwrap();
        let w = &mut g.world;
        let mo = w.players[0].mo.unwrap();
        let (x, y, fz) = (w.mo(mo).x, w.mo(mo).y, w.mo(mo).floorz);
        assert!(w.check_position(mo, x, y));
        assert_eq!(w.mv.tmfloorz, fz);
        assert!(w.try_move(mo, x + FRACUNIT, y));
        assert_eq!(w.mo(mo).x, x + FRACUNIT);
        // a use with nothing special in front does not panic
        w.use_lines(0);
    }
}
