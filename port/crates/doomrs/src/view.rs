//! The software renderer: `R_RenderPlayerView` and everything it draws
//! (r_main.c, r_bsp.c, r_segs.c, r_plane.c, r_draw.c, r_things.c,
//! r_sky.c): walls, floors and ceilings, the sky, sprites, masked middle
//! textures and the player's weapon, lit and clipped as the original does,
//! into the 320x200 screen of palette indices.
//!
//! The original's renderer state lives in globals that keep their values
//! from one call to the next (fuzz position, span starts, the texture
//! heights of the last wall, ...); `Renderer` keeps them the same way, so
//! a renderer must live as long as the game it draws.

use std::collections::HashMap;

use crate::angle::{point_to_angle, point_to_dist};
use crate::bsp::{ViewSize, MAXDRAWSEGS, ML_MAPPED, SCREENHEIGHT, SCREENWIDTH};
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::level::{point_on_side, BackSector, Seg, BOXBOTTOM, BOXLEFT, BOXRIGHT, BOXTOP, NF_SUBSECTOR};
use crate::rdata::{Column, RenderData};
use crate::tables::{finecosine, finesine, Angle, ANG180, ANG45, ANG90, ANGLETOFINESHIFT, FINETANGENT};
use crate::wad::{Wad, WadError};
use crate::world::World;

pub const LIGHTLEVELS: usize = 16;
pub const LIGHTSEGSHIFT: i32 = 4;
pub const MAXLIGHTSCALE: usize = 48;
pub const LIGHTSCALESHIFT: i32 = 12;
pub const MAXLIGHTZ: usize = 128;
pub const LIGHTZSHIFT: i32 = 20;
pub const NUMCOLORMAPS: i32 = 32;
pub const DISTMAP: i32 = 2;
pub const MAXVISPLANES: usize = 128;
pub const MAXOPENINGS: usize = (SCREENWIDTH * 64) as usize;
pub const MAXVISSPRITES: usize = 128;
pub const MINZ: Fixed = FRACUNIT * 4;
pub const BASEYCENTER: i32 = 100;
pub const ANGLETOSKYSHIFT: u32 = 22;
pub const FF_FRAMEMASK: i32 = 0x7fff;
pub const FF_FULLBRIGHT: i32 = 0x8000;
pub const MF_SHADOW: i32 = 0x40000;
pub const MF_TRANSLATION: i32 = 0xc00_0000;
pub const MF_TRANSSHIFT: i32 = 26;
pub const SBARHEIGHT: i32 = 32;
pub const SIL_BOTTOM: i32 = 1;
pub const SIL_TOP: i32 = 2;
pub const ML_DONTPEGTOP: i16 = 8;
pub const ML_DONTPEGBOTTOM: i16 = 16;
const HEIGHTBITS: i32 = 12;
const HEIGHTUNIT: i32 = 1 << HEIGHTBITS;
const PW_INVISIBILITY: usize = 2;

type Res<T> = Result<T, WadError>;

fn rerr(s: String) -> WadError {
    WadError(s)
}

/// The fuzz offsets (`fuzzoffset` of r_draw.c), in screen rows.
const FUZZOFFSET: [i32; 50] = [
    1, -1, 1, -1, 1, 1, -1, 1, 1, -1, 1, 1, 1, -1, 1, 1, 1, -1, -1, -1, -1, 1, -1, -1, 1, 1, 1, 1, -1, 1, -1, 1, 1, -1, -1,
    1, 1, -1, -1, -1, -1, 1, 1, 1, 1, -1, 1, 1, -1, 1,
];

/// Where a sprite clip array lives (`short*` into one of three arrays).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClipArr {
    /// `screenheightarray` (all `viewheight`).
    ScreenHeight,
    /// `negonearray` (all -1).
    NegOne,
    /// `openings + base` (index with x).
    Openings(isize),
    /// `clipbot` of `R_DrawSprite`.
    ClipBot,
    /// `cliptop` of `R_DrawSprite`.
    ClipTop,
}

/// `drawseg_t`.
#[derive(Clone, Copy, Debug)]
struct DrawSeg {
    curline: usize,
    x1: i32,
    x2: i32,
    scale1: Fixed,
    scale2: Fixed,
    scalestep: Fixed,
    silhouette: i32,
    bsilheight: Fixed,
    tsilheight: Fixed,
    sprtopclip: Option<ClipArr>,
    sprbottomclip: Option<ClipArr>,
    /// `maskedtexturecol`: `openings + base`.
    maskedtexturecol: Option<isize>,
}

/// `visplane_t`; `top`/`bottom` are indexed x+1 (the pads at -1 and 320).
#[derive(Clone)]
struct Visplane {
    height: Fixed,
    picnum: i32,
    lightlevel: i32,
    minx: i32,
    maxx: i32,
    top: [u8; 322],
    bottom: [u8; 322],
}

impl Default for Visplane {
    fn default() -> Self {
        Visplane { height: 0, picnum: 0, lightlevel: 0, minx: 0, maxx: 0, top: [0; 322], bottom: [0; 322] }
    }
}

/// `vissprite_t`.
#[derive(Clone, Copy, Debug, Default)]
struct VisSprite {
    x1: i32,
    x2: i32,
    gx: Fixed,
    gy: Fixed,
    gz: Fixed,
    gzt: Fixed,
    startfrac: Fixed,
    scale: Fixed,
    xiscale: Fixed,
    texturemid: Fixed,
    patch: i32,
    /// `colormap`: offset into the colormaps, `None` for fuzz.
    colormap: Option<usize>,
    mobjflags: i32,
}

/// Which column drawer (`colfunc`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColFunc {
    Base,
    Fuzz,
    Translated,
}

/// The view tables of `R_ExecuteSetViewSize` that bsp.rs does not keep.
struct ViewExtra {
    viewwindowx: i32,
    viewwindowy: i32,
    pspritescale: Fixed,
    pspriteiscale: Fixed,
    yslope: Vec<Fixed>,
    distscale: Vec<Fixed>,
    /// `scalelight[i][j]`: colormap offsets.
    scalelight: Vec<[usize; MAXLIGHTSCALE]>,
}

/// The renderer and its persistent state.
pub struct Renderer {
    /// `I_VideoBuffer`.
    pub screen: Vec<u8>,
    /// The current view size (`setblocks`, `setdetail`).
    pub setblocks: i32,
    pub setdetail: i32,
    vs: ViewSize,
    vx: ViewExtra,
    /// `zlight[i][j]` (colormap offsets).
    zlight: Vec<[usize; MAXLIGHTZ]>,
    translations: Vec<u8>,
    lumps: HashMap<i32, Vec<u8>>,
    fuzzpos: usize,
    // globals of r_segs.c that keep their values between walls
    rw_toptexturemid: Fixed,
    rw_bottomtexturemid: Fixed,
    pixhigh: Fixed,
    pixlow: Fixed,
    pixhighstep: Fixed,
    pixlowstep: Fixed,
    /// `walllights`: `Some(lightnum row)` or `None` for `scalelightfixed`.
    walllights: Option<usize>,
    /// `scalelightfixed[]` (all entries the same colormap).
    scalelightfixed: usize,
    spanstart: Vec<i32>,
    visplanes: Vec<Visplane>,
    pub skytexture: i32,
    pub skyflatnum: i32,
    // per frame
    viewx: Fixed,
    viewy: Fixed,
    viewz: Fixed,
    viewangle: Angle,
    viewsin: Fixed,
    viewcos: Fixed,
    extralight: i32,
    fixedcolormap: Option<usize>,
    viewplayer: usize,
    solidsegs: Vec<(i32, i32)>,
    drawsegs: Vec<DrawSeg>,
    openings: Vec<i16>,
    lastopening: isize,
    floorclip: [i16; SCREENWIDTH as usize],
    ceilingclip: [i16; SCREENWIDTH as usize],
    lastvisplane: usize,
    floorplane: Option<usize>,
    ceilingplane: Option<usize>,
    planeheight: Fixed,
    planezlight: usize,
    basexscale: Fixed,
    baseyscale: Fixed,
    cachedheight: [Fixed; SCREENHEIGHT as usize],
    cacheddistance: [Fixed; SCREENHEIGHT as usize],
    cachedxstep: [Fixed; SCREENHEIGHT as usize],
    cachedystep: [Fixed; SCREENHEIGHT as usize],
    vissprites: Vec<VisSprite>,
    spritelights: usize,
    clipbot: [i16; SCREENWIDTH as usize],
    cliptop: [i16; SCREENWIDTH as usize],
    mfloorclip: ClipArr,
    mceilingclip: ClipArr,
    spryscale: Fixed,
    sprtopscreen: Fixed,
    colfunc: ColFunc,
    dc_translation: usize,
}

/// One column for a column drawer.
struct Dc {
    x: i32,
    yl: i32,
    yh: i32,
    iscale: Fixed,
    texturemid: Fixed,
    colormap: usize,
}

impl Renderer {
    /// `R_Init`'s tables for this renderer: light tables, translation
    /// tables, and the view size of the default config (screenblocks 10,
    /// detail 0).
    pub fn new(skytexture: i32, skyflatnum: i32) -> Renderer {
        // R_InitLightTables
        let mut zlight = vec![[0usize; MAXLIGHTZ]; LIGHTLEVELS];
        for (i, row) in zlight.iter_mut().enumerate() {
            let startmap = ((LIGHTLEVELS as i32 - 1 - i as i32) * 2) * NUMCOLORMAPS / LIGHTLEVELS as i32;
            for (j, z) in row.iter_mut().enumerate() {
                let mut scale = fixed_div(SCREENWIDTH / 2 * FRACUNIT, ((j as i32) + 1) << LIGHTZSHIFT);
                scale >>= LIGHTSCALESHIFT;
                let level = (startmap - scale / DISTMAP).clamp(0, NUMCOLORMAPS - 1);
                *z = (level * 256) as usize;
            }
        }
        // R_InitTranslationTables
        let mut translations = vec![0u8; 256 * 3];
        for i in 0..256usize {
            if (0x70..=0x7f).contains(&i) {
                translations[i] = 0x60 + (i as u8 & 0xf);
                translations[i + 256] = 0x40 + (i as u8 & 0xf);
                translations[i + 512] = 0x20 + (i as u8 & 0xf);
            } else {
                translations[i] = i as u8;
                translations[i + 256] = i as u8;
                translations[i + 512] = i as u8;
            }
        }
        let vs = ViewSize::new(10, 0);
        let vx = Self::view_extra(&vs);
        Renderer {
            screen: vec![0; (SCREENWIDTH * SCREENHEIGHT) as usize],
            setblocks: 10,
            setdetail: 0,
            vs,
            vx,
            zlight,
            translations,
            lumps: HashMap::new(),
            fuzzpos: 0,
            rw_toptexturemid: 0,
            rw_bottomtexturemid: 0,
            pixhigh: 0,
            pixlow: 0,
            pixhighstep: 0,
            pixlowstep: 0,
            walllights: Some(0),
            scalelightfixed: 0,
            spanstart: vec![0; SCREENHEIGHT as usize],
            visplanes: vec![Visplane::default(); MAXVISPLANES],
            skytexture,
            skyflatnum,
            viewx: 0,
            viewy: 0,
            viewz: 0,
            viewangle: 0,
            viewsin: 0,
            viewcos: 0,
            extralight: 0,
            fixedcolormap: None,
            viewplayer: 0,
            solidsegs: Vec::new(),
            drawsegs: Vec::new(),
            openings: vec![0; MAXOPENINGS],
            lastopening: 0,
            floorclip: [0; SCREENWIDTH as usize],
            ceilingclip: [0; SCREENWIDTH as usize],
            lastvisplane: 0,
            floorplane: None,
            ceilingplane: None,
            planeheight: 0,
            planezlight: 0,
            basexscale: 0,
            baseyscale: 0,
            cachedheight: [0; SCREENHEIGHT as usize],
            cacheddistance: [0; SCREENHEIGHT as usize],
            cachedxstep: [0; SCREENHEIGHT as usize],
            cachedystep: [0; SCREENHEIGHT as usize],
            vissprites: Vec::new(),
            spritelights: 0,
            clipbot: [0; SCREENWIDTH as usize],
            cliptop: [0; SCREENWIDTH as usize],
            mfloorclip: ClipArr::ScreenHeight,
            mceilingclip: ClipArr::NegOne,
            spryscale: 0,
            sprtopscreen: 0,
            colfunc: ColFunc::Base,
            dc_translation: 0,
        }
    }

