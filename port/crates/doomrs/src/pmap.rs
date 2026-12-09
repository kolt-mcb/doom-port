//! Movement, collision and line traces: p_maputl.c (block iterators,
//! intercepts, `P_PathTraverse`, `P_LineOpening`) and p_map.c
//! (`P_CheckPosition`, `P_TryMove`, `P_SlideMove`, aiming and shooting,
//! using lines, radius attacks and sector height changes).
//!
//! The original passes callbacks to its iterators; here they are the
//! `PitThing`/`PitLine`/`Trav` enums.

use crate::angle::point_to_angle2;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info;
use crate::level::{SlopeType, BOXBOTTOM, BOXLEFT, BOXRIGHT, BOXTOP, MAPBLOCKSHIFT, MAXRADIUS, ML_BLOCKING, ML_TWOSIDED};
use crate::maputl::{aprox_distance, DivLine};
use crate::tables::{finecosine, finesine, ANG180, ANGLETOFINESHIFT};
use crate::world::{SoundOrigin, World};

pub const ML_BLOCKMONSTERS: i16 = 2;
pub const USERANGE: Fixed = 64 * FRACUNIT;
pub const MISSILERANGE: Fixed = 32 * 64 * FRACUNIT;
const MAPBLOCKSIZE: i32 = 128 * FRACUNIT;
const MAPBTOFRAC: i32 = MAPBLOCKSHIFT - FRACBITS;
const MAXINTERCEPTS_ORIGINAL: usize = 128;
const MAXSPECIALCROSS_ORIGINAL: usize = 8;
const DEFAULT_SPECHIT_MAGIC: u32 = 0x01C0_9C98;

pub const PT_ADDLINES: i32 = 1;
pub const PT_ADDTHINGS: i32 = 2;
pub const PT_EARLYOUT: i32 = 4;

/// `intercept_t`.
#[derive(Clone, Copy, Debug)]
pub struct Intercept {
    pub frac: Fixed,
    pub line: Option<usize>,
    pub thing: Option<usize>,
}

/// The globals of p_map.c and p_maputl.c.
#[derive(Clone, Debug, Default)]
pub struct MapGlobals {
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
    pub opentop: Fixed,
    pub openbottom: Fixed,
    pub openrange: Fixed,
    pub lowfloor: Fixed,
    pub intercepts: Vec<Intercept>,
    pub trace: DivLine,
    pub earlyout: bool,
    pub bestslidefrac: Fixed,
    pub secondslidefrac: Fixed,
    pub bestslideline: Option<usize>,
    pub secondslideline: Option<usize>,
    pub slidemo: usize,
    pub tmxmove: Fixed,
    pub tmymove: Fixed,
    pub linetarget: Option<usize>,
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
    pub crushchange: bool,
    pub nofit: bool,
}

#[derive(Clone, Copy)]
enum PitThing {
    Check,
    Stomp,
    Radius,
    Change,
    AddIntercepts,
}

#[derive(Clone, Copy)]
enum PitLine {
    Check,
    AddIntercepts,
}

#[derive(Clone, Copy)]
pub enum Trav {
    Slide,
    Aim,
    Shoot,
    Use,
}

/// `P_PointOnDivlineSide` (p_maputl.c's version, with its >>8 products).
pub fn point_on_divline_side(x: Fixed, y: Fixed, line: &DivLine) -> i32 {
    if line.dx == 0 {
        if x <= line.x {
            return i32::from(line.dy > 0);
        }
        return i32::from(line.dy < 0);
    }
    if line.dy == 0 {
        if y <= line.y {
            return i32::from(line.dx < 0);
        }
        return i32::from(line.dx > 0);
    }
    let dx = x.wrapping_sub(line.x);
    let dy = y.wrapping_sub(line.y);
    if (line.dy ^ line.dx ^ dx ^ dy) as u32 & 0x8000_0000 != 0 {
        if (line.dy ^ dx) as u32 & 0x8000_0000 != 0 {
            return 1;
        }
        return 0;
    }
    let left = fixed_mul(line.dy >> 8, dx >> 8);
    let right = fixed_mul(dy >> 8, line.dx >> 8);
    if right < left {
        0
    } else {
        1
    }
}

/// `P_InterceptVector`.
pub fn intercept_vector(v2: &DivLine, v1: &DivLine) -> Fixed {
    let den = fixed_mul(v1.dy >> 8, v2.dx).wrapping_sub(fixed_mul(v1.dx >> 8, v2.dy));
    if den == 0 {
        return 0;
    }
    let num = fixed_mul(v1.x.wrapping_sub(v2.x) >> 8, v1.dy).wrapping_add(fixed_mul(v2.y.wrapping_sub(v1.y) >> 8, v1.dx));
    fixed_div(num, den)
}

impl World {
    /// `P_PointOnLineSide`.
    pub fn point_on_line_side(&self, x: Fixed, y: Fixed, line: usize) -> i32 {
        let l = &self.level.lines[line];
        let v1 = self.level.vertexes[l.v1];
        if l.dx == 0 {
            if x <= v1.x {
                return i32::from(l.dy > 0);
            }
            return i32::from(l.dy < 0);
        }
        if l.dy == 0 {
            if y <= v1.y {
                return i32::from(l.dx < 0);
            }
            return i32::from(l.dx > 0);
        }
        let dx = x.wrapping_sub(v1.x);
        let dy = y.wrapping_sub(v1.y);
        let left = fixed_mul(l.dy >> FRACBITS, dx);
        let right = fixed_mul(dy, l.dx >> FRACBITS);
        if right < left {
            0
        } else {
            1
        }
    }

    /// `P_BoxOnLineSide`.
    pub fn box_on_line_side(&self, tmbox: &[Fixed; 4], ld: usize) -> i32 {
        let l = &self.level.lines[ld];
        let v1 = self.level.vertexes[l.v1];
        let (mut p1, mut p2);
        match l.slopetype {
            SlopeType::Horizontal => {
                p1 = i32::from(tmbox[BOXTOP] > v1.y);
                p2 = i32::from(tmbox[BOXBOTTOM] > v1.y);
                if l.dx < 0 {
                    p1 ^= 1;
                    p2 ^= 1;
                }
            }
            SlopeType::Vertical => {
                p1 = i32::from(tmbox[BOXRIGHT] < v1.x);
                p2 = i32::from(tmbox[BOXLEFT] < v1.x);
                if l.dy < 0 {
                    p1 ^= 1;
                    p2 ^= 1;
                }
            }
            SlopeType::Positive => {
                p1 = self.point_on_line_side(tmbox[BOXLEFT], tmbox[BOXTOP], ld);
                p2 = self.point_on_line_side(tmbox[BOXRIGHT], tmbox[BOXBOTTOM], ld);
            }
            SlopeType::Negative => {
                p1 = self.point_on_line_side(tmbox[BOXRIGHT], tmbox[BOXTOP], ld);
                p2 = self.point_on_line_side(tmbox[BOXLEFT], tmbox[BOXBOTTOM], ld);
            }
        }
        if p1 == p2 {
            p1
        } else {
            -1
        }
    }

    fn make_divline(&self, li: usize) -> DivLine {
        let l = &self.level.lines[li];
        let v1 = self.level.vertexes[l.v1];
        DivLine { x: v1.x, y: v1.y, dx: l.dx, dy: l.dy }
    }

    /// `P_LineOpening`.
    pub fn line_opening(&mut self, li: usize) {
        let l = &self.level.lines[li];
        if l.sidenum[1] == -1 {
            self.pm.openrange = 0;
            return;
        }
        let (Some(f), Some(b)) = (l.frontsector, l.backsector) else {
            self.pm.openrange = 0;
            return;
        };
        let front = &self.level.sectors[f];
        let back = &self.level.sectors[b];
        self.pm.opentop = if front.ceilingheight < back.ceilingheight { front.ceilingheight } else { back.ceilingheight };
        if front.floorheight > back.floorheight {
            self.pm.openbottom = front.floorheight;
            self.pm.lowfloor = back.floorheight;
        } else {
            self.pm.openbottom = back.floorheight;
            self.pm.lowfloor = front.floorheight;
        }
        self.pm.openrange = self.pm.opentop.wrapping_sub(self.pm.openbottom);
    }

    // ------------------------------------------------------------ iterators

    fn block_lines_iterator(&mut self, x: i32, y: i32, f: PitLine) -> bool {
        let l = &self.level;
        if x < 0 || y < 0 || x >= l.bmapwidth || y >= l.bmapheight {
            return true;
        }
        let offset = (y * l.bmapwidth + x) as usize;
        let mut list = i64::from(self.level.blockmap_offset(offset));
        loop {
            let ld = self.level.blockmap_short(list);
            if ld == -1 {
                break;
            }
            let ld = ld as u16 as usize;
            list += 1;
            if ld >= self.level.lines.len() {
                self.missing("blockmap line out of range");
                return true;
            }
            if self.level.lines[ld].validcount == self.validcount {
                continue;
            }
            self.level.lines[ld].validcount = self.validcount;
            let r = match f {
                PitLine::Check => self.pit_check_line(ld),
                PitLine::AddIntercepts => self.pit_add_line_intercepts(ld),
            };
            if !r {
                return false;
            }
        }
        true
    }

    fn block_things_iterator(&mut self, x: i32, y: i32, f: PitThing) -> bool {
        let l = &self.level;
        if x < 0 || y < 0 || x >= l.bmapwidth || y >= l.bmapheight {
            return true;
        }
        let mut m = self.level.blocklinks[(y * l.bmapwidth + x) as usize];
        while let Some(id) = m {
            // The original reads bnext after the callback; a callback that
            // removes the thing leaves its links as they were.
            let r = match f {
                PitThing::Check => self.pit_check_thing(id),
                PitThing::Stomp => self.pit_stomp_thing(id),
                PitThing::Radius => self.pit_radius_attack(id),
                PitThing::Change => self.pit_change_sector(id),
                PitThing::AddIntercepts => self.pit_add_thing_intercepts(id),
            };
            if !r {
                return false;
            }
            m = self.mo(id).bnext;
        }
        true
    }

    fn push_intercept(&mut self, ic: Intercept) {
        if self.pm.intercepts.len() >= MAXINTERCEPTS_ORIGINAL {
            self.missing("intercepts overrun");
        }
        self.pm.intercepts.push(ic);
    }

    fn pit_add_line_intercepts(&mut self, ld: usize) -> bool {
        let t = self.pm.trace;
        let (s1, s2);
        if t.dx > FRACUNIT * 16 || t.dy > FRACUNIT * 16 || t.dx < -FRACUNIT * 16 || t.dy < -FRACUNIT * 16 {
            let l = &self.level.lines[ld];
            let v1 = self.level.vertexes[l.v1];
            let v2 = self.level.vertexes[l.v2];
            s1 = point_on_divline_side(v1.x, v1.y, &t);
            s2 = point_on_divline_side(v2.x, v2.y, &t);
        } else {
            s1 = self.point_on_line_side(t.x, t.y, ld);
            s2 = self.point_on_line_side(t.x.wrapping_add(t.dx), t.y.wrapping_add(t.dy), ld);
        }
        if s1 == s2 {
            return true;
        }
        let dl = self.make_divline(ld);
        let frac = intercept_vector(&t, &dl);
        if frac < 0 {
            return true;
        }
        if self.pm.earlyout && frac < FRACUNIT && self.level.lines[ld].backsector.is_none() {
            return false;
        }
        self.push_intercept(Intercept { frac, line: Some(ld), thing: None });
        true
    }