    /// The rest of `R_ExecuteSetViewSize` (`R_InitBuffer`, psprite scales,
    /// `yslope`, `distscale`, `scalelight`).
    fn view_extra(vs: &ViewSize) -> ViewExtra {
        let viewwindowx = (SCREENWIDTH - vs.scaledviewwidth) >> 1;
        let viewwindowy =
            if vs.scaledviewwidth == SCREENWIDTH { 0 } else { (SCREENHEIGHT - SBARHEIGHT - vs.viewheight) >> 1 };
        let mut yslope = vec![0; SCREENHEIGHT as usize];
        for (i, y) in yslope.iter_mut().enumerate().take(vs.viewheight as usize) {
            let dy = (((i as i32) - vs.viewheight / 2) << FRACBITS) + FRACUNIT / 2;
            let dy = dy.wrapping_abs();
            *y = fixed_div(((vs.viewwidth << vs.detailshift) / 2) * FRACUNIT, dy);
        }
        let mut distscale = vec![0; SCREENWIDTH as usize];
        for (i, d) in distscale.iter_mut().enumerate().take(vs.viewwidth as usize) {
            let cosadj = finecosine((vs.xtoviewangle[i] >> ANGLETOFINESHIFT) as usize).wrapping_abs();
            *d = fixed_div(FRACUNIT, cosadj);
        }
        let mut scalelight = vec![[0usize; MAXLIGHTSCALE]; LIGHTLEVELS];
        for (i, row) in scalelight.iter_mut().enumerate() {
            let startmap = ((LIGHTLEVELS as i32 - 1 - i as i32) * 2) * NUMCOLORMAPS / LIGHTLEVELS as i32;
            for (j, s) in row.iter_mut().enumerate() {
                let level = startmap - (j as i32) * SCREENWIDTH / (vs.viewwidth << vs.detailshift) / DISTMAP;
                *s = (level.clamp(0, NUMCOLORMAPS - 1) * 256) as usize;
            }
        }
        ViewExtra {
            viewwindowx,
            viewwindowy,
            pspritescale: FRACUNIT * vs.viewwidth / SCREENWIDTH,
            pspriteiscale: FRACUNIT * SCREENWIDTH / vs.viewwidth,
            yslope,
            distscale,
            scalelight,
        }
    }

    /// `R_SetViewSize` + `R_ExecuteSetViewSize`.
    pub fn set_view_size(&mut self, blocks: i32, detail: i32) {
        self.setblocks = blocks;
        self.setdetail = detail;
        self.vs = ViewSize::new(blocks, detail);
        self.vx = Self::view_extra(&self.vs);
    }

    fn ensure_lump(&mut self, wad: &mut Wad, lump: i32) -> Res<()> {
        if !self.lumps.contains_key(&lump) {
            let d = wad.cache_lump_num(lump)?.to_vec();
            self.lumps.insert(lump, d);
        }
        Ok(())
    }

    /// `R_GetColumn`: makes sure the column's data is at hand.
    fn get_column(&mut self, rd: &mut RenderData, wad: &mut Wad, tex: usize, col: i32) -> Res<(Column, usize)> {
        let c = rd.get_column(wad, tex, col)?;
        if let Column::Lump { lump, .. } = c {
            self.ensure_lump(wad, lump)?;
        }
        Ok((c, tex))
    }

    fn column_slice<'a>(lumps: &'a HashMap<i32, Vec<u8>>, rd: &'a RenderData, c: (Column, usize)) -> &'a [u8] {
        match c.0 {
            Column::Lump { lump, ofs } => lumps.get(&lump).map_or(&[][..], |d| d.get(ofs as usize..).unwrap_or(&[])),
            Column::Composite { ofs } => {
                rd.texturecomposite[c.1].as_deref().map_or(&[][..], |d| d.get(ofs as usize..).unwrap_or(&[]))
            }
        }
    }

    // ------------------------------------------------------------ drawers

    fn dest(&self, x: i32, y: i32) -> usize {
        ((y + self.vx.viewwindowy) * SCREENWIDTH + self.vx.viewwindowx + x) as usize
    }

    /// `colfunc` on one column with source `src`.
    fn draw_column(
        screen: &mut [u8],
        r: &DrawCtx,
        dc: &Dc,
        src: &[u8],
        colormaps: &[u8],
        func: ColFunc,
        fuzzpos: &mut usize,
        translations: &[u8],
        dc_translation: usize,
    ) -> Res<()> {
        let low = r.detailshift != 0;
        let mut yl = dc.yl;
        let mut yh = dc.yh;
        if func == ColFunc::Fuzz {
            if yl == 0 {
                yl = 1;
            }
            if yh == r.viewheight - 1 {
                yh = r.viewheight - 2;
            }
        }
        let count = yh - yl;
        if count < 0 {
            return Ok(());
        }
        let x = if low { dc.x << 1 } else { dc.x };
        if x as u32 >= SCREENWIDTH as u32 || yl < 0 || yh >= SCREENHEIGHT {
            let name = if func == ColFunc::Fuzz { "R_DrawFuzzColumn" } else { "R_DrawColumn" };
            let shown = if low && func == ColFunc::Translated { x } else { dc.x };
            return Err(rerr(format!("{name}: {yl} to {yh} at {shown}")));
        }
        let at = |y: i32, xx: i32| ((y + r.viewwindowy) * SCREENWIDTH + r.viewwindowx + xx) as usize;
        let byte = |i: i32| -> u8 { if i < 0 { 0 } else { src.get(i as usize).copied().unwrap_or(0) } };
        let fracstep = dc.iscale;
        let mut frac = dc.texturemid.wrapping_add((yl - r.centery).wrapping_mul(fracstep));
        let mut y = yl;
        for _ in 0..=count {
            match func {
                ColFunc::Base => {
                    let v = colormaps[dc.colormap + byte((frac >> FRACBITS) & 127) as usize];
                    screen[at(y, x)] = v;
                    if low {
                        screen[at(y, x + 1)] = v;
                    }
                }
                ColFunc::Translated => {
                    let t = translations[dc_translation + byte(frac >> FRACBITS) as usize];
                    let v = colormaps[dc.colormap + t as usize];
                    screen[at(y, x)] = v;
                    if low {
                        screen[at(y, x + 1)] = v;
                    }
                }
                ColFunc::Fuzz => {
                    let off = FUZZOFFSET[*fuzzpos] * SCREENWIDTH;
                    let d = at(y, x) as i64;
                    let s = screen[(d + i64::from(off)) as usize];
                    screen[d as usize] = colormaps[6 * 256 + s as usize];
                    if low {
                        let d2 = at(y, x + 1) as i64;
                        let s2 = screen[(d2 + i64::from(off)) as usize];
                        screen[d2 as usize] = colormaps[6 * 256 + s2 as usize];
                    }
                    *fuzzpos += 1;
                    if *fuzzpos == FUZZOFFSET.len() {
                        *fuzzpos = 0;
                    }
                }
            }
            y += 1;
            frac = frac.wrapping_add(fracstep);
        }
        Ok(())
    }

    fn ctx(&self) -> DrawCtx {
        DrawCtx {
            detailshift: self.vs.detailshift,
            viewheight: self.vs.viewheight,
            viewwindowx: self.vx.viewwindowx,
            viewwindowy: self.vx.viewwindowy,
            centery: self.vs.centery,
        }
    }

    // ------------------------------------------------------------ planes

    /// `R_ClearPlanes`.
    fn clear_planes(&mut self) {
        for i in 0..self.vs.viewwidth as usize {
            self.floorclip[i] = self.vs.viewheight as i16;
            self.ceilingclip[i] = -1;
        }
        self.lastvisplane = 0;
        self.lastopening = 0;
        self.cachedheight = [0; SCREENHEIGHT as usize];
        let angle = (self.viewangle.wrapping_sub(ANG90) >> ANGLETOFINESHIFT) as usize;
        self.basexscale = fixed_div(finecosine(angle), self.vs.centerxfrac);
        self.baseyscale = fixed_div(finesine(angle), self.vs.centerxfrac).wrapping_neg();
    }

    fn plane_slot(&mut self, i: usize) -> &mut Visplane {
        while self.visplanes.len() <= i {
            self.visplanes.push(Visplane::default());
        }
        &mut self.visplanes[i]
    }

    /// `R_FindPlane`.
    fn find_plane(&mut self, mut height: Fixed, picnum: i32, mut lightlevel: i32) -> Res<usize> {
        if picnum == self.skyflatnum {
            height = 0;
            lightlevel = 0;
        }
        for i in 0..self.lastvisplane {
            let p = &self.visplanes[i];
            if height == p.height && picnum == p.picnum && lightlevel == p.lightlevel {
                return Ok(i);
            }
        }
        if self.lastvisplane == MAXVISPLANES {
            return Err(rerr("R_FindPlane: no more visplanes".into()));
        }
        let i = self.lastvisplane;
        self.lastvisplane += 1;
        let p = self.plane_slot(i);
        p.height = height;
        p.picnum = picnum;
        p.lightlevel = lightlevel;
        p.minx = SCREENWIDTH;
        p.maxx = -1;
        p.top[1..321].fill(0xff);
        Ok(i)
    }