    fn pit_add_thing_intercepts(&mut self, id: usize) -> bool {
        let t = self.pm.trace;
        let th = self.mo(id);
        let tracepositive = (t.dx ^ t.dy) > 0;
        let (x1, y1, x2, y2) = if tracepositive {
            (th.x.wrapping_sub(th.radius), th.y.wrapping_add(th.radius), th.x.wrapping_add(th.radius), th.y.wrapping_sub(th.radius))
        } else {
            (th.x.wrapping_sub(th.radius), th.y.wrapping_sub(th.radius), th.x.wrapping_add(th.radius), th.y.wrapping_add(th.radius))
        };
        let s1 = point_on_divline_side(x1, y1, &t);
        let s2 = point_on_divline_side(x2, y2, &t);
        if s1 == s2 {
            return true;
        }
        let dl = DivLine { x: x1, y: y1, dx: x2.wrapping_sub(x1), dy: y2.wrapping_sub(y1) };
        let frac = intercept_vector(&t, &dl);
        if frac < 0 {
            return true;
        }
        self.push_intercept(Intercept { frac, line: None, thing: Some(id) });
        true
    }

    /// `P_TraverseIntercepts`.
    fn traverse_intercepts(&mut self, f: Trav, maxfrac: Fixed) -> bool {
        let mut count = self.pm.intercepts.len();
        while count > 0 {
            count -= 1;
            let mut dist = i32::MAX;
            let mut best = 0;
            for (i, ic) in self.pm.intercepts.iter().enumerate() {
                if ic.frac < dist {
                    dist = ic.frac;
                    best = i;
                }
            }
            if dist > maxfrac {
                return true;
            }
            let ic = self.pm.intercepts[best];
            let r = match f {
                Trav::Slide => self.ptr_slide_traverse(&ic),
                Trav::Aim => self.ptr_aim_traverse(&ic),
                Trav::Shoot => self.ptr_shoot_traverse(&ic),
                Trav::Use => self.ptr_use_traverse(&ic),
            };
            if !r {
                return false;
            }
            self.pm.intercepts[best].frac = i32::MAX;
        }
        true
    }

    /// `P_PathTraverse`.
    pub fn path_traverse(&mut self, mut x1: Fixed, mut y1: Fixed, mut x2: Fixed, mut y2: Fixed, flags: i32, trav: Trav) -> bool {
        self.pm.earlyout = flags & PT_EARLYOUT != 0;
        self.validcount += 1;
        self.pm.intercepts.clear();
        let (orgx, orgy) = (self.level.bmaporgx, self.level.bmaporgy);
        if (x1.wrapping_sub(orgx) & (MAPBLOCKSIZE - 1)) == 0 {
            x1 = x1.wrapping_add(FRACUNIT);
        }
        if (y1.wrapping_sub(orgy) & (MAPBLOCKSIZE - 1)) == 0 {
            y1 = y1.wrapping_add(FRACUNIT);
        }
        self.pm.trace = DivLine { x: x1, y: y1, dx: x2.wrapping_sub(x1), dy: y2.wrapping_sub(y1) };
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
        let mut mapx = xt1;
        let mut mapy = yt1;
        for _ in 0..64 {
            if flags & PT_ADDLINES != 0 && !self.block_lines_iterator(mapx, mapy, PitLine::AddIntercepts) {
                return false;
            }
            if flags & PT_ADDTHINGS != 0 && !self.block_things_iterator(mapx, mapy, PitThing::AddIntercepts) {
                return false;
            }
            if mapx == xt2 && mapy == yt2 {
                break;
            }
            if (yintercept >> FRACBITS) == mapy {
                yintercept = yintercept.wrapping_add(ystep);
                mapx += mapxstep;
            } else if (xintercept >> FRACBITS) == mapx {
                xintercept = xintercept.wrapping_add(xstep);
                mapy += mapystep;
            }
        }
        self.traverse_intercepts(trav, FRACUNIT)
    }

    // ------------------------------------------------------------ position

    fn set_tm(&mut self, id: usize, x: Fixed, y: Fixed) {
        let (flags, radius) = {
            let m = self.mo(id);
            (m.flags, m.radius)
        };
        self.pm.tmthing = id;
        self.pm.tmflags = flags;
        self.pm.tmx = x;
        self.pm.tmy = y;
        self.pm.tmbbox[BOXTOP] = y.wrapping_add(radius);
        self.pm.tmbbox[BOXBOTTOM] = y.wrapping_sub(radius);
        self.pm.tmbbox[BOXRIGHT] = x.wrapping_add(radius);
        self.pm.tmbbox[BOXLEFT] = x.wrapping_sub(radius);
        let ss = self.level.point_in_subsector(x, y);
        let sec = self.level.subsectors[ss].sector;
        self.pm.ceilingline = None;
        self.pm.tmfloorz = self.level.sectors[sec].floorheight;
        self.pm.tmdropoffz = self.pm.tmfloorz;
        self.pm.tmceilingz = self.level.sectors[sec].ceilingheight;
        self.validcount += 1;
        self.pm.spechit.clear();
    }

    fn pit_stomp_thing(&mut self, id: usize) -> bool {
        let th = self.mo(id);
        if th.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        let tm = self.mo(self.pm.tmthing);
        let blockdist = th.radius.wrapping_add(tm.radius);
        if th.x.wrapping_sub(self.pm.tmx).wrapping_abs() >= blockdist || th.y.wrapping_sub(self.pm.tmy).wrapping_abs() >= blockdist {
            return true;
        }
        if id == self.pm.tmthing {
            return true;
        }
        if tm.player.is_none() && self.gamemap != 30 {
            return false;
        }
        let t = self.pm.tmthing;
        self.damage_mobj(id, Some(t), Some(t), 10000);
        true
    }

    /// `P_TeleportMove`.
    pub fn teleport_move(&mut self, id: usize, x: Fixed, y: Fixed) -> bool {
        self.set_tm(id, x, y);
        let (orgx, orgy) = (self.level.bmaporgx, self.level.bmaporgy);
        let b = self.pm.tmbbox;
        let xl = b[BOXLEFT].wrapping_sub(orgx).wrapping_sub(MAXRADIUS) >> MAPBLOCKSHIFT;
        let xh = b[BOXRIGHT].wrapping_sub(orgx).wrapping_add(MAXRADIUS) >> MAPBLOCKSHIFT;
        let yl = b[BOXBOTTOM].wrapping_sub(orgy).wrapping_sub(MAXRADIUS) >> MAPBLOCKSHIFT;
        let yh = b[BOXTOP].wrapping_sub(orgy).wrapping_add(MAXRADIUS) >> MAPBLOCKSHIFT;
        for bx in xl..=xh {
            for by in yl..=yh {
                if !self.block_things_iterator(bx, by, PitThing::Stomp) {
                    return false;
                }
            }
        }
        self.unset_thing_position(id);
        let (fz, cz) = (self.pm.tmfloorz, self.pm.tmceilingz);
        {
            let m = self.mo_mut(id);
            m.floorz = fz;
            m.ceilingz = cz;
            m.x = x;
            m.y = y;
        }
        self.set_thing_position(id);
        true
    }

    fn spechit_overrun(&mut self, ld: usize) {
        let addr = DEFAULT_SPECHIT_MAGIC.wrapping_add((ld as u32).wrapping_mul(0x3E));
        let n = self.pm.spechit.len();
        match n {
            9..=12 => self.pm.tmbbox[n - 9] = addr as i32,
            13 => self.pm.crushchange = addr != 0,
            14 => self.pm.nofit = addr != 0,
            _ => self.missing("spechit overrun"),
        }
    }

    fn pit_check_line(&mut self, ld: usize) -> bool {
        let b = self.pm.tmbbox;
        let l = &self.level.lines[ld];
        if b[BOXRIGHT] <= l.bbox[BOXLEFT] || b[BOXLEFT] >= l.bbox[BOXRIGHT] || b[BOXTOP] <= l.bbox[BOXBOTTOM] || b[BOXBOTTOM] >= l.bbox[BOXTOP] {
            return true;
        }
        if self.box_on_line_side(&b, ld) != -1 {
            return true;
        }
        let l = &self.level.lines[ld];
        if l.backsector.is_none() {
            return false;
        }
        let tm = self.mo(self.pm.tmthing);
        if tm.flags & info::MF_MISSILE == 0 {
            if l.flags & ML_BLOCKING != 0 {
                return false;
            }
            if tm.player.is_none() && l.flags & ML_BLOCKMONSTERS != 0 {
                return false;
            }
        }
        let special = l.special;
        self.line_opening(ld);
        if self.pm.opentop < self.pm.tmceilingz {
            self.pm.tmceilingz = self.pm.opentop;
            self.pm.ceilingline = Some(ld);
        }
        if self.pm.openbottom > self.pm.tmfloorz {
            self.pm.tmfloorz = self.pm.openbottom;
        }
        if self.pm.lowfloor < self.pm.tmdropoffz {
            self.pm.tmdropoffz = self.pm.lowfloor;
        }
        if special != 0 {
            self.pm.spechit.push(ld);
            if self.pm.spechit.len() > MAXSPECIALCROSS_ORIGINAL {
                self.spechit_overrun(ld);
            }
        }
        true
    }

    fn pit_check_thing(&mut self, id: usize) -> bool {
        let th = self.mo(id).clone();
        if th.flags & (info::MF_SOLID | info::MF_SPECIAL | info::MF_SHOOTABLE) == 0 {
            return true;
        }
        let tmid = self.pm.tmthing;
        let tm = self.mo(tmid).clone();
        let blockdist = th.radius.wrapping_add(tm.radius);
        if th.x.wrapping_sub(self.pm.tmx).wrapping_abs() >= blockdist || th.y.wrapping_sub(self.pm.tmy).wrapping_abs() >= blockdist {
            return true;
        }
        if id == tmid {
            return true;
        }
        if tm.flags & info::MF_SKULLFLY != 0 {
            let damage = ((self.rnd.p_random() % 8) + 1) * self.mobjinfo[tm.type_ as usize].damage;
            self.damage_mobj(id, Some(tmid), Some(tmid), damage);
            {
                let m = self.mo_mut(tmid);
                m.flags &= !info::MF_SKULLFLY;
                m.momx = 0;
                m.momy = 0;
                m.momz = 0;
            }
            let ss = self.mobjinfo[tm.type_ as usize].spawnstate;
            self.set_mobj_state(tmid, ss);
            return false;
        }
        if tm.flags & info::MF_MISSILE != 0 {
            if tm.z > th.z.wrapping_add(th.height) {
                return true;
            }
            if tm.z.wrapping_add(tm.height) < th.z {
                return true;
            }
            if let Some(tg) = tm.target {
                let tt = self.mo(tg).type_;
                if tt == th.type_
                    || (tt == info::MT_KNIGHT && th.type_ == info::MT_BRUISER)
                    || (tt == info::MT_BRUISER && th.type_ == info::MT_KNIGHT)
                {
                    if id == tg {
                        return true;
                    }
                    if th.type_ != info::MT_PLAYER {
                        return false;
                    }
                }
            }
            if th.flags & info::MF_SHOOTABLE == 0 {
                return th.flags & info::MF_SOLID == 0;
            }
            let damage = ((self.rnd.p_random() % 8) + 1) * self.mobjinfo[tm.type_ as usize].damage;
            self.damage_mobj(id, Some(tmid), tm.target, damage);
            return false;
        }
        if th.flags & info::MF_SPECIAL != 0 {
            let solid = th.flags & info::MF_SOLID != 0;
            if self.pm.tmflags & info::MF_PICKUP != 0 {
                self.touch_special_thing(id, tmid);
            }
            return !solid;
        }
        th.flags & info::MF_SOLID == 0
    }