    /// `R_CheckPlane`.
    fn check_plane(&mut self, pl: usize, start: i32, stop: i32) -> usize {
        let p = &self.visplanes[pl];
        let (intrl, unionl) = if start < p.minx { (p.minx, start) } else { (start, p.minx) };
        let (intrh, unionh) = if stop > p.maxx { (p.maxx, stop) } else { (stop, p.maxx) };
        let mut x = intrl;
        while x <= intrh {
            if p.top[(x + 1) as usize] != 0xff {
                break;
            }
            x += 1;
        }
        if x > intrh {
            let p = &mut self.visplanes[pl];
            p.minx = unionl;
            p.maxx = unionh;
            return pl;
        }
        let (h, pic, ll) = (p.height, p.picnum, p.lightlevel);
        let i = self.lastvisplane;
        self.lastvisplane += 1;
        let np = self.plane_slot(i);
        np.height = h;
        np.picnum = pic;
        np.lightlevel = ll;
        np.minx = start;
        np.maxx = stop;
        np.top[1..321].fill(0xff);
        i
    }

    /// `R_MapPlane` + `R_DrawSpan`/`R_DrawSpanLow`.
    fn map_plane(&mut self, y: i32, x1: i32, x2: i32, flat: &[u8], colormaps: &[u8]) -> Res<()> {
        if x2 < x1 || x1 < 0 || x2 >= self.vs.viewwidth || y > self.vs.viewheight {
            return Err(rerr(format!("R_MapPlane: {x1}, {x2} at {y}")));
        }
        let yu = y as usize;
        let (distance, xstep, ystep);
        if self.planeheight != self.cachedheight[yu] {
            self.cachedheight[yu] = self.planeheight;
            distance = fixed_mul(self.planeheight, self.vx.yslope[yu]);
            self.cacheddistance[yu] = distance;
            xstep = fixed_mul(distance, self.basexscale);
            self.cachedxstep[yu] = xstep;
            ystep = fixed_mul(distance, self.baseyscale);
            self.cachedystep[yu] = ystep;
        } else {
            distance = self.cacheddistance[yu];
            xstep = self.cachedxstep[yu];
            ystep = self.cachedystep[yu];
        }
        let length = fixed_mul(distance, self.vx.distscale[x1 as usize]);
        let angle = (self.viewangle.wrapping_add(self.vs.xtoviewangle[x1 as usize]) >> ANGLETOFINESHIFT) as usize;
        let xfrac = self.viewx.wrapping_add(fixed_mul(finecosine(angle), length));
        let yfrac = self.viewy.wrapping_neg().wrapping_sub(fixed_mul(finesine(angle), length));
        let colormap = match self.fixedcolormap {
            Some(f) => f,
            None => {
                let mut index = (distance >> LIGHTZSHIFT) as u32 as usize;
                if index >= MAXLIGHTZ {
                    index = MAXLIGHTZ - 1;
                }
                self.zlight[self.planezlight][index]
            }
        };
        // R_DrawSpan / R_DrawSpanLow
        let low = self.vs.detailshift != 0;
        let (mut sx1, sx2) = (x1, x2);
        if sx2 < sx1 || sx1 < 0 || (!low && sx2 >= SCREENWIDTH) || y as u32 > SCREENHEIGHT as u32 {
            return Err(rerr(format!("R_DrawSpan: {sx1} to {sx2} at {y}")));
        }
        if low && sx2 >= SCREENWIDTH {
            return Err(rerr(format!("R_DrawSpan: {sx1} to {sx2} at {y}")));
        }
        let mut position: u32 = (((xfrac << 10) as u32) & 0xffff_0000) | (((yfrac >> 6) as u32) & 0x0000_ffff);
        let step: u32 = (((xstep << 10) as u32) & 0xffff_0000) | (((ystep >> 6) as u32) & 0x0000_ffff);
        let count = sx2 - sx1;
        if low {
            sx1 <<= 1;
        }
        let mut d = self.dest(sx1, y);
        for _ in 0..=count {
            let ytemp = (position >> 4) & 0x0fc0;
            let xtemp = position >> 26;
            let spot = (xtemp | ytemp) as usize;
            let v = colormaps[colormap + flat.get(spot).copied().unwrap_or(0) as usize];
            self.screen[d] = v;
            d += 1;
            if low {
                self.screen[d] = v;
                d += 1;
            }
            position = position.wrapping_add(step);
        }
        Ok(())
    }

    /// `R_MakeSpans`.
    fn make_spans(&mut self, x: i32, mut t1: i32, mut b1: i32, mut t2: i32, mut b2: i32, flat: &[u8], cm: &[u8]) -> Res<()> {
        while t1 < t2 && t1 <= b1 {
            let s = self.spanstart[t1 as usize];
            self.map_plane(t1, s, x - 1, flat, cm)?;
            t1 += 1;
        }
        while b1 > b2 && b1 >= t1 {
            let s = self.spanstart[b1 as usize];
            self.map_plane(b1, s, x - 1, flat, cm)?;
            b1 -= 1;
        }
        while t2 < t1 && t2 <= b2 {
            self.spanstart[t2 as usize] = x;
            t2 += 1;
        }
        while b2 > b1 && b2 >= t2 {
            self.spanstart[b2 as usize] = x;
            b2 -= 1;
        }
        Ok(())
    }

    /// `R_DrawPlanes`.
    fn draw_planes(&mut self, rd: &mut RenderData, wad: &mut Wad) -> Res<()> {
        if self.drawsegs.len() > MAXDRAWSEGS {
            return Err(rerr(format!("R_DrawPlanes: drawsegs overflow ({})", self.drawsegs.len())));
        }
        if self.lastvisplane > MAXVISPLANES {
            return Err(rerr(format!("R_DrawPlanes: visplane overflow ({})", self.lastvisplane)));
        }
        if self.lastopening > MAXOPENINGS as isize {
            return Err(rerr(format!("R_DrawPlanes: opening overflow ({})", self.lastopening)));
        }
        let colormaps = std::mem::take(&mut rd.colormaps);
        let r = self.draw_planes_inner(rd, wad, &colormaps);
        rd.colormaps = colormaps;
        r
    }

    fn draw_planes_inner(&mut self, rd: &mut RenderData, wad: &mut Wad, colormaps: &[u8]) -> Res<()> {
        for pi in 0..self.lastvisplane {
            let (minx, maxx, picnum) = {
                let p = &self.visplanes[pi];
                (p.minx, p.maxx, p.picnum)
            };
            if minx > maxx {
                continue;
            }
            if picnum == self.skyflatnum {
                let dc_iscale = self.vx.pspriteiscale >> self.vs.detailshift;
                let texturemid = 100 * FRACUNIT; // skytexturemid
                for x in minx..=maxx {
                    let (yl, yh) = {
                        let p = &self.visplanes[pi];
                        (i32::from(p.top[(x + 1) as usize]), i32::from(p.bottom[(x + 1) as usize]))
                    };
                    if yl <= yh {
                        let angle = (self.viewangle.wrapping_add(self.vs.xtoviewangle[x as usize]) >> ANGLETOSKYSHIFT) as i32;
                        let c = self.get_column(rd, wad, self.skytexture as usize, angle)?;
                        let src = Self::column_slice(&self.lumps, rd, c);
                        let dc = Dc { x, yl, yh, iscale: dc_iscale, texturemid, colormap: 0 };
                        let ctx = self.ctx();
                        Self::draw_column(
                            &mut self.screen,
                            &ctx,
                            &dc,
                            src,
                            colormaps,
                            ColFunc::Base,
                            &mut self.fuzzpos,
                            &self.translations,
                            0,
                        )?;
                    }
                }
                continue;
            }
            let lumpnum = rd.firstflat + rd.flattranslation[picnum as usize];
            self.ensure_lump(wad, lumpnum)?;
            let flat = self.lumps.get(&lumpnum).cloned().unwrap_or_default();
            let (height, lightlevel) = {
                let p = &self.visplanes[pi];
                (p.height, p.lightlevel)
            };
            self.planeheight = height.wrapping_sub(self.viewz).wrapping_abs();
            let light = ((lightlevel >> LIGHTSEGSHIFT) + self.extralight).clamp(0, LIGHTLEVELS as i32 - 1);
            self.planezlight = light as usize;
            {
                let p = &mut self.visplanes[pi];
                p.top[(maxx + 2) as usize] = 0xff;
                p.top[minx as usize] = 0xff;
            }
            let stop = maxx + 1;
            for x in minx..=stop {
                let (t1, b1, t2, b2) = {
                    let p = &self.visplanes[pi];
                    (
                        i32::from(p.top[x as usize]),
                        i32::from(p.bottom[x as usize]),
                        i32::from(p.top[(x + 1) as usize]),
                        i32::from(p.bottom[(x + 1) as usize]),
                    )
                };
                self.make_spans(x, t1, b1, t2, b2, &flat, colormaps)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ walls

    /// `R_ScaleFromGlobalAngle`.
    fn scale_from_global_angle(&self, visangle: Angle, rw_normalangle: Angle, rw_distance: Fixed) -> Fixed {
        let anglea = ANG90.wrapping_add(visangle.wrapping_sub(self.viewangle));
        let angleb = ANG90.wrapping_add(visangle.wrapping_sub(rw_normalangle));
        let sinea = finesine((anglea >> ANGLETOFINESHIFT) as usize);
        let sineb = finesine((angleb >> ANGLETOFINESHIFT) as usize);
        let num = fixed_mul(self.vs.centerxfrac, sineb) << self.vs.detailshift;
        let den = fixed_mul(rw_distance, sinea);
        if den > num >> 16 {
            let scale = fixed_div(num, den);
            if scale > 64 * FRACUNIT {
                64 * FRACUNIT
            } else if scale < 256 {
                256
            } else {
                scale
            }
        } else {
            64 * FRACUNIT
        }
    }

    fn light_row(&self, lightlevel: i16, seg: &Seg, w: &World) -> usize {
        let mut lightnum = (i32::from(lightlevel) >> LIGHTSEGSHIFT) + self.extralight;
        let v1 = w.level.vertexes[seg.v1];
        let v2 = w.level.vertexes[seg.v2];
        if v1.y == v2.y {
            lightnum -= 1;
        } else if v1.x == v2.x {
            lightnum += 1;
        }
        lightnum.clamp(0, LIGHTLEVELS as i32 - 1) as usize
    }

    /// `R_StoreWallRange`.
    #[allow(clippy::too_many_lines)]
    fn store_wall_range(
        &mut self,
        w: &mut World,
        rd: &mut RenderData,
        wad: &mut Wad,
        curline: usize,
        frontsector: usize,
        rw_angle1: Angle,
        start: i32,
        stop: i32,
    ) -> Res<()> {
        if self.drawsegs.len() == MAXDRAWSEGS {
            return Ok(());
        }
        if start >= self.vs.viewwidth || start > stop {
            return Err(rerr(format!("Bad R_RenderWallRange: {start} to {stop}")));
        }
        let seg = w.level.segs[curline];
        let sidedef = w.level.sides[seg.sidedef];
        let linedef = seg.linedef;
        w.level.lines[linedef].flags |= ML_MAPPED;
        let lflags = w.level.lines[linedef].flags;
        let backsector = match seg.backsector {
            BackSector::Sector(b) => Some(b),
            BackSector::None => None,
            BackSector::Null => return Err(rerr("not ported yet: null back sector".into())),
        };
        let fs = w.level.sectors[frontsector].clone();

        let rw_normalangle = seg.angle.wrapping_add(ANG90);
        let mut offsetangle = (rw_normalangle.wrapping_sub(rw_angle1) as i32).wrapping_abs() as u32;
        if offsetangle > ANG90 {
            offsetangle = ANG90;
        }
        let distangle = ANG90 - offsetangle;
        let v1 = w.level.vertexes[seg.v1];
        let hyp = point_to_dist(self.viewx, self.viewy, v1.x, v1.y);
        let sineval = finesine((distangle >> ANGLETOFINESHIFT) as usize);
        let rw_distance = fixed_mul(hyp, sineval);

        let mut ds = DrawSeg {
            curline,
            x1: start,
            x2: stop,
            scale1: 0,
            scale2: 0,
            scalestep: 0,
            silhouette: 0,
            bsilheight: 0,
            tsilheight: 0,
            sprtopclip: None,
            sprbottomclip: None,
            maskedtexturecol: None,
        };
        let mut rw_x = start;
        let rw_stopx = stop + 1;
        let mut rw_scale =
            self.scale_from_global_angle(self.viewangle.wrapping_add(self.vs.xtoviewangle[start as usize]), rw_normalangle, rw_distance);
        ds.scale1 = rw_scale;
        let mut rw_scalestep = 0;
        if stop > start {
            ds.scale2 = self.scale_from_global_angle(
                self.viewangle.wrapping_add(self.vs.xtoviewangle[stop as usize]),
                rw_normalangle,
                rw_distance,
            );
            rw_scalestep = (ds.scale2.wrapping_sub(rw_scale)) / (stop - start);
            ds.scalestep = rw_scalestep;
        } else {
            ds.scale2 = ds.scale1;
        }

        let mut worldtop = fs.ceilingheight.wrapping_sub(self.viewz);
        let mut worldbottom = fs.floorheight.wrapping_sub(self.viewz);
        let mut midtexture = 0;
        let mut toptexture = 0;
        let mut bottomtexture = 0;
        let mut maskedtexture = false;
        let mut markfloor;
        let mut markceiling;
        let mut rw_midtexturemid = 0;
        let mut worldhigh = 0;
        let mut worldlow = 0;
        let mut maskedtexturecol: isize = 0;

        if let Some(bsi) = backsector {
            let bs = w.level.sectors[bsi].clone();
            ds.sprtopclip = None;
            ds.sprbottomclip = None;
            ds.silhouette = 0;
            if fs.floorheight > bs.floorheight {
                ds.silhouette = SIL_BOTTOM;
                ds.bsilheight = fs.floorheight;
            } else if bs.floorheight > self.viewz {
                ds.silhouette = SIL_BOTTOM;
                ds.bsilheight = i32::MAX;
            }
            if fs.ceilingheight < bs.ceilingheight {
                ds.silhouette |= SIL_TOP;
                ds.tsilheight = fs.ceilingheight;
            } else if bs.ceilingheight < self.viewz {
                ds.silhouette |= SIL_TOP;
                ds.tsilheight = i32::MIN;
            }
            if bs.ceilingheight <= fs.floorheight {
                ds.sprbottomclip = Some(ClipArr::NegOne);
                ds.bsilheight = i32::MAX;
                ds.silhouette |= SIL_BOTTOM;
            }
            if bs.floorheight >= fs.ceilingheight {
                ds.sprtopclip = Some(ClipArr::ScreenHeight);
                ds.tsilheight = i32::MIN;
                ds.silhouette |= SIL_TOP;
            }
            worldhigh = bs.ceilingheight.wrapping_sub(self.viewz);
            worldlow = bs.floorheight.wrapping_sub(self.viewz);
            if i32::from(fs.ceilingpic) == self.skyflatnum && i32::from(bs.ceilingpic) == self.skyflatnum {
                worldtop = worldhigh;
            }
            markfloor = worldlow != worldbottom || bs.floorpic != fs.floorpic || bs.lightlevel != fs.lightlevel;
            markceiling = worldhigh != worldtop || bs.ceilingpic != fs.ceilingpic || bs.lightlevel != fs.lightlevel;
            if bs.ceilingheight <= fs.floorheight || bs.floorheight >= fs.ceilingheight {
                markceiling = true;
                markfloor = true;
            }
            if worldhigh < worldtop {
                toptexture = rd.texturetranslation[sidedef.toptexture as usize];
                if lflags & ML_DONTPEGTOP != 0 {
                    self.rw_toptexturemid = worldtop;
                } else {
                    let vtop = bs.ceilingheight.wrapping_add(rd.textureheight[sidedef.toptexture as usize]);
                    self.rw_toptexturemid = vtop.wrapping_sub(self.viewz);
                }
            }
            if worldlow > worldbottom {
                bottomtexture = rd.texturetranslation[sidedef.bottomtexture as usize];
                if lflags & ML_DONTPEGBOTTOM != 0 {
                    self.rw_bottomtexturemid = worldtop;
                } else {
                    self.rw_bottomtexturemid = worldlow;
                }
            }
            self.rw_toptexturemid = self.rw_toptexturemid.wrapping_add(sidedef.rowoffset);
            self.rw_bottomtexturemid = self.rw_bottomtexturemid.wrapping_add(sidedef.rowoffset);
            if sidedef.midtexture != 0 {
                maskedtexture = true;
                maskedtexturecol = self.lastopening - rw_x as isize;
                ds.maskedtexturecol = Some(maskedtexturecol);
                self.lastopening += (rw_stopx - rw_x) as isize;
            }
        } else {
            midtexture = rd.texturetranslation[sidedef.midtexture as usize];
            markfloor = true;
            markceiling = true;
            if lflags & ML_DONTPEGBOTTOM != 0 {
                let vtop = fs.floorheight.wrapping_add(rd.textureheight[sidedef.midtexture as usize]);
                rw_midtexturemid = vtop.wrapping_sub(self.viewz);
            } else {
                rw_midtexturemid = worldtop;
            }
            rw_midtexturemid = rw_midtexturemid.wrapping_add(sidedef.rowoffset);
            ds.silhouette = SIL_TOP | SIL_BOTTOM;
            ds.sprtopclip = Some(ClipArr::ScreenHeight);
            ds.sprbottomclip = Some(ClipArr::NegOne);
            ds.bsilheight = i32::MAX;
            ds.tsilheight = i32::MIN;
        }

        let segtextured = midtexture != 0 || toptexture != 0 || bottomtexture != 0 || maskedtexture;
        let mut rw_offset = 0;
        let mut rw_centerangle = 0;
        if segtextured {
            let mut offsetangle = rw_normalangle.wrapping_sub(rw_angle1);
            if offsetangle > ANG180 {
                offsetangle = offsetangle.wrapping_neg();
            }
            if offsetangle > ANG90 {
                offsetangle = ANG90;
            }
            let sineval = finesine((offsetangle >> ANGLETOFINESHIFT) as usize);
            rw_offset = fixed_mul(hyp, sineval);
            if rw_normalangle.wrapping_sub(rw_angle1) < ANG180 {
                rw_offset = rw_offset.wrapping_neg();
            }
            rw_offset = rw_offset.wrapping_add(sidedef.textureoffset).wrapping_add(seg.offset);
            rw_centerangle = ANG90.wrapping_add(self.viewangle).wrapping_sub(rw_normalangle);
            if self.fixedcolormap.is_none() {
                self.walllights = Some(self.light_row(fs.lightlevel, &seg, w));
            }
        }
        if fs.floorheight >= self.viewz {
            markfloor = false;
        }
        if fs.ceilingheight <= self.viewz && i32::from(fs.ceilingpic) != self.skyflatnum {
            markceiling = false;
        }
        worldtop >>= 4;
        worldbottom >>= 4;
        let topstep = fixed_mul(rw_scalestep, worldtop).wrapping_neg();
        let mut topfrac = (self.vs.centeryfrac >> 4).wrapping_sub(fixed_mul(worldtop, rw_scale));
        let bottomstep = fixed_mul(rw_scalestep, worldbottom).wrapping_neg();
        let mut bottomfrac = (self.vs.centeryfrac >> 4).wrapping_sub(fixed_mul(worldbottom, rw_scale));
        if backsector.is_some() {
            worldhigh >>= 4;
            worldlow >>= 4;
            if worldhigh < worldtop {
                self.pixhigh = (self.vs.centeryfrac >> 4).wrapping_sub(fixed_mul(worldhigh, rw_scale));
                self.pixhighstep = fixed_mul(rw_scalestep, worldhigh).wrapping_neg();
            }
            if worldlow > worldbottom {
                self.pixlow = (self.vs.centeryfrac >> 4).wrapping_sub(fixed_mul(worldlow, rw_scale));
                self.pixlowstep = fixed_mul(rw_scalestep, worldlow).wrapping_neg();
            }
        }
        if markceiling {
            if let Some(cp) = self.ceilingplane {
                self.ceilingplane = Some(self.check_plane(cp, rw_x, rw_stopx - 1));
            }
        }
        if markfloor {
            if let Some(fp) = self.floorplane {
                self.floorplane = Some(self.check_plane(fp, rw_x, rw_stopx - 1));
            }
        }

        // R_RenderSegLoop
        let colormaps = std::mem::take(&mut rd.colormaps);
        let res = (|| -> Res<()> {
            while rw_x < rw_stopx {
                let xi = rw_x as usize;
                let mut yl = (topfrac.wrapping_add(HEIGHTUNIT - 1)) >> HEIGHTBITS;
                if yl < i32::from(self.ceilingclip[xi]) + 1 {
                    yl = i32::from(self.ceilingclip[xi]) + 1;
                }
                if markceiling {
                    let top = i32::from(self.ceilingclip[xi]) + 1;
                    let mut bottom = yl - 1;
                    if bottom >= i32::from(self.floorclip[xi]) {
                        bottom = i32::from(self.floorclip[xi]) - 1;
                    }
                    if top <= bottom {
                        let cp = self.ceilingplane.ok_or_else(|| rerr("R_RenderSegLoop: no ceiling plane".into()))?;
                        let p = &mut self.visplanes[cp];
                        p.top[xi + 1] = top as u8;
                        p.bottom[xi + 1] = bottom as u8;
                    }
                }
                let mut yh = bottomfrac >> HEIGHTBITS;
                if yh >= i32::from(self.floorclip[xi]) {
                    yh = i32::from(self.floorclip[xi]) - 1;
                }
                if markfloor {
                    let mut top = yh + 1;
                    let bottom = i32::from(self.floorclip[xi]) - 1;
                    if top <= i32::from(self.ceilingclip[xi]) {
                        top = i32::from(self.ceilingclip[xi]) + 1;
                    }
                    if top <= bottom {
                        let fp = self.floorplane.ok_or_else(|| rerr("R_RenderSegLoop: no floor plane".into()))?;
                        let p = &mut self.visplanes[fp];
                        p.top[xi + 1] = top as u8;
                        p.bottom[xi + 1] = bottom as u8;
                    }
                }
                let mut texturecolumn = 0;
                let mut dc_colormap = 0;
                let mut dc_iscale = 0;
                if segtextured {
                    let angle = (rw_centerangle.wrapping_add(self.vs.xtoviewangle[xi]) >> ANGLETOFINESHIFT) as usize;
                    // A wall seen nearly edge-on gives an angle of 4096..8191,
                    // past the end of finetangent: the C then reads whatever
                    // the linker put after the table (issue #16). Read it
                    // wrapped, as the math op of the harness does.
                    texturecolumn = rw_offset.wrapping_sub(fixed_mul(FINETANGENT[angle & 4095], rw_distance));
                    texturecolumn >>= FRACBITS;
                    let mut index = (rw_scale >> LIGHTSCALESHIFT) as u32 as usize;
                    if index >= MAXLIGHTSCALE {
                        index = MAXLIGHTSCALE - 1;
                    }
                    dc_colormap = match self.walllights {
                        Some(row) => self.vx.scalelight[row][index],
                        None => self.scalelightfixed,
                    };
                    if rw_scale == 0 {
                        return Err(rerr("division by zero (rw_scale)".into()));
                    }
                    dc_iscale = (0xffff_ffffu32 / (rw_scale as u32)) as i32;
                }
                let ctx = self.ctx();
                if midtexture != 0 {
                    let c = self.get_column(rd, wad, midtexture as usize, texturecolumn)?;
                    let src = Self::column_slice(&self.lumps, rd, c);
                    let dc = Dc { x: rw_x, yl, yh, iscale: dc_iscale, texturemid: rw_midtexturemid, colormap: dc_colormap };
                    Self::draw_column(&mut self.screen, &ctx, &dc, src, &colormaps, ColFunc::Base, &mut self.fuzzpos, &self.translations, 0)?;
                    self.ceilingclip[xi] = self.vs.viewheight as i16;
                    self.floorclip[xi] = -1;
                } else {
                    if toptexture != 0 {
                        let mut mid = self.pixhigh >> HEIGHTBITS;
                        self.pixhigh = self.pixhigh.wrapping_add(self.pixhighstep);
                        if mid >= i32::from(self.floorclip[xi]) {
                            mid = i32::from(self.floorclip[xi]) - 1;
                        }
                        if mid >= yl {
                            let c = self.get_column(rd, wad, toptexture as usize, texturecolumn)?;
                            let src = Self::column_slice(&self.lumps, rd, c);
                            let dc = Dc {
                                x: rw_x,
                                yl,
                                yh: mid,
                                iscale: dc_iscale,
                                texturemid: self.rw_toptexturemid,
                                colormap: dc_colormap,
                            };
                            Self::draw_column(&mut self.screen, &ctx, &dc, src, &colormaps, ColFunc::Base, &mut self.fuzzpos, &self.translations, 0)?;
                            self.ceilingclip[xi] = mid as i16;
                        } else {
                            self.ceilingclip[xi] = (yl - 1) as i16;
                        }
                    } else if markceiling {
                        self.ceilingclip[xi] = (yl - 1) as i16;
                    }
                    if bottomtexture != 0 {
                        let mut mid = (self.pixlow.wrapping_add(HEIGHTUNIT - 1)) >> HEIGHTBITS;
                        self.pixlow = self.pixlow.wrapping_add(self.pixlowstep);
                        if mid <= i32::from(self.ceilingclip[xi]) {
                            mid = i32::from(self.ceilingclip[xi]) + 1;
                        }
                        if mid <= yh {
                            let c = self.get_column(rd, wad, bottomtexture as usize, texturecolumn)?;
                            let src = Self::column_slice(&self.lumps, rd, c);
                            let dc = Dc {
                                x: rw_x,
                                yl: mid,
                                yh,
                                iscale: dc_iscale,
                                texturemid: self.rw_bottomtexturemid,
                                colormap: dc_colormap,
                            };
                            Self::draw_column(&mut self.screen, &ctx, &dc, src, &colormaps, ColFunc::Base, &mut self.fuzzpos, &self.translations, 0)?;
                            self.floorclip[xi] = mid as i16;
                        } else {
                            self.floorclip[xi] = (yh + 1) as i16;
                        }
                    } else if markfloor {
                        self.floorclip[xi] = (yh + 1) as i16;
                    }
                    if maskedtexture {
                        let k = maskedtexturecol + rw_x as isize;
                        self.set_opening(k, texturecolumn as i16);
                    }
                }
                rw_scale = rw_scale.wrapping_add(rw_scalestep);
                topfrac = topfrac.wrapping_add(topstep);
                bottomfrac = bottomfrac.wrapping_add(bottomstep);
                rw_x += 1;
            }
            Ok(())
        })();
        rd.colormaps = colormaps;
        res?;

        if (ds.silhouette & SIL_TOP != 0 || maskedtexture) && ds.sprtopclip.is_none() {
            for k in 0..(rw_stopx - start) {
                let v = self.ceilingclip[(start + k) as usize];
                self.set_opening(self.lastopening + k as isize, v);
            }
            ds.sprtopclip = Some(ClipArr::Openings(self.lastopening - start as isize));
            self.lastopening += (rw_stopx - start) as isize;
        }
        if (ds.silhouette & SIL_BOTTOM != 0 || maskedtexture) && ds.sprbottomclip.is_none() {
            for k in 0..(rw_stopx - start) {
                let v = self.floorclip[(start + k) as usize];
                self.set_opening(self.lastopening + k as isize, v);
            }
            ds.sprbottomclip = Some(ClipArr::Openings(self.lastopening - start as isize));
            self.lastopening += (rw_stopx - start) as isize;
        }
        if maskedtexture && ds.silhouette & SIL_TOP == 0 {
            ds.silhouette |= SIL_TOP;
            ds.tsilheight = i32::MIN;
        }
        if maskedtexture && ds.silhouette & SIL_BOTTOM == 0 {
            ds.silhouette |= SIL_BOTTOM;
            ds.bsilheight = i32::MAX;
        }
        self.drawsegs.push(ds);
        Ok(())
    }

    fn set_opening(&mut self, k: isize, v: i16) {
        if k >= 0 {
            let k = k as usize;
            if k >= self.openings.len() {
                self.openings.resize(k + 1, 0);
            }
            self.openings[k] = v;
        }
    }

    fn opening(&self, k: isize) -> i16 {
        if k < 0 {
            return 0;
        }
        self.openings.get(k as usize).copied().unwrap_or(0)
    }

    fn clip_value(&self, a: ClipArr, x: i32) -> i16 {
        match a {
            ClipArr::ScreenHeight => self.vs.viewheight as i16,
            ClipArr::NegOne => -1,
            ClipArr::Openings(base) => self.opening(base + x as isize),
            ClipArr::ClipBot => self.clipbot[x as usize],
            ClipArr::ClipTop => self.cliptop[x as usize],
        }
    }

    // ------------------------------------------------------------ bsp

    /// `R_ClipSolidWallSegment`.
    fn clip_solid(&mut self, w: &mut World, rd: &mut RenderData, wad: &mut Wad, seg: usize, fsec: usize, a1: Angle, first: i32, last: i32) -> Res<()> {
        let mut start = 0;
        while self.solidsegs[start].1 < first - 1 {
            start += 1;
        }
        if first < self.solidsegs[start].0 {
            if last < self.solidsegs[start].0 - 1 {
                self.store_wall_range(w, rd, wad, seg, fsec, a1, first, last)?;
                self.solidsegs.insert(start, (first, last));
                return Ok(());
            }
            let sf = self.solidsegs[start].0;
            self.store_wall_range(w, rd, wad, seg, fsec, a1, first, sf - 1)?;
            self.solidsegs[start].0 = first;
        }
        if last <= self.solidsegs[start].1 {
            return Ok(());
        }
        let mut next = start;
        let mut crunch = false;
        while last >= self.solidsegs[next + 1].0 - 1 {
            let (a, b) = (self.solidsegs[next].1 + 1, self.solidsegs[next + 1].0 - 1);
            self.store_wall_range(w, rd, wad, seg, fsec, a1, a, b)?;
            next += 1;
            if last <= self.solidsegs[next].1 {
                self.solidsegs[start].1 = self.solidsegs[next].1;
                crunch = true;
                break;
            }
        }
        if !crunch {
            let a = self.solidsegs[next].1 + 1;
            self.store_wall_range(w, rd, wad, seg, fsec, a1, a, last)?;
            self.solidsegs[start].1 = last;
        }
        if next == start {
            return Ok(());
        }
        self.solidsegs.drain(start + 1..=next);
        Ok(())
    }

    /// `R_ClipPassWallSegment`.
    fn clip_pass(&mut self, w: &mut World, rd: &mut RenderData, wad: &mut Wad, seg: usize, fsec: usize, a1: Angle, first: i32, last: i32) -> Res<()> {
        let mut start = 0;
        while self.solidsegs[start].1 < first - 1 {
            start += 1;
        }
        if first < self.solidsegs[start].0 {
            if last < self.solidsegs[start].0 - 1 {
                return self.store_wall_range(w, rd, wad, seg, fsec, a1, first, last);
            }
            let sf = self.solidsegs[start].0;
            self.store_wall_range(w, rd, wad, seg, fsec, a1, first, sf - 1)?;
        }
        if last <= self.solidsegs[start].1 {
            return Ok(());
        }
        while last >= self.solidsegs[start + 1].0 - 1 {
            let (a, b) = (self.solidsegs[start].1 + 1, self.solidsegs[start + 1].0 - 1);
            self.store_wall_range(w, rd, wad, seg, fsec, a1, a, b)?;
            start += 1;
            if last <= self.solidsegs[start].1 {
                return Ok(());
            }
        }
        let a = self.solidsegs[start].1 + 1;
        self.store_wall_range(w, rd, wad, seg, fsec, a1, a, last)
    }

    /// `R_AddLine`.
    fn add_line(&mut self, w: &mut World, rd: &mut RenderData, wad: &mut Wad, segi: usize, frontsector: usize) -> Res<()> {
        let seg = w.level.segs[segi];
        let v1 = w.level.vertexes[seg.v1];
        let v2 = w.level.vertexes[seg.v2];
        let mut angle1 = point_to_angle(self.viewx, self.viewy, v1.x, v1.y);
        let mut angle2 = point_to_angle(self.viewx, self.viewy, v2.x, v2.y);
        let span = angle1.wrapping_sub(angle2);
        if span >= ANG180 {
            return Ok(());
        }
        let rw_angle1 = angle1;
        angle1 = angle1.wrapping_sub(self.viewangle);
        angle2 = angle2.wrapping_sub(self.viewangle);
        let clipangle = self.vs.clipangle;
        let mut tspan = angle1.wrapping_add(clipangle);
        if tspan > clipangle.wrapping_mul(2) {
            tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
            if tspan >= span {
                return Ok(());
            }
            angle1 = clipangle;
        }
        tspan = clipangle.wrapping_sub(angle2);
        if tspan > clipangle.wrapping_mul(2) {
            tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
            if tspan >= span {
                return Ok(());
            }
            angle2 = clipangle.wrapping_neg();
        }
        let a1 = (angle1.wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;
        let a2 = (angle2.wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;
        let x1 = self.vs.viewangletox[a1];
        let x2 = self.vs.viewangletox[a2];
        if x1 == x2 {
            return Ok(());
        }
        let back = match seg.backsector {
            BackSector::None => return self.clip_solid(w, rd, wad, segi, frontsector, rw_angle1, x1, x2 - 1),
            BackSector::Sector(b) => b,
            BackSector::Null => return Err(rerr("not ported yet: R_AddLine null backsector".into())),
        };
        let (bs, fs) = (&w.level.sectors[back], &w.level.sectors[frontsector]);
        if bs.ceilingheight <= fs.floorheight || bs.floorheight >= fs.ceilingheight {
            return self.clip_solid(w, rd, wad, segi, frontsector, rw_angle1, x1, x2 - 1);
        }
        if bs.ceilingheight != fs.ceilingheight || bs.floorheight != fs.floorheight {
            return self.clip_pass(w, rd, wad, segi, frontsector, rw_angle1, x1, x2 - 1);
        }
        if bs.ceilingpic == fs.ceilingpic
            && bs.floorpic == fs.floorpic
            && bs.lightlevel == fs.lightlevel
            && w.level.sides[seg.sidedef].midtexture == 0
        {
            return Ok(());
        }
        self.clip_pass(w, rd, wad, segi, frontsector, rw_angle1, x1, x2 - 1)
    }

    /// `R_CheckBBox`.
    fn check_bbox(&self, bspcoord: &[Fixed; 4]) -> bool {
        const CHECKCOORD: [[usize; 4]; 12] = [
            [3, 0, 2, 1],
            [3, 0, 2, 0],
            [3, 1, 2, 0],
            [0, 0, 0, 0],
            [2, 0, 2, 1],
            [0, 0, 0, 0],
            [3, 1, 3, 0],
            [0, 0, 0, 0],
            [2, 0, 3, 1],
            [2, 1, 3, 1],
            [2, 1, 3, 0],
            [0, 0, 0, 0],
        ];
        let boxx = if self.viewx <= bspcoord[BOXLEFT] {
            0
        } else if self.viewx < bspcoord[BOXRIGHT] {
            1
        } else {
            2
        };
        let boxy = if self.viewy >= bspcoord[BOXTOP] {
            0
        } else if self.viewy > bspcoord[BOXBOTTOM] {
            1
        } else {
            2
        };
        let boxpos = (boxy << 2) + boxx;
        if boxpos == 5 {
            return true;
        }
        let c = CHECKCOORD[boxpos];
        let (x1, y1, x2, y2) = (bspcoord[c[0]], bspcoord[c[1]], bspcoord[c[2]], bspcoord[c[3]]);
        let mut angle1 = point_to_angle(self.viewx, self.viewy, x1, y1).wrapping_sub(self.viewangle);
        let mut angle2 = point_to_angle(self.viewx, self.viewy, x2, y2).wrapping_sub(self.viewangle);
        let span = angle1.wrapping_sub(angle2);
        if span >= ANG180 {
            return true;
        }
        let clipangle = self.vs.clipangle;
        let mut tspan = angle1.wrapping_add(clipangle);
        if tspan > clipangle.wrapping_mul(2) {
            tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
            if tspan >= span {
                return false;
            }
            angle1 = clipangle;
        }
        tspan = clipangle.wrapping_sub(angle2);
        if tspan > clipangle.wrapping_mul(2) {
            tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
            if tspan >= span {
                return false;
            }
            angle2 = clipangle.wrapping_neg();
        }
        let a1 = (angle1.wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;
        let a2 = (angle2.wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;
        let sx1 = self.vs.viewangletox[a1];
        let mut sx2 = self.vs.viewangletox[a2];
        if sx1 == sx2 {
            return false;
        }
        sx2 -= 1;
        let mut start = 0;
        while self.solidsegs[start].1 < sx2 {
            start += 1;
        }
        !(sx1 >= self.solidsegs[start].0 && sx2 <= self.solidsegs[start].1)
    }

    /// `R_Subsector`.
    fn subsector(&mut self, w: &mut World, rd: &mut RenderData, wad: &mut Wad, num: usize) -> Res<()> {
        if num >= w.level.subsectors.len() {
            return Err(rerr(format!("R_Subsector: ss {num} with numss = {}", w.level.subsectors.len())));
        }
        let sub = w.level.subsectors[num];
        let fsi = sub.sector;
        let fs = w.level.sectors[fsi].clone();
        self.floorplane = if fs.floorheight < self.viewz {
            Some(self.find_plane(fs.floorheight, i32::from(fs.floorpic), i32::from(fs.lightlevel))?)
        } else {
            None
        };
        self.ceilingplane = if fs.ceilingheight > self.viewz || i32::from(fs.ceilingpic) == self.skyflatnum {
            Some(self.find_plane(fs.ceilingheight, i32::from(fs.ceilingpic), i32::from(fs.lightlevel))?)
        } else {
            None
        };
        self.add_sprites(w, rd, fsi)?;
        let first = sub.firstline as u16 as usize;
        for segi in first..first + sub.numlines.max(0) as usize {
            self.add_line(w, rd, wad, segi, fsi)?;
        }
        Ok(())
    }

    /// `R_RenderBSPNode`.
    fn render_bsp_node(&mut self, w: &mut World, rd: &mut RenderData, wad: &mut Wad, bspnum: i32) -> Res<()> {
        if bspnum & i32::from(NF_SUBSECTOR) != 0 {
            if bspnum == -1 {
                return self.subsector(w, rd, wad, 0);
            }
            return self.subsector(w, rd, wad, (bspnum & !i32::from(NF_SUBSECTOR)) as usize);
        }
        let bsp = w.level.nodes[bspnum as usize];
        let side = point_on_side(self.viewx, self.viewy, &bsp);
        self.render_bsp_node(w, rd, wad, i32::from(bsp.children[side]))?;
        if self.check_bbox(&bsp.bbox[side ^ 1]) {
            self.render_bsp_node(w, rd, wad, i32::from(bsp.children[side ^ 1]))?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ things

    /// `R_AddSprites`.
    fn add_sprites(&mut self, w: &mut World, rd: &RenderData, sec: usize) -> Res<()> {
        if w.level.sectors[sec].validcount == w.validcount {
            return Ok(());
        }
        w.level.sectors[sec].validcount = w.validcount;
        let lightnum = (i32::from(w.level.sectors[sec].lightlevel) >> LIGHTSEGSHIFT) + self.extralight;
        self.spritelights = lightnum.clamp(0, LIGHTLEVELS as i32 - 1) as usize;
        let mut t = w.level.sectors[sec].thinglist;
        while let Some(id) = t {
            self.project_sprite(w, rd, id)?;
            t = w.mo(id).snext;
        }
        Ok(())
    }

    /// `R_ProjectSprite`.
    fn project_sprite(&mut self, w: &World, rd: &RenderData, id: usize) -> Res<()> {
        let thing = w.mo(id);
        let tr_x = thing.x.wrapping_sub(self.viewx);
        let tr_y = thing.y.wrapping_sub(self.viewy);
        let gxt = fixed_mul(tr_x, self.viewcos);
        let gyt = fixed_mul(tr_y, self.viewsin).wrapping_neg();
        let tz = gxt.wrapping_sub(gyt);
        if tz < MINZ {
            return Ok(());
        }
        let xscale = fixed_div(self.vs.centerxfrac, tz);
        let gxt = fixed_mul(tr_x, self.viewsin).wrapping_neg();
        let gyt = fixed_mul(tr_y, self.viewcos);
        let mut tx = gyt.wrapping_add(gxt).wrapping_neg();
        if tx.wrapping_abs() > (tz << 2) {
            return Ok(());
        }
        if thing.sprite as u32 >= rd.sprites.len() as u32 {
            return Err(rerr(format!("R_ProjectSprite: invalid sprite number {} ", thing.sprite)));
        }
        let sprdef = &rd.sprites[thing.sprite as usize];
        if (thing.frame & FF_FRAMEMASK) >= sprdef.numframes() {
            return Err(rerr(format!("R_ProjectSprite: invalid sprite frame {} : {} ", thing.sprite, thing.frame)));
        }
        let sprframe = &sprdef.frames[(thing.frame & FF_FRAMEMASK) as usize];
        let (lump, flip) = if sprframe.rotate != 0 {
            let ang = point_to_angle(self.viewx, self.viewy, thing.x, thing.y);
            let rot = (ang.wrapping_sub(thing.angle).wrapping_add((ANG45 / 2).wrapping_mul(9)) >> 29) as usize;
            (i32::from(sprframe.lump[rot]), sprframe.flip[rot] != 0)
        } else {
            (i32::from(sprframe.lump[0]), sprframe.flip[0] != 0)
        };
        let lu = lump as usize;
        tx = tx.wrapping_sub(rd.spriteoffset[lu]);
        let x1 = (self.vs.centerxfrac.wrapping_add(fixed_mul(tx, xscale))) >> FRACBITS;
        if x1 > self.vs.viewwidth {
            return Ok(());
        }
        tx = tx.wrapping_add(rd.spritewidth[lu]);
        let x2 = ((self.vs.centerxfrac.wrapping_add(fixed_mul(tx, xscale))) >> FRACBITS) - 1;
        if x2 < 0 {
            return Ok(());
        }
        if self.vissprites.len() == MAXVISSPRITES {
            return Ok(()); // overflowsprite: never drawn
        }
        let mut vis = VisSprite {
            mobjflags: thing.flags,
            scale: xscale << self.vs.detailshift,
            gx: thing.x,
            gy: thing.y,
            gz: thing.z,
            gzt: thing.z.wrapping_add(rd.spritetopoffset[lu]),
            ..VisSprite::default()
        };
        vis.texturemid = vis.gzt.wrapping_sub(self.viewz);
        vis.x1 = if x1 < 0 { 0 } else { x1 };
        vis.x2 = if x2 >= self.vs.viewwidth { self.vs.viewwidth - 1 } else { x2 };
        let iscale = fixed_div(FRACUNIT, xscale);
        if flip {
            vis.startfrac = rd.spritewidth[lu] - 1;
            vis.xiscale = iscale.wrapping_neg();
        } else {
            vis.startfrac = 0;
            vis.xiscale = iscale;
        }
        if vis.x1 > x1 {
            vis.startfrac = vis.startfrac.wrapping_add(vis.xiscale.wrapping_mul(vis.x1 - x1));
        }
        vis.patch = lump;
        vis.colormap = if thing.flags & MF_SHADOW != 0 {
            None
        } else if let Some(f) = self.fixedcolormap {
            Some(f)
        } else if thing.frame & FF_FULLBRIGHT != 0 {
            Some(0)
        } else {
            let mut index = (xscale >> (LIGHTSCALESHIFT - self.vs.detailshift)) as u32 as usize;
            if index >= MAXLIGHTSCALE {
                index = MAXLIGHTSCALE - 1;
            }
            Some(self.vx.scalelight[self.spritelights][index])
        };
        self.vissprites.push(vis);
        Ok(())
    }

    /// `R_DrawMaskedColumn` for the column at byte `col` of `patch`.
    fn draw_masked_column(&mut self, patch: &[u8], mut col: usize, x: i32, iscale: Fixed, texturemid: Fixed, colormap: usize, colormaps: &[u8]) -> Res<()> {
        let byte = |i: usize| patch.get(i).copied().unwrap_or(0);
        let ctx = self.ctx();
        let limit = patch.len() + 256;
        while byte(col) != 0xff && col <= limit {
            let topdelta = i32::from(byte(col));
            let length = i32::from(byte(col + 1));
            let topscreen = self.sprtopscreen.wrapping_add(self.spryscale.wrapping_mul(topdelta));
            let bottomscreen = topscreen.wrapping_add(self.spryscale.wrapping_mul(length));
            let mut yl = (topscreen.wrapping_add(FRACUNIT - 1)) >> FRACBITS;
            let mut yh = (bottomscreen.wrapping_sub(1)) >> FRACBITS;
            let fc = self.mclip(self.mfloorclip, x);
            let cc = self.mclip(self.mceilingclip, x);
            if yh >= i32::from(fc) {
                yh = i32::from(fc) - 1;
            }
            if yl <= i32::from(cc) {
                yl = i32::from(cc) + 1;
            }
            if yl <= yh {
                let src = patch.get(col + 3..).unwrap_or(&[]);
                let dc = Dc { x, yl, yh, iscale, texturemid: texturemid.wrapping_sub(topdelta << FRACBITS), colormap };
                Self::draw_column(&mut self.screen, &ctx, &dc, src, colormaps, self.colfunc, &mut self.fuzzpos, &self.translations, self.dc_translation)?;
            }
            col += length as usize + 4;
        }
        Ok(())
    }

    fn mclip(&self, a: ClipArr, x: i32) -> i16 {
        self.clip_value(a, x)
    }

    /// `R_DrawVisSprite`.
    fn draw_vis_sprite(&mut self, rd: &RenderData, wad: &mut Wad, vis: &VisSprite, colormaps: &[u8]) -> Res<()> {
        let lump = vis.patch + rd.firstspritelump;
        self.ensure_lump(wad, lump)?;
        let patch = self.lumps.get(&lump).cloned().unwrap_or_default();
        let colormap;
        match vis.colormap {
            None => {
                self.colfunc = ColFunc::Fuzz;
                colormap = 0;
            }
            Some(c) => {
                colormap = c;
                if vis.mobjflags & MF_TRANSLATION != 0 {
                    self.colfunc = ColFunc::Translated;
                    self.dc_translation = (((vis.mobjflags & MF_TRANSLATION) >> (MF_TRANSSHIFT - 8)) - 256) as usize;
                }
            }
        }
        let iscale = vis.xiscale.wrapping_abs() >> self.vs.detailshift;
        let texturemid = vis.texturemid;
        let mut frac = vis.startfrac;
        self.spryscale = vis.scale;
        self.sprtopscreen = self.vs.centeryfrac.wrapping_sub(fixed_mul(texturemid, self.spryscale));
        let width = i32::from(i16::from_le_bytes([patch.first().copied().unwrap_or(0), patch.get(1).copied().unwrap_or(0)]));
        let mut x = vis.x1;
        let res = (|| -> Res<()> {
            while x <= vis.x2 {
                let texturecolumn = frac >> FRACBITS;
                if texturecolumn < 0 || texturecolumn >= width {
                    return Err(rerr("R_DrawSpriteRange: bad texturecolumn".into()));
                }
                let o = 8 + 4 * texturecolumn as usize;
                let ofs = u32::from_le_bytes([
                    patch.get(o).copied().unwrap_or(0),
                    patch.get(o + 1).copied().unwrap_or(0),
                    patch.get(o + 2).copied().unwrap_or(0),
                    patch.get(o + 3).copied().unwrap_or(0),
                ]) as usize;
                self.draw_masked_column(&patch, ofs, x, iscale, texturemid, colormap, colormaps)?;
                x += 1;
                frac = frac.wrapping_add(vis.xiscale);
            }
            Ok(())
        })();
        self.colfunc = ColFunc::Base;
        res
    }

    /// `R_RenderMaskedSegRange`.
    fn render_masked_seg_range(&mut self, w: &World, rd: &mut RenderData, wad: &mut Wad, dsi: usize, x1: i32, x2: i32, colormaps: &[u8]) -> Res<()> {
        let ds = self.drawsegs[dsi];
        let seg = w.level.segs[ds.curline];
        let fs = &w.level.sectors[seg.frontsector];
        let BackSector::Sector(bsi) = seg.backsector else {
            return Err(rerr("R_RenderMaskedSegRange: no back sector".into()));
        };
        let bs = &w.level.sectors[bsi];
        let side = w.level.sides[seg.sidedef];
        let texnum = rd.texturetranslation[side.midtexture as usize] as usize;
        let row = self.light_row(fs.lightlevel, &seg, w);
        self.walllights = Some(row);
        let Some(mtc) = ds.maskedtexturecol else { return Ok(()) };
        let rw_scalestep = ds.scalestep;
        self.spryscale = ds.scale1.wrapping_add((x1 - ds.x1).wrapping_mul(rw_scalestep));
        self.mfloorclip = ds.sprbottomclip.unwrap_or(ClipArr::ScreenHeight);
        self.mceilingclip = ds.sprtopclip.unwrap_or(ClipArr::NegOne);
        let lflags = w.level.lines[seg.linedef].flags;
        let mut texturemid = if lflags & ML_DONTPEGBOTTOM != 0 {
            let m = if fs.floorheight > bs.floorheight { fs.floorheight } else { bs.floorheight };
            m.wrapping_add(rd.textureheight[texnum]).wrapping_sub(self.viewz)
        } else {
            let m = if fs.ceilingheight < bs.ceilingheight { fs.ceilingheight } else { bs.ceilingheight };
            m.wrapping_sub(self.viewz)
        };
        texturemid = texturemid.wrapping_add(side.rowoffset);
        for x in x1..=x2 {
            let k = mtc + x as isize;
            let col = self.opening(k);
            if col != i16::MAX {
                let colormap = match self.fixedcolormap {
                    Some(f) => f,
                    None => {
                        let mut index = (self.spryscale >> LIGHTSCALESHIFT) as u32 as usize;
                        if index >= MAXLIGHTSCALE {
                            index = MAXLIGHTSCALE - 1;
                        }
                        self.vx.scalelight[row][index]
                    }
                };
                self.sprtopscreen = self.vs.centeryfrac.wrapping_sub(fixed_mul(texturemid, self.spryscale));
                if self.spryscale == 0 {
                    return Err(rerr("division by zero (spryscale)".into()));
                }
                let iscale = (0xffff_ffffu32 / (self.spryscale as u32)) as i32;
                // R_GetColumn(texnum, col) - 3: the column's post header.
                let c = self.get_column(rd, wad, texnum, i32::from(col))?;
                let (data, start): (Vec<u8>, usize) = match c.0 {
                    Column::Lump { lump, ofs } => (self.lumps.get(&lump).cloned().unwrap_or_default(), ofs as usize),
                    Column::Composite { ofs } => (rd.texturecomposite[texnum].clone().unwrap_or_default(), ofs as usize),
                };
                if start < 3 {
                    return Err(rerr("not ported yet: masked column before its data".into()));
                }
                self.draw_masked_column(&data, start - 3, x, iscale, texturemid, colormap, colormaps)?;
                self.set_opening(k, i16::MAX);
            }
            self.spryscale = self.spryscale.wrapping_add(rw_scalestep);
        }
        Ok(())
    }

    /// `R_DrawSprite`.
    fn draw_sprite(&mut self, w: &World, rd: &mut RenderData, wad: &mut Wad, spr: VisSprite, colormaps: &[u8]) -> Res<()> {
        for x in spr.x1..=spr.x2 {
            self.clipbot[x as usize] = -2;
            self.cliptop[x as usize] = -2;
        }
        let mut dsi = self.drawsegs.len();
        while dsi > 0 {
            dsi -= 1;
            let ds = self.drawsegs[dsi];
            if ds.x1 > spr.x2 || ds.x2 < spr.x1 || (ds.silhouette == 0 && ds.maskedtexturecol.is_none()) {
                continue;
            }
            let r1 = if ds.x1 < spr.x1 { spr.x1 } else { ds.x1 };
            let r2 = if ds.x2 > spr.x2 { spr.x2 } else { ds.x2 };
            let (lowscale, scale) = if ds.scale1 > ds.scale2 { (ds.scale2, ds.scale1) } else { (ds.scale1, ds.scale2) };
            if scale < spr.scale || (lowscale < spr.scale && point_on_seg_side(spr.gx, spr.gy, &w.level.segs[ds.curline], w) == 0) {
                if ds.maskedtexturecol.is_some() {
                    self.render_masked_seg_range(w, rd, wad, dsi, r1, r2, colormaps)?;
                }
                continue;
            }
            let mut silhouette = ds.silhouette;
            if spr.gz >= ds.bsilheight {
                silhouette &= !SIL_BOTTOM;
            }
            if spr.gzt <= ds.tsilheight {
                silhouette &= !SIL_TOP;
            }
            for x in r1..=r2 {
                let xi = x as usize;
                if (silhouette == 1 || silhouette == 3) && self.clipbot[xi] == -2 {
                    let Some(a) = ds.sprbottomclip else { return Err(rerr("R_DrawSprite: NULL sprbottomclip".into())) };
                    self.clipbot[xi] = self.clip_value(a, x);
                }
                if (silhouette == 2 || silhouette == 3) && self.cliptop[xi] == -2 {
                    let Some(a) = ds.sprtopclip else { return Err(rerr("R_DrawSprite: NULL sprtopclip".into())) };
                    self.cliptop[xi] = self.clip_value(a, x);
                }
            }
        }
        for x in spr.x1..=spr.x2 {
            let xi = x as usize;
            if self.clipbot[xi] == -2 {
                self.clipbot[xi] = self.vs.viewheight as i16;
            }
            if self.cliptop[xi] == -2 {
                self.cliptop[xi] = -1;
            }
        }
        self.mfloorclip = ClipArr::ClipBot;
        self.mceilingclip = ClipArr::ClipTop;
        self.draw_vis_sprite(rd, wad, &spr, colormaps)
    }

    /// `R_DrawPSprite`.
    fn draw_psprite(&mut self, w: &World, rd: &RenderData, wad: &mut Wad, psi: usize, colormaps: &[u8]) -> Res<()> {
        let p = &w.players[self.viewplayer];
        let psp = p.psprites[psi];
        let Some(st) = psp.state else { return Ok(()) };
        let state = w.states[st as usize];
        if state.sprite as u32 >= rd.sprites.len() as u32 {
            return Err(rerr(format!("R_ProjectSprite: invalid sprite number {} ", state.sprite)));
        }
        let sprdef = &rd.sprites[state.sprite as usize];
        if (state.frame & FF_FRAMEMASK) >= sprdef.numframes() {
            return Err(rerr(format!("R_ProjectSprite: invalid sprite frame {} : {} ", state.sprite, state.frame)));
        }
        let sprframe = &sprdef.frames[(state.frame & FF_FRAMEMASK) as usize];
        let lump = i32::from(sprframe.lump[0]);
        let flip = sprframe.flip[0] != 0;
        let lu = lump as usize;
        let mut tx = psp.sx.wrapping_sub(160 * FRACUNIT);
        tx = tx.wrapping_sub(rd.spriteoffset[lu]);
        let x1 = (self.vs.centerxfrac.wrapping_add(fixed_mul(tx, self.vx.pspritescale))) >> FRACBITS;
        if x1 > self.vs.viewwidth {
            return Ok(());
        }
        tx = tx.wrapping_add(rd.spritewidth[lu]);
        let x2 = ((self.vs.centerxfrac.wrapping_add(fixed_mul(tx, self.vx.pspritescale))) >> FRACBITS) - 1;
        if x2 < 0 {
            return Ok(());
        }
        let mut vis = VisSprite {
            mobjflags: 0,
            texturemid: (BASEYCENTER << FRACBITS) + FRACUNIT / 2 - psp.sy.wrapping_sub(rd.spritetopoffset[lu]),
            x1: if x1 < 0 { 0 } else { x1 },
            x2: if x2 >= self.vs.viewwidth { self.vs.viewwidth - 1 } else { x2 },
            scale: self.vx.pspritescale << self.vs.detailshift,
            ..VisSprite::default()
        };
        if flip {
            vis.xiscale = self.vx.pspriteiscale.wrapping_neg();
            vis.startfrac = rd.spritewidth[lu] - 1;
        } else {
            vis.xiscale = self.vx.pspriteiscale;
            vis.startfrac = 0;
        }
        if vis.x1 > x1 {
            vis.startfrac = vis.startfrac.wrapping_add(vis.xiscale.wrapping_mul(vis.x1 - x1));
        }
        vis.patch = lump;
        let inv = p.powers[PW_INVISIBILITY];
        vis.colormap = if inv > 4 * 32 || inv & 8 != 0 {
            None
        } else if let Some(f) = self.fixedcolormap {
            Some(f)
        } else if state.frame & FF_FULLBRIGHT != 0 {
            Some(0)
        } else {
            Some(self.vx.scalelight[self.spritelights][MAXLIGHTSCALE - 1])
        };
        self.draw_vis_sprite(rd, wad, &vis, colormaps)
    }

    /// `R_DrawMasked`.
    fn draw_masked(&mut self, w: &World, rd: &mut RenderData, wad: &mut Wad, colormaps: &[u8]) -> Res<()> {
        // R_SortVisSprites: repeatedly take the smallest scale (first one
        // on ties) from the unsorted list.
        let mut unsorted: Vec<VisSprite> = self.vissprites.clone();
        let mut sorted = Vec::with_capacity(unsorted.len());
        while !unsorted.is_empty() {
            let mut best = 0;
            let mut bestscale = i32::MAX;
            for (i, v) in unsorted.iter().enumerate() {
                if v.scale < bestscale {
                    bestscale = v.scale;
                    best = i;
                }
            }
            sorted.push(unsorted.remove(best));
        }
        for spr in sorted {
            self.draw_sprite(w, rd, wad, spr, colormaps)?;
        }
        let mut dsi = self.drawsegs.len();
        while dsi > 0 {
            dsi -= 1;
            if self.drawsegs[dsi].maskedtexturecol.is_some() {
                let (x1, x2) = (self.drawsegs[dsi].x1, self.drawsegs[dsi].x2);
                self.render_masked_seg_range(w, rd, wad, dsi, x1, x2, colormaps)?;
            }
        }
        // R_DrawPlayerSprites
        let mo = w.players[self.viewplayer].mo.ok_or_else(|| rerr("view player has no mobj".into()))?;
        let ss = w.mo(mo).subsector;
        let sec = w.level.subsectors[ss].sector;
        let lightnum = (i32::from(w.level.sectors[sec].lightlevel) >> LIGHTSEGSHIFT) + self.extralight;
        self.spritelights = lightnum.clamp(0, LIGHTLEVELS as i32 - 1) as usize;
        self.mfloorclip = ClipArr::ScreenHeight;
        self.mceilingclip = ClipArr::NegOne;
        for i in 0..w.players[self.viewplayer].psprites.len() {
            if w.players[self.viewplayer].psprites[i].state.is_some() {
                self.draw_psprite(w, rd, wad, i, colormaps)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ frame

    /// `R_RenderPlayerView` for player `pn`.
    pub fn render_player_view(&mut self, w: &mut World, rd: &mut RenderData, wad: &mut Wad, pn: usize) -> Res<()> {
        // R_SetupFrame
        self.viewplayer = pn;
        let p = &w.players[pn];
        let mo = p.mo.ok_or_else(|| rerr("view player has no mobj".into()))?;
        let m = w.mo(mo);
        self.viewx = m.x;
        self.viewy = m.y;
        self.viewangle = m.angle;
        self.extralight = p.extralight;
        self.viewz = p.viewz;
        self.viewsin = finesine((self.viewangle >> ANGLETOFINESHIFT) as usize);
        self.viewcos = finecosine((self.viewangle >> ANGLETOFINESHIFT) as usize);
        if p.fixedcolormap != 0 {
            self.fixedcolormap = Some((p.fixedcolormap * 256) as usize);
            self.scalelightfixed = (p.fixedcolormap * 256) as usize;
            self.walllights = None;
        } else {
            self.fixedcolormap = None;
        }
        w.validcount += 1;
        // R_ClearClipSegs, R_ClearDrawSegs, R_ClearPlanes, R_ClearSprites
        self.solidsegs = vec![(-0x7fff_ffff, -1), (self.vs.viewwidth, 0x7fff_ffff)];
        self.drawsegs.clear();
        self.clear_planes();
        self.vissprites.clear();
        let top = w.level.nodes.len() as i32 - 1;
        self.render_bsp_node(w, rd, wad, top)?;
        self.draw_planes(rd, wad)?;
        let colormaps = std::mem::take(&mut rd.colormaps);
        let r = self.draw_masked(w, rd, wad, &colormaps);
        rd.colormaps = colormaps;
        r
    }
}

/// The view geometry a column drawer needs.
struct DrawCtx {
    detailshift: i32,
    viewheight: i32,
    viewwindowx: i32,
    viewwindowy: i32,
    centery: i32,
}

/// `R_PointOnSegSide`.
fn point_on_seg_side(x: Fixed, y: Fixed, line: &Seg, w: &World) -> i32 {
    let v1 = w.level.vertexes[line.v1];
    let v2 = w.level.vertexes[line.v2];
    let (lx, ly) = (v1.x, v1.y);
    let ldx = v2.x.wrapping_sub(lx);
    let ldy = v2.y.wrapping_sub(ly);
    if ldx == 0 {
        if x <= lx {
            return i32::from(ldy > 0);
        }
        return i32::from(ldy < 0);
    }
    if ldy == 0 {
        if y <= ly {
            return i32::from(ldx < 0);
        }
        return i32::from(ldx > 0);
    }
    let dx = x.wrapping_sub(lx);
    let dy = y.wrapping_sub(ly);
    if (ldy ^ ldx ^ dx ^ dy) as u32 & 0x8000_0000 != 0 {
        if (ldy ^ dx) as u32 & 0x8000_0000 != 0 {
            return 1;
        }
        return 0;
    }
    let left = fixed_mul(ldy >> FRACBITS, dx);
    let right = fixed_mul(dy, ldx >> FRACBITS);
    if right < left {
        0
    } else {
        1
    }
}

/// `anim_t`.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub istexture: bool,
    pub picnum: i32,
    pub basepic: i32,
    pub numpics: i32,
    pub speed: i32,
}

/// `animdefs[]` of p_spec.c: (istexture, endname, startname, speed).
const ANIMDEFS: [(bool, &[u8], &[u8], i32); 22] = [
    (false, b"NUKAGE3", b"NUKAGE1", 8),
    (false, b"FWATER4", b"FWATER1", 8),
    (false, b"SWATER4", b"SWATER1", 8),
    (false, b"LAVA4", b"LAVA1", 8),
    (false, b"BLOOD3", b"BLOOD1", 8),
    (false, b"RROCK08", b"RROCK05", 8),
    (false, b"SLIME04", b"SLIME01", 8),
    (false, b"SLIME08", b"SLIME05", 8),
    (false, b"SLIME12", b"SLIME09", 8),
    (true, b"BLODGR4", b"BLODGR1", 8),
    (true, b"SLADRIP3", b"SLADRIP1", 8),
    (true, b"BLODRIP4", b"BLODRIP1", 8),
    (true, b"FIREWALL", b"FIREWALA", 8),
    (true, b"GSTFONT3", b"GSTFONT1", 8),
    (true, b"FIRELAVA", b"FIRELAV3", 8),
    (true, b"FIREMAG3", b"FIREMAG1", 8),
    (true, b"FIREBLU2", b"FIREBLU1", 8),
    (true, b"ROCKRED3", b"ROCKRED1", 8),
    (true, b"BFALL4", b"BFALL1", 8),
    (true, b"SFALL4", b"SFALL1", 8),
    (true, b"WFALL4", b"WFALL1", 8),
    (true, b"DBRAIN4", b"DBRAIN1", 8),
];

/// `P_InitPicAnims`.
pub fn init_pic_anims(rd: &RenderData, wad: &Wad) -> Res<Vec<Anim>> {
    let mut anims = Vec::new();
    for &(istexture, endname, startname, speed) in &ANIMDEFS {
        let (picnum, basepic) = if istexture {
            if rd.check_texture_num_for_name(startname) == -1 {
                continue;
            }
            (rd.texture_num_for_name(endname)?, rd.texture_num_for_name(startname)?)
        } else {
            if wad.check_num_for_name(startname) == -1 {
                continue;
            }
            (rd.flat_num_for_name(wad, endname)?, rd.flat_num_for_name(wad, startname)?)
        };
        let numpics = picnum - basepic + 1;
        if numpics < 2 {
            return Err(rerr(format!(
                "P_InitPicAnims: bad cycle from {} to {}",
                String::from_utf8_lossy(startname),
                String::from_utf8_lossy(endname)
            )));
        }
        anims.push(Anim { istexture, picnum, basepic, numpics, speed });
    }
    Ok(anims)
}

/// The texture and flat animation of `P_UpdateSpecials` at `leveltime`.
pub fn animate(rd: &mut RenderData, anims: &[Anim], leveltime: i32) {
    for a in anims {
        for i in a.basepic..a.basepic + a.numpics {
            let pic = a.basepic + (leveltime / a.speed + i) % a.numpics;
            if a.istexture {
                rd.texturetranslation[i as usize] = pic;
            } else {
                rd.flattranslation[i as usize] = pic;
            }
        }
    }
}