    /// `P_CheckPosition`.
    pub fn check_position(&mut self, id: usize, x: Fixed, y: Fixed) -> bool {
        self.set_tm(id, x, y);
        if self.pm.tmflags & info::MF_NOCLIP != 0 {
            return true;
        }
        let (orgx, orgy) = (self.level.bmaporgx, self.level.bmaporgy);
        let b = self.pm.tmbbox;
        let xl = b[BOXLEFT].wrapping_sub(orgx).wrapping_sub(MAXRADIUS) >> MAPBLOCKSHIFT;
        let xh = b[BOXRIGHT].wrapping_sub(orgx).wrapping_add(MAXRADIUS) >> MAPBLOCKSHIFT;
        let yl = b[BOXBOTTOM].wrapping_sub(orgy).wrapping_sub(MAXRADIUS) >> MAPBLOCKSHIFT;
        let yh = b[BOXTOP].wrapping_sub(orgy).wrapping_add(MAXRADIUS) >> MAPBLOCKSHIFT;
        for bx in xl..=xh {
            for by in yl..=yh {
                if !self.block_things_iterator(bx, by, PitThing::Check) {
                    return false;
                }
            }
        }
        let b = self.pm.tmbbox;
        let xl = b[BOXLEFT].wrapping_sub(orgx) >> MAPBLOCKSHIFT;
        let xh = b[BOXRIGHT].wrapping_sub(orgx) >> MAPBLOCKSHIFT;
        let yl = b[BOXBOTTOM].wrapping_sub(orgy) >> MAPBLOCKSHIFT;
        let yh = b[BOXTOP].wrapping_sub(orgy) >> MAPBLOCKSHIFT;
        for bx in xl..=xh {
            for by in yl..=yh {
                if !self.block_lines_iterator(bx, by, PitLine::Check) {
                    return false;
                }
            }
        }
        true
    }

    /// `P_TryMove`.
    pub fn try_move(&mut self, id: usize, x: Fixed, y: Fixed) -> bool {
        self.pm.floatok = false;
        if !self.check_position(id, x, y) {
            return false;
        }
        let m = self.mo(id).clone();
        if m.flags & info::MF_NOCLIP == 0 {
            if self.pm.tmceilingz.wrapping_sub(self.pm.tmfloorz) < m.height {
                return false;
            }
            self.pm.floatok = true;
            if m.flags & info::MF_TELEPORT == 0 && self.pm.tmceilingz.wrapping_sub(m.z) < m.height {
                return false;
            }
            if m.flags & info::MF_TELEPORT == 0 && self.pm.tmfloorz.wrapping_sub(m.z) > 24 * FRACUNIT {
                return false;
            }
            if m.flags & (info::MF_DROPOFF | info::MF_FLOAT) == 0 && self.pm.tmfloorz.wrapping_sub(self.pm.tmdropoffz) > 24 * FRACUNIT {
                return false;
            }
        }
        self.unset_thing_position(id);
        let (oldx, oldy) = (m.x, m.y);
        let (fz, cz) = (self.pm.tmfloorz, self.pm.tmceilingz);
        {
            let mm = self.mo_mut(id);
            mm.floorz = fz;
            mm.ceilingz = cz;
            mm.x = x;
            mm.y = y;
        }
        self.set_thing_position(id);
        if m.flags & (info::MF_TELEPORT | info::MF_NOCLIP) == 0 {
            while let Some(ld) = self.pm.spechit.pop() {
                let (nx, ny) = {
                    let mm = self.mo(id);
                    (mm.x, mm.y)
                };
                let side = self.point_on_line_side(nx, ny, ld);
                let oldside = self.point_on_line_side(oldx, oldy, ld);
                if side != oldside && self.level.lines[ld].special != 0 {
                    self.cross_special_line(ld, oldside, id);
                }
            }
        }
        true
    }

    /// `P_ThingHeightClip`.
    pub fn thing_height_clip(&mut self, id: usize) -> bool {
        let (x, y, z, fz) = {
            let m = self.mo(id);
            (m.x, m.y, m.z, m.floorz)
        };
        let onfloor = z == fz;
        self.check_position(id, x, y);
        let (tf, tc) = (self.pm.tmfloorz, self.pm.tmceilingz);
        let m = self.mo_mut(id);
        m.floorz = tf;
        m.ceilingz = tc;
        if onfloor {
            m.z = m.floorz;
        } else if m.z.wrapping_add(m.height) > m.ceilingz {
            m.z = m.ceilingz.wrapping_sub(m.height);
        }
        m.ceilingz.wrapping_sub(m.floorz) >= m.height
    }

    // ------------------------------------------------------------ slide

    fn hit_slide_line(&mut self, ld: usize) {
        let l = &self.level.lines[ld];
        if l.slopetype == SlopeType::Horizontal {
            self.pm.tmymove = 0;
            return;
        }
        if l.slopetype == SlopeType::Vertical {
            self.pm.tmxmove = 0;
            return;
        }
        let (dx, dy) = (l.dx, l.dy);
        let s = self.mo(self.pm.slidemo);
        let side = self.point_on_line_side(s.x, s.y, ld);
        let mut lineangle = point_to_angle2(0, 0, dx, dy);
        if side == 1 {
            lineangle = lineangle.wrapping_add(ANG180);
        }
        let moveangle = point_to_angle2(0, 0, self.pm.tmxmove, self.pm.tmymove);
        let mut deltaangle = moveangle.wrapping_sub(lineangle);
        if deltaangle > ANG180 {
            deltaangle = deltaangle.wrapping_add(ANG180);
        }
        let la = (lineangle >> ANGLETOFINESHIFT) as usize;
        let da = (deltaangle >> ANGLETOFINESHIFT) as usize;
        let movelen = aprox_distance(self.pm.tmxmove, self.pm.tmymove);
        let newlen = fixed_mul(movelen, finecosine(da));
        self.pm.tmxmove = fixed_mul(newlen, finecosine(la));
        self.pm.tmymove = fixed_mul(newlen, finesine(la));
    }

    fn ptr_slide_traverse(&mut self, ic: &Intercept) -> bool {
        let Some(li) = ic.line else {
            self.missing("PTR_SlideTraverse: not a line?");
            return false;
        };
        let s = self.mo(self.pm.slidemo).clone();
        let mut blocking = false;
        if self.level.lines[li].flags & ML_TWOSIDED == 0 {
            if self.point_on_line_side(s.x, s.y, li) != 0 {
                return true;
            }
            blocking = true;
        }
        if !blocking {
            self.line_opening(li);
            if !(self.pm.openrange < s.height || self.pm.opentop.wrapping_sub(s.z) < s.height || self.pm.openbottom.wrapping_sub(s.z) > 24 * FRACUNIT) {
                return true;
            }
        }
        if ic.frac < self.pm.bestslidefrac {
            self.pm.secondslidefrac = self.pm.bestslidefrac;
            self.pm.secondslideline = self.pm.bestslideline;
            self.pm.bestslidefrac = ic.frac;
            self.pm.bestslideline = Some(li);
        }
        false
    }

    /// `P_SlideMove`.
    pub fn slide_move(&mut self, mo: usize) {
        self.pm.slidemo = mo;
        let mut hitcount = 0;
        loop {
            hitcount += 1;
            if hitcount == 3 {
                self.stairstep(mo);
                return;
            }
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
            self.pm.bestslidefrac = FRACUNIT + 1;
            self.path_traverse(leadx, leady, leadx.wrapping_add(m.momx), leady.wrapping_add(m.momy), PT_ADDLINES, Trav::Slide);
            self.path_traverse(trailx, leady, trailx.wrapping_add(m.momx), leady.wrapping_add(m.momy), PT_ADDLINES, Trav::Slide);
            self.path_traverse(leadx, traily, leadx.wrapping_add(m.momx), traily.wrapping_add(m.momy), PT_ADDLINES, Trav::Slide);
            if self.pm.bestslidefrac == FRACUNIT + 1 {
                self.stairstep(mo);
                return;
            }
            self.pm.bestslidefrac -= 0x800;
            if self.pm.bestslidefrac > 0 {
                let newx = fixed_mul(m.momx, self.pm.bestslidefrac);
                let newy = fixed_mul(m.momy, self.pm.bestslidefrac);
                if !self.try_move(mo, m.x.wrapping_add(newx), m.y.wrapping_add(newy)) {
                    self.stairstep(mo);
                    return;
                }
            }
            self.pm.bestslidefrac = FRACUNIT - (self.pm.bestslidefrac + 0x800);
            if self.pm.bestslidefrac > FRACUNIT {
                self.pm.bestslidefrac = FRACUNIT;
            }
            if self.pm.bestslidefrac <= 0 {
                return;
            }
            let m = self.mo(mo).clone();
            self.pm.tmxmove = fixed_mul(m.momx, self.pm.bestslidefrac);
            self.pm.tmymove = fixed_mul(m.momy, self.pm.bestslidefrac);
            if let Some(bl) = self.pm.bestslideline {
                self.hit_slide_line(bl);
            }
            let (tx, ty) = (self.pm.tmxmove, self.pm.tmymove);
            {
                let mm = self.mo_mut(mo);
                mm.momx = tx;
                mm.momy = ty;
            }
            let m = self.mo(mo).clone();
            if self.try_move(mo, m.x.wrapping_add(tx), m.y.wrapping_add(ty)) {
                return;
            }
        }
    }

    fn stairstep(&mut self, mo: usize) {
        let m = self.mo(mo).clone();
        if !self.try_move(mo, m.x, m.y.wrapping_add(m.momy)) {
            let m = self.mo(mo).clone();
            self.try_move(mo, m.x.wrapping_add(m.momx), m.y);
        }
    }

    // ------------------------------------------------------------ attacks

    fn ptr_aim_traverse(&mut self, ic: &Intercept) -> bool {
        if let Some(li) = ic.line {
            if self.level.lines[li].flags & ML_TWOSIDED == 0 {
                return false;
            }
            self.line_opening(li);
            if self.pm.openbottom >= self.pm.opentop {
                return false;
            }
            let dist = fixed_mul(self.pm.attackrange, ic.frac);
            let l = &self.level.lines[li];
            let fs = l.frontsector.map(|s| &self.level.sectors[s]);
            let bs = l.backsector.map(|s| &self.level.sectors[s]);
            if bs.is_none() || fs.map(|f| f.floorheight) != bs.map(|b| b.floorheight) {
                let slope = fixed_div(self.pm.openbottom.wrapping_sub(self.pm.shootz), dist);
                if slope > self.pm.bottomslope {
                    self.pm.bottomslope = slope;
                }
            }
            if bs.is_none() || fs.map(|f| f.ceilingheight) != bs.map(|b| b.ceilingheight) {
                let slope = fixed_div(self.pm.opentop.wrapping_sub(self.pm.shootz), dist);
                if slope < self.pm.topslope {
                    self.pm.topslope = slope;
                }
            }
            return self.pm.topslope > self.pm.bottomslope;
        }
        let Some(th) = ic.thing else { return true };
        if th == self.pm.shootthing {
            return true;
        }
        let t = self.mo(th);
        if t.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        let dist = fixed_mul(self.pm.attackrange, ic.frac);
        let mut thingtopslope = fixed_div(t.z.wrapping_add(t.height).wrapping_sub(self.pm.shootz), dist);
        if thingtopslope < self.pm.bottomslope {
            return true;
        }
        let mut thingbottomslope = fixed_div(t.z.wrapping_sub(self.pm.shootz), dist);
        if thingbottomslope > self.pm.topslope {
            return true;
        }
        if thingtopslope > self.pm.topslope {
            thingtopslope = self.pm.topslope;
        }
        if thingbottomslope < self.pm.bottomslope {
            thingbottomslope = self.pm.bottomslope;
        }
        self.pm.aimslope = thingtopslope.wrapping_add(thingbottomslope) / 2;
        self.pm.linetarget = Some(th);
        false
    }

    fn ptr_shoot_traverse(&mut self, ic: &Intercept) -> bool {
        if let Some(li) = ic.line {
            if self.level.lines[li].special != 0 {
                let st = self.pm.shootthing;
                self.shoot_special_line(st, li);
            }
            let mut hit = self.level.lines[li].flags & ML_TWOSIDED == 0;
            if !hit {
                self.line_opening(li);
                let dist = fixed_mul(self.pm.attackrange, ic.frac);
                let l = &self.level.lines[li];
                let fs = l.frontsector.map(|s| self.level.sectors[s].clone());
                let bs = l.backsector.map(|s| self.level.sectors[s].clone());
                match (&fs, &bs) {
                    (_, None) => {
                        let slope = fixed_div(self.pm.openbottom.wrapping_sub(self.pm.shootz), dist);
                        if slope > self.pm.aimslope {
                            hit = true;
                        } else {
                            let slope = fixed_div(self.pm.opentop.wrapping_sub(self.pm.shootz), dist);
                            if slope < self.pm.aimslope {
                                hit = true;
                            }
                        }
                    }
                    (Some(f), Some(b)) => {
                        if f.floorheight != b.floorheight {
                            let slope = fixed_div(self.pm.openbottom.wrapping_sub(self.pm.shootz), dist);
                            if slope > self.pm.aimslope {
                                hit = true;
                            }
                        }
                        if !hit && f.ceilingheight != b.ceilingheight {
                            let slope = fixed_div(self.pm.opentop.wrapping_sub(self.pm.shootz), dist);
                            if slope < self.pm.aimslope {
                                hit = true;
                            }
                        }
                    }
                    (None, Some(_)) => {}
                }
                if !hit {
                    return true;
                }
            }
            // hitline:
            let t = self.pm.trace;
            let frac = ic.frac.wrapping_sub(fixed_div(4 * FRACUNIT, self.pm.attackrange));
            let x = t.x.wrapping_add(fixed_mul(t.dx, frac));
            let y = t.y.wrapping_add(fixed_mul(t.dy, frac));
            let z = self.pm.shootz.wrapping_add(fixed_mul(self.pm.aimslope, fixed_mul(frac, self.pm.attackrange)));
            let l = &self.level.lines[li];
            if let Some(f) = l.frontsector {
                let fs = &self.level.sectors[f];
                if i32::from(fs.ceilingpic) == self.skyflatnum {
                    if z > fs.ceilingheight {
                        return false;
                    }
                    if let Some(b) = l.backsector {
                        if i32::from(self.level.sectors[b].ceilingpic) == self.skyflatnum {
                            return false;
                        }
                    }
                }
            }
            self.spawn_puff(x, y, z);
            return false;
        }
        let Some(th) = ic.thing else { return true };
        if th == self.pm.shootthing {
            return true;
        }
        let t = self.mo(th).clone();
        if t.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        let dist = fixed_mul(self.pm.attackrange, ic.frac);
        let thingtopslope = fixed_div(t.z.wrapping_add(t.height).wrapping_sub(self.pm.shootz), dist);
        if thingtopslope < self.pm.aimslope {
            return true;
        }
        let thingbottomslope = fixed_div(t.z.wrapping_sub(self.pm.shootz), dist);
        if thingbottomslope > self.pm.aimslope {
            return true;
        }
        let tr = self.pm.trace;
        let frac = ic.frac.wrapping_sub(fixed_div(10 * FRACUNIT, self.pm.attackrange));
        let x = tr.x.wrapping_add(fixed_mul(tr.dx, frac));
        let y = tr.y.wrapping_add(fixed_mul(tr.dy, frac));
        let z = self.pm.shootz.wrapping_add(fixed_mul(self.pm.aimslope, fixed_mul(frac, self.pm.attackrange)));
        if t.flags & info::MF_NOBLOOD != 0 {
            self.spawn_puff(x, y, z);
        } else {
            let d = self.pm.la_damage;
            self.spawn_blood(x, y, z, d);
        }
        if self.pm.la_damage != 0 {
            let st = self.pm.shootthing;
            let d = self.pm.la_damage;
            self.damage_mobj(th, Some(st), Some(st), d);
        }
        false
    }

    /// `P_AimLineAttack`.
    pub fn aim_line_attack(&mut self, t1: usize, angle: u32, distance: Fixed) -> Fixed {
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        self.pm.shootthing = t1;
        let m = self.mo(t1).clone();
        let x2 = m.x.wrapping_add((distance >> FRACBITS).wrapping_mul(finecosine(a)));
        let y2 = m.y.wrapping_add((distance >> FRACBITS).wrapping_mul(finesine(a)));
        self.pm.shootz = m.z.wrapping_add(m.height >> 1).wrapping_add(8 * FRACUNIT);
        self.pm.topslope = 100 * FRACUNIT / 160;
        self.pm.bottomslope = -100 * FRACUNIT / 160;
        self.pm.attackrange = distance;
        self.pm.linetarget = None;
        self.path_traverse(m.x, m.y, x2, y2, PT_ADDLINES | PT_ADDTHINGS, Trav::Aim);
        if self.pm.linetarget.is_some() {
            self.pm.aimslope
        } else {
            0
        }
    }

    /// `P_LineAttack`.
    pub fn line_attack(&mut self, t1: usize, angle: u32, distance: Fixed, slope: Fixed, damage: i32) {
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        self.pm.shootthing = t1;
        self.pm.la_damage = damage;
        let m = self.mo(t1).clone();
        let x2 = m.x.wrapping_add((distance >> FRACBITS).wrapping_mul(finecosine(a)));
        let y2 = m.y.wrapping_add((distance >> FRACBITS).wrapping_mul(finesine(a)));
        self.pm.shootz = m.z.wrapping_add(m.height >> 1).wrapping_add(8 * FRACUNIT);
        self.pm.attackrange = distance;
        self.pm.aimslope = slope;
        self.path_traverse(m.x, m.y, x2, y2, PT_ADDLINES | PT_ADDTHINGS, Trav::Shoot);
    }

    fn ptr_use_traverse(&mut self, ic: &Intercept) -> bool {
        let Some(li) = ic.line else { return true };
        let u = self.pm.usething;
        if self.level.lines[li].special == 0 {
            self.line_opening(li);
            if self.pm.openrange <= 0 {
                self.start_sound(SoundOrigin::Mobj(u), crate::sounds::SFX_NOWAY);
                return false;
            }
            return true;
        }
        let (x, y) = {
            let m = self.mo(u);
            (m.x, m.y)
        };
        let side = i32::from(self.point_on_line_side(x, y, li) == 1);
        self.use_special_line(u, li, side);
        false
    }

    /// `P_UseLines`.
    pub fn use_lines(&mut self, pn: usize) {
        let Some(mo) = self.players[pn].mo else { return };
        self.pm.usething = mo;
        let m = self.mo(mo).clone();
        let a = (m.angle >> ANGLETOFINESHIFT) as usize;
        let x2 = m.x.wrapping_add((USERANGE >> FRACBITS).wrapping_mul(finecosine(a)));
        let y2 = m.y.wrapping_add((USERANGE >> FRACBITS).wrapping_mul(finesine(a)));
        self.path_traverse(m.x, m.y, x2, y2, PT_ADDLINES, Trav::Use);
    }

    fn pit_radius_attack(&mut self, id: usize) -> bool {
        let t = self.mo(id).clone();
        if t.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        if t.type_ == info::MT_CYBORG || t.type_ == info::MT_SPIDER {
            return true;
        }
        let spot = self.mo(self.pm.bombspot).clone();
        let dx = t.x.wrapping_sub(spot.x).wrapping_abs();
        let dy = t.y.wrapping_sub(spot.y).wrapping_abs();
        let mut dist = if dx > dy { dx } else { dy };
        dist = dist.wrapping_sub(t.radius) >> FRACBITS;
        if dist < 0 {
            dist = 0;
        }
        if dist >= self.pm.bombdamage {
            return true;
        }
        let bs = self.pm.bombspot;
        if self.check_sight(id, bs) {
            let src = self.pm.bombsource;
            let d = self.pm.bombdamage - dist;
            self.damage_mobj(id, Some(bs), src, d);
        }
        true
    }

    /// `P_RadiusAttack`.
    pub fn radius_attack(&mut self, spot: usize, source: Option<usize>, damage: i32) {
        let s = self.mo(spot).clone();
        let dist = (damage.wrapping_add(MAXRADIUS)) << FRACBITS;
        let (orgx, orgy) = (self.level.bmaporgx, self.level.bmaporgy);
        let yh = s.y.wrapping_add(dist).wrapping_sub(orgy) >> MAPBLOCKSHIFT;
        let yl = s.y.wrapping_sub(dist).wrapping_sub(orgy) >> MAPBLOCKSHIFT;
        let xh = s.x.wrapping_add(dist).wrapping_sub(orgx) >> MAPBLOCKSHIFT;
        let xl = s.x.wrapping_sub(dist).wrapping_sub(orgx) >> MAPBLOCKSHIFT;
        self.pm.bombspot = spot;
        self.pm.bombsource = source;
        self.pm.bombdamage = damage;
        for y in yl..=yh {
            for x in xl..=xh {
                self.block_things_iterator(x, y, PitThing::Radius);
            }
        }
    }

    fn pit_change_sector(&mut self, id: usize) -> bool {
        if self.thing_height_clip(id) {
            return true;
        }
        let t = self.mo(id).clone();
        if t.health <= 0 {
            self.set_mobj_state(id, info::S_GIBS);
            let m = self.mo_mut(id);
            m.flags &= !info::MF_SOLID;
            m.height = 0;
            m.radius = 0;
            return true;
        }
        if t.flags & info::MF_DROPPED != 0 {
            self.remove_mobj(id);
            return true;
        }
        if t.flags & info::MF_SHOOTABLE == 0 {
            return true;
        }
        self.pm.nofit = true;
        if self.pm.crushchange && self.leveltime & 3 == 0 {
            self.damage_mobj(id, None, None, 10);
            let t = self.mo(id).clone();
            let mo = self.spawn_mobj(t.x, t.y, t.z.wrapping_add(t.height / 2), info::MT_BLOOD);
            let a = self.rnd.p_random();
            let b = self.rnd.p_random();
            let c = self.rnd.p_random();
            let d = self.rnd.p_random();
            let m = self.mo_mut(mo);
            m.momx = (a - b) << 12;
            m.momy = (c - d) << 12;
        }
        true
    }

    /// `P_ChangeSector`.
    pub fn change_sector(&mut self, sector: usize, crunch: bool) -> bool {
        self.pm.nofit = false;
        self.pm.crushchange = crunch;
        let bb = self.level.sectors[sector].blockbox;
        for x in bb[BOXLEFT]..=bb[BOXRIGHT] {
            for y in bb[BOXBOTTOM]..=bb[BOXTOP] {
                self.block_things_iterator(x, y, PitThing::Change);
            }
        }
        self.pm.nofit
    }
}
