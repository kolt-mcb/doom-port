//! The software renderer: r_main.c, r_bsp.c, r_segs.c, r_plane.c,
//! r_draw.c, r_sky.c and r_things.c, drawing into a 320x200 screen of
//! palette indices.
//!
//! Pointers of the original become indices: colormaps are offsets into
//! the COLORMAP lump, clip arrays are offsets into `openings` (or the two
//! constant arrays), planes and drawsegs are indices into their pools.
//! State the original keeps in globals between frames (the visplane pool,
//! `fuzzpos`, the lump cache) lives in `Renderer`.

use std::collections::HashMap;
use std::rc::Rc;

use crate::angle::{point_to_angle, point_to_dist};
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::level::{point_on_side, BackSector, Seg, BOXBOTTOM, BOXLEFT, BOXRIGHT, BOXTOP, NF_SUBSECTOR};
use crate::rdata::{Column, RenderData};
use crate::tables::{finetangent, Angle, ANG180, ANG90, ANGLETOFINESHIFT, FINEANGLES, FINESINE, FINETANGENT};
use crate::wad::{Wad, WadError};
use crate::world::{World, PW_INVISIBILITY};

pub const SCREENWIDTH: i32 = 320;
pub const SCREENHEIGHT: i32 = 200;
const SW: usize = SCREENWIDTH as usize;
pub const FIELDOFVIEW: usize = 2048;
pub const MAXDRAWSEGS: usize = 256;
pub const MAXVISPLANES: usize = 128;
pub const MAXOPENINGS: usize = SW * 64;
pub const MAXVISSPRITES: usize = 128;
pub const ML_MAPPED: i16 = 256;
const ML_DONTPEGTOP: i16 = 8;
const ML_DONTPEGBOTTOM: i16 = 16;

const LIGHTLEVELS: usize = 16;
const LIGHTSEGSHIFT: i32 = 4;
const MAXLIGHTSCALE: usize = 48;
const LIGHTSCALESHIFT: i32 = 12;
const MAXLIGHTZ: usize = 128;
const LIGHTZSHIFT: i32 = 20;
const NUMCOLORMAPS: i32 = 32;
const DISTMAP: i32 = 2;
const MINZ: Fixed = FRACUNIT * 4;
const BASEYCENTER: i32 = 100;
const SBARHEIGHT: i32 = 32;
const HEIGHTBITS: i32 = 12;
const HEIGHTUNIT: i32 = 1 << HEIGHTBITS;
const ANGLETOSKYSHIFT: u32 = 22;
const SKYTEXTUREMID: Fixed = 100 * FRACUNIT;
const FF_FULLBRIGHT: i32 = 0x8000;
const FF_FRAMEMASK: i32 = 0x7fff;
const MF_SHADOW: i32 = 0x40000;
const MF_TRANSLATION: i32 = 0xc00_0000;
const MF_TRANSSHIFT: i32 = 26;
const SIL_BOTTOM: i32 = 1;
const SIL_TOP: i32 = 2;
const SIL_BOTH: i32 = 3;
const FUZZTABLE: usize = 50;
const FUZZOFF: isize = SCREENWIDTH as isize;
const FUZZOFFSET: [isize; FUZZTABLE] = [
    FUZZOFF, -FUZZOFF, FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF,
    FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF, FUZZOFF, -FUZZOFF, -FUZZOFF, -FUZZOFF, -FUZZOFF, FUZZOFF, -FUZZOFF, -FUZZOFF,
    FUZZOFF, FUZZOFF, FUZZOFF, FUZZOFF, -FUZZOFF, FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF, -FUZZOFF, -FUZZOFF, FUZZOFF,
    FUZZOFF, -FUZZOFF, -FUZZOFF, -FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF, FUZZOFF, FUZZOFF, -FUZZOFF, FUZZOFF, FUZZOFF,
    -FUZZOFF, FUZZOFF,
];

fn finecosine(i: usize) -> Fixed {
    FINESINE[i + FINEANGLES / 4]
}

/// `P_InitPicAnims`' table: (istexture, endname, startname, speed).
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

/// `anim_t`.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub istexture: bool,
    pub picnum: i32,
    pub basepic: i32,
    pub numpics: i32,
    pub speed: i32,
}

/// `P_InitPicAnims`.
pub fn init_pic_anims(rd: &RenderData, wad: &Wad) -> Result<Vec<Anim>, WadError> {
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
            return Err(WadError(format!(
                "P_InitPicAnims: bad cycle from {} to {}",
                String::from_utf8_lossy(startname),
                String::from_utf8_lossy(endname)
            )));
        }
        anims.push(Anim { istexture, picnum, basepic, numpics, speed });
    }
    Ok(anims)
}

/// The flat and texture part of `P_UpdateSpecials` at `leveltime`.
pub fn update_anims(anims: &[Anim], rd: &mut RenderData, leveltime: i32) {
    for a in anims {
        for i in a.basepic..a.basepic + a.numpics {
            let pic = a.basepic + (leveltime / a.speed + i) % a.numpics;
            let t = if a.istexture { &mut rd.texturetranslation } else { &mut rd.flattranslation };
            if let Some(slot) = t.get_mut(i as usize) {
                *slot = pic;
            }
        }
    }
}

/// A clip array a drawseg or a masked draw points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clip {
    None,
    /// `screenheightarray`.
    ScreenHeight,
    /// `negonearray`.
    NegOne,
    /// `openings + base` (indexed by x).
    Open(isize),
    /// `clipbot` / `cliptop` of R_DrawSprite.
    SprBot,
    SprTop,
}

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
    sprtopclip: Clip,
    sprbottomclip: Clip,
    /// `maskedtexturecol`: `openings + base`, or none.
    maskedtexturecol: Option<isize>,
}

/// `visplane_t`. `top` and `bottom` are bytes with one pad byte on each
/// side (`top[x]` is `top[x + 1]` here).
#[derive(Clone, Debug)]
struct Visplane {
    height: Fixed,
    picnum: i32,
    lightlevel: i32,
    minx: i32,
    maxx: i32,
    top: [u8; SW + 2],
    bottom: [u8; SW + 2],
}

impl Default for Visplane {
    fn default() -> Self {
        Visplane { height: 0, picnum: 0, lightlevel: 0, minx: 0, maxx: 0, top: [0; SW + 2], bottom: [0; SW + 2] }
    }
}

#[derive(Clone, Copy, Debug)]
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
    /// Offset into the colormaps; `None` draws fuzz.
    colormap: Option<usize>,
    mobjflags: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColKind {
    Base,
    Fuzz,
    Trans(usize),
}

/// Everything `R_ExecuteSetViewSize` sets.
#[derive(Clone, Debug)]
struct View {
    viewwidth: i32,
    viewheight: i32,
    detailshift: i32,
    centery: i32,
    centerxfrac: Fixed,
    centeryfrac: Fixed,
    projection: Fixed,
    viewwindowx: i32,
    viewwindowy: i32,
    viewangletox: Vec<i32>,
    xtoviewangle: Vec<Angle>,
    clipangle: Angle,
    pspritescale: Fixed,
    pspriteiscale: Fixed,
    yslope: Vec<Fixed>,
    distscale: Vec<Fixed>,
    /// `scalelight[LIGHTLEVELS][MAXLIGHTSCALE]`, offsets into colormaps.
    scalelight: Vec<[usize; MAXLIGHTSCALE]>,
}

/// The renderer: tables and the state the original keeps between frames.
pub struct Renderer {
    pub screen: Vec<u8>,
    pub fuzzpos: usize,
    pub framecount: i32,
    colormaps: Vec<u8>,
    translationtables: Vec<u8>,
    zlight: Vec<[usize; MAXLIGHTZ]>,
    view: Option<View>,
    visplanes: Vec<Visplane>,
    lumps: HashMap<i32, Rc<Vec<u8>>>,
}

impl Renderer {
    /// `R_InitLightTables` and `R_InitTranslationTables` over the
    /// COLORMAP lump in `rd`.
    pub fn new(rd: &RenderData) -> Renderer {
        let mut zlight = vec![[0usize; MAXLIGHTZ]; LIGHTLEVELS];
        for (i, row) in zlight.iter_mut().enumerate() {
            let startmap = ((LIGHTLEVELS as i32 - 1 - i as i32) * 2) * NUMCOLORMAPS / LIGHTLEVELS as i32;
            for (j, z) in row.iter_mut().enumerate() {
                let scale = fixed_div(SCREENWIDTH / 2 * FRACUNIT, ((j as i32) + 1) << LIGHTZSHIFT) >> LIGHTSCALESHIFT;
                let level = (startmap - scale / DISTMAP).clamp(0, NUMCOLORMAPS - 1);
                *z = level as usize * 256;
            }
        }
        let mut tt = vec![0u8; 256 * 3];
        for i in 0..256usize {
            if (0x70..=0x7f).contains(&i) {
                tt[i] = 0x60 + (i as u8 & 0xf);
                tt[i + 256] = 0x40 + (i as u8 & 0xf);
                tt[i + 512] = 0x20 + (i as u8 & 0xf);
            } else {
                tt[i] = i as u8;
                tt[i + 256] = i as u8;
                tt[i + 512] = i as u8;
            }
        }
        Renderer {
            screen: vec![0; SW * SCREENHEIGHT as usize],
            fuzzpos: 0,
            framecount: 0,
            colormaps: rd.colormaps.clone(),
            translationtables: tt,
            zlight,
            view: None,
            visplanes: Vec::new(),
            lumps: HashMap::new(),
        }
    }

    /// `R_SetViewSize` followed by `R_ExecuteSetViewSize`.
    pub fn set_view_size(&mut self, setblocks: i32, setdetail: i32) {
        let (scaledviewwidth, viewheight) =
            if setblocks == 11 { (SCREENWIDTH, SCREENHEIGHT) } else { (setblocks * 32, (setblocks * 168 / 10) & !7) };
        let detailshift = setdetail;
        let viewwidth = scaledviewwidth >> detailshift;
        let centery = viewheight / 2;
        let centerx = viewwidth / 2;
        let centerxfrac = centerx << FRACBITS;
        let centeryfrac = centery << FRACBITS;
        // R_InitBuffer
        let viewwindowx = (SCREENWIDTH - scaledviewwidth) >> 1;
        let viewwindowy =
            if scaledviewwidth == SCREENWIDTH { 0 } else { (SCREENHEIGHT - SBARHEIGHT - viewheight) >> 1 };
        let mut v = View {
            viewwidth,
            viewheight,
            detailshift,
            centery,
            centerxfrac,
            centeryfrac,
            projection: centerxfrac,
            viewwindowx,
            viewwindowy,
            viewangletox: vec![0; FINEANGLES / 2],
            xtoviewangle: vec![0; SW + 1],
            clipangle: 0,
            pspritescale: FRACUNIT * viewwidth / SCREENWIDTH,
            pspriteiscale: FRACUNIT * SCREENWIDTH / viewwidth,
            yslope: vec![0; SCREENHEIGHT as usize],
            distscale: vec![0; SW],
            scalelight: vec![[0; MAXLIGHTSCALE]; LIGHTLEVELS],
        };
        // R_InitTextureMapping
        let focallength = fixed_div(centerxfrac, FINETANGENT[FINEANGLES / 4 + FIELDOFVIEW / 2]);
        for i in 0..FINEANGLES / 2 {
            v.viewangletox[i] = if FINETANGENT[i] > FRACUNIT * 2 {
                -1
            } else if FINETANGENT[i] < -FRACUNIT * 2 {
                viewwidth + 1
            } else {
                let t = fixed_mul(FINETANGENT[i], focallength);
                let t = centerxfrac.wrapping_sub(t).wrapping_add(FRACUNIT - 1) >> FRACBITS;
                t.clamp(-1, viewwidth + 1)
            };
        }
        for x in 0..=viewwidth {
            let mut i = 0;
            while v.viewangletox[i] > x {
                i += 1;
            }
            v.xtoviewangle[x as usize] = ((i as u32) << ANGLETOFINESHIFT).wrapping_sub(ANG90);
        }
        for t in v.viewangletox.iter_mut() {
            if *t == -1 {
                *t = 0;
            } else if *t == viewwidth + 1 {
                *t = viewwidth;
            }
        }
        v.clipangle = v.xtoviewangle[0];
        for i in 0..viewheight {
            let dy = (((i - viewheight / 2) << FRACBITS) + FRACUNIT / 2).wrapping_abs();
            v.yslope[i as usize] = fixed_div((viewwidth << detailshift) / 2 * FRACUNIT, dy);
        }
        for i in 0..viewwidth as usize {
            let cosadj = finecosine((v.xtoviewangle[i] >> ANGLETOFINESHIFT) as usize).wrapping_abs();
            v.distscale[i] = fixed_div(FRACUNIT, cosadj);
        }
        for i in 0..LIGHTLEVELS {
            let startmap = ((LIGHTLEVELS as i32 - 1 - i as i32) * 2) * NUMCOLORMAPS / LIGHTLEVELS as i32;
            for j in 0..MAXLIGHTSCALE {
                let level = startmap - (j as i32) * SCREENWIDTH / (viewwidth << detailshift) / DISTMAP;
                v.scalelight[i][j] = level.clamp(0, NUMCOLORMAPS - 1) as usize * 256;
            }
        }
        self.view = Some(v);
    }

    /// `R_RenderPlayerView` for player `pn`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_player_view(
        &mut self,
        w: &mut World,
        rd: &mut RenderData,
        wad: &mut Wad,
        skytexture: i32,
        skyflatnum: i32,
        pn: usize,
    ) -> Result<(), WadError> {
        let view = self.view.clone().expect("R_ExecuteSetViewSize before rendering");
        let mo = w.players[pn].mo.expect("player has a mobj");
        let (viewx, viewy, viewangle) = {
            let m = w.mo(mo);
            (m.x, m.y, m.angle)
        };
        let (viewz, extralight, fcm) = {
            let p = &w.players[pn];
            (p.viewz, p.extralight, p.fixedcolormap)
        };
        let fixedcolormap = if fcm != 0 { Some(fcm as usize * 256) } else { None };
        let mut f = Frame {
            r: self,
            w,
            rd,
            wad,
            v: view,
            skytexture,
            skyflatnum,
            pn,
            viewx,
            viewy,
            viewz,
            viewangle,
            viewsin: FINESINE[(viewangle >> ANGLETOFINESHIFT) as usize],
            viewcos: finecosine((viewangle >> ANGLETOFINESHIFT) as usize),
            extralight,
            fixedcolormap,
            solidsegs: Vec::new(),
            drawsegs: Vec::new(),
            lastvisplane: 0,
            openings: vec![0; MAXOPENINGS],
            lastopening: 0,
            floorclip: [0; SW],
            ceilingclip: [0; SW],
            clipbot: [0; SW],
            cliptop: [0; SW],
            cachedheight: [0; SCREENHEIGHT as usize],
            cacheddistance: [0; SCREENHEIGHT as usize],
            cachedxstep: [0; SCREENHEIGHT as usize],
            cachedystep: [0; SCREENHEIGHT as usize],
            basexscale: 0,
            baseyscale: 0,
            spanstart: [0; SCREENHEIGHT as usize],
            vissprites: Vec::new(),
            curline: 0,
            frontsector: 0,
            backsector: None,
            floorplane: None,
            ceilingplane: None,
            rw_angle1: 0,
            walllights: [0; MAXLIGHTSCALE],
            spritelights: [0; MAXLIGHTSCALE],
            err: None,
        };
        // R_SetupFrame
        if let Some(fc) = fixedcolormap {
            f.walllights = [fc; MAXLIGHTSCALE];
        }
        f.r.framecount += 1;
        f.w.validcount += 1;
        f.clear_clip_segs();
        f.clear_planes();
        let start = f.w.level.nodes.len() as i32 - 1;
        f.render_bsp_node(start);
        if let Some(e) = f.err.take() {
            return Err(e);
        }
        f.draw_planes()?;
        f.draw_masked()?;
        if let Some(e) = f.err.take() {
            return Err(e);
        }
        Ok(())
    }

    fn lump(&mut self, wad: &mut Wad, lump: i32) -> Result<Rc<Vec<u8>>, WadError> {
        if let Some(l) = self.lumps.get(&lump) {
            return Ok(Rc::clone(l));
        }
        let d = Rc::new(wad.cache_lump_num(lump)?.to_vec());
        self.lumps.insert(lump, Rc::clone(&d));
        Ok(d)
    }
}

#[derive(Clone, Copy, Debug)]
struct ClipRange {
    first: i32,
    last: i32,
}

/// Where a column's bytes come from: a lump or a texture's composite.
#[derive(Clone)]
struct Source {
    data: Rc<Vec<u8>>,
    start: isize,
}

impl Source {
    /// `source[i]`; past the data the zone's padding reads zeros.
    fn at(&self, i: isize) -> u8 {
        let k = self.start + i;
        if k < 0 {
            return 0;
        }
        self.data.get(k as usize).copied().unwrap_or(0)
    }
}

/// One frame of `R_RenderPlayerView`.
struct Frame<'a> {
    r: &'a mut Renderer,
    w: &'a mut World,
    rd: &'a mut RenderData,
    wad: &'a mut Wad,
    v: View,
    skytexture: i32,
    skyflatnum: i32,
    pn: usize,
    viewx: Fixed,
    viewy: Fixed,
    viewz: Fixed,
    viewangle: Angle,
    viewsin: Fixed,
    viewcos: Fixed,
    extralight: i32,
    fixedcolormap: Option<usize>,
    solidsegs: Vec<ClipRange>,
    drawsegs: Vec<DrawSeg>,
    lastvisplane: usize,
    openings: Vec<i16>,
    lastopening: usize,
    floorclip: [i16; SW],
    ceilingclip: [i16; SW],
    clipbot: [i16; SW],
    cliptop: [i16; SW],
    cachedheight: [Fixed; SCREENHEIGHT as usize],
    cacheddistance: [Fixed; SCREENHEIGHT as usize],
    cachedxstep: [Fixed; SCREENHEIGHT as usize],
    cachedystep: [Fixed; SCREENHEIGHT as usize],
    basexscale: Fixed,
    baseyscale: Fixed,
    spanstart: [i32; SCREENHEIGHT as usize],
    vissprites: Vec<VisSprite>,
    curline: usize,
    frontsector: usize,
    backsector: Option<usize>,
    floorplane: Option<usize>,
    ceilingplane: Option<usize>,
    rw_angle1: Angle,
    walllights: [usize; MAXLIGHTSCALE],
    spritelights: [usize; MAXLIGHTSCALE],
    err: Option<WadError>,
}

/// The state of one wall's `R_StoreWallRange` / `R_RenderSegLoop`.
#[derive(Default)]
struct SegLoop {
    rw_x: i32,
    rw_stopx: i32,
    rw_scale: Fixed,
    rw_scalestep: Fixed,
    rw_distance: Fixed,
    rw_offset: Fixed,
    rw_centerangle: Angle,
    segtextured: bool,
    markfloor: bool,
    markceiling: bool,
    maskedtexture: bool,
    maskedbase: isize,
    midtexture: i32,
    toptexture: i32,
    bottomtexture: i32,
    rw_midtexturemid: Fixed,
    rw_toptexturemid: Fixed,
    rw_bottomtexturemid: Fixed,
    topfrac: Fixed,
    topstep: Fixed,
    bottomfrac: Fixed,
    bottomstep: Fixed,
    pixhigh: Fixed,
    pixhighstep: Fixed,
    pixlow: Fixed,
    pixlowstep: Fixed,
}

impl Frame<'_> {
    fn fail(&mut self, e: WadError) {
        if self.err.is_none() {
            self.err = Some(e);
        }
    }

    fn point_to_angle(&self, x: Fixed, y: Fixed) -> Angle {
        point_to_angle(self.viewx, self.viewy, x, y)
    }

    fn lightrow(&self, lightlevel: i32) -> [usize; MAXLIGHTSCALE] {
        let lightnum = (lightlevel >> LIGHTSEGSHIFT) + self.extralight;
        self.v.scalelight[lightnum.clamp(0, LIGHTLEVELS as i32 - 1) as usize]
    }

    // ------------------------------------------------------------ r_draw

    fn ylookup(&self, y: i32) -> isize {
        ((y + self.v.viewwindowy) * SCREENWIDTH) as isize
    }

    fn columnofs(&self, x: i32) -> isize {
        (self.v.viewwindowx + x) as isize
    }

    fn put(&mut self, at: isize, c: u8) {
        if let Some(d) = usize::try_from(at).ok().and_then(|i| self.r.screen.get_mut(i)) {
            *d = c;
        }
    }

    fn get(&self, at: isize) -> u8 {
        usize::try_from(at).ok().and_then(|i| self.r.screen.get(i)).copied().unwrap_or(0)
    }

    fn cmap(&self, colormap: usize, i: u8) -> u8 {
        self.r.colormaps.get(colormap + usize::from(i)).copied().unwrap_or(0)
    }

    /// `colfunc` (R_DrawColumn, R_DrawColumnLow and the fuzz and translated
    /// variants) for column `x`, rows `yl..=yh`.
    #[allow(clippy::too_many_arguments)]
    fn draw_column(
        &mut self,
        kind: ColKind,
        x: i32,
        mut yl: i32,
        mut yh: i32,
        iscale: Fixed,
        texturemid: Fixed,
        colormap: usize,
        src: &Source,
    ) {
        let low = self.v.detailshift != 0;
        if kind == ColKind::Fuzz {
            if yl == 0 {
                yl = 1;
            }
            if yh == self.v.viewheight - 1 {
                yh = self.v.viewheight - 2;
            }
        }
        let mut count = yh - yl;
        if count < 0 {
            return;
        }
        let (x0, x1) = if low { (x << 1, (x << 1) + 1) } else { (x, x) };
        let mut dest = self.ylookup(yl) + self.columnofs(x0);
        let mut dest2 = self.ylookup(yl) + self.columnofs(x1);
        let fracstep = iscale;
        let mut frac = texturemid.wrapping_add((yl - self.v.centery).wrapping_mul(fracstep));
        loop {
            match kind {
                ColKind::Base => {
                    let c = self.cmap(colormap, src.at(((frac >> FRACBITS) & 127) as isize));
                    self.put(dest, c);
                    if low {
                        self.put(dest2, c);
                    }
                }
                ColKind::Fuzz => {
                    let off = FUZZOFFSET[self.r.fuzzpos];
                    let c = self.cmap(6 * 256, self.get(dest + off));
                    self.put(dest, c);
                    if low {
                        let c2 = self.cmap(6 * 256, self.get(dest2 + off));
                        self.put(dest2, c2);
                    }
                    self.r.fuzzpos += 1;
                    if self.r.fuzzpos == FUZZTABLE {
                        self.r.fuzzpos = 0;
                    }
                }
                ColKind::Trans(t) => {
                    let s = src.at((frac >> FRACBITS) as isize);
                    let tc = self.r.translationtables.get((t as isize + isize::from(s)) as usize).copied().unwrap_or(0);
                    let c = self.cmap(colormap, tc);
                    self.put(dest, c);
                    if low {
                        self.put(dest2, c);
                    }
                }
            }
            dest += SCREENWIDTH as isize;
            dest2 += SCREENWIDTH as isize;
            frac = frac.wrapping_add(fracstep);
            if count == 0 {
                break;
            }
            count -= 1;
        }
    }

    /// `spanfunc` (R_DrawSpan / R_DrawSpanLow).
    #[allow(clippy::too_many_arguments)]
    fn draw_span(
        &mut self,
        y: i32,
        x1: i32,
        x2: i32,
        xfrac: Fixed,
        yfrac: Fixed,
        xstep: Fixed,
        ystep: Fixed,
        colormap: usize,
        src: &Source,
    ) {
        let mut position: u32 = (((xfrac as u32) << 10) & 0xffff_0000) | (((yfrac >> 6) as u32) & 0x0000_ffff);
        let step: u32 = (((xstep as u32) << 10) & 0xffff_0000) | (((ystep >> 6) as u32) & 0x0000_ffff);
        let low = self.v.detailshift != 0;
        let mut count = x2 - x1;
        let mut dest = self.ylookup(y) + self.columnofs(if low { x1 << 1 } else { x1 });
        loop {
            let ytemp = (position >> 4) & 0x0fc0;
            let xtemp = position >> 26;
            let spot = (xtemp | ytemp) as isize;
            let c = self.cmap(colormap, src.at(spot));
            self.put(dest, c);
            dest += 1;
            if low {
                self.put(dest, c);
                dest += 1;
            }
            position = position.wrapping_add(step);
            if count == 0 {
                break;
            }
            count -= 1;
        }
    }

    /// `R_GetColumn`'s bytes: the column data of texture `tex`.
    fn texture_column(&mut self, tex: i32, col: i32) -> Option<Source> {
        let t = tex as usize;
        let c = match self.rd.get_column(self.wad, t, col) {
            Ok(c) => c,
            Err(e) => {
                self.fail(e);
                return None;
            }
        };
        match c {
            Column::Lump { lump, ofs } => match self.r.lump(self.wad, lump) {
                Ok(d) => Some(Source { data: d, start: ofs as isize }),
                Err(e) => {
                    self.fail(e);
                    None
                }
            },
            Column::Composite { ofs } => {
                let data = Rc::new(self.rd.texturecomposite[t].clone().unwrap_or_default());
                Some(Source { data, start: ofs as isize })
            }
        }
    }

    // ------------------------------------------------------------ r_bsp

    fn clear_clip_segs(&mut self) {
        self.solidsegs =
            vec![ClipRange { first: -0x7fff_ffff, last: -1 }, ClipRange { first: self.v.viewwidth, last: 0x7fff_ffff }];
    }

    fn clip_solid_wall_segment(&mut self, first: i32, last: i32) {
        let mut start = 0;
        while self.solidsegs[start].last < first - 1 {
            start += 1;
        }
        if first < self.solidsegs[start].first {
            if last < self.solidsegs[start].first - 1 {
                self.store_wall_range(first, last);
                self.solidsegs.insert(start, ClipRange { first, last });
                return;
            }
            let sf = self.solidsegs[start].first;
            self.store_wall_range(first, sf - 1);
            self.solidsegs[start].first = first;
        }
        if last <= self.solidsegs[start].last {
            return;
        }
        let mut next = start;
        let mut crunch = false;
        while last >= self.solidsegs[next + 1].first - 1 {
            let (a, b) = (self.solidsegs[next].last + 1, self.solidsegs[next + 1].first - 1);
            self.store_wall_range(a, b);
            next += 1;
            if last <= self.solidsegs[next].last {
                self.solidsegs[start].last = self.solidsegs[next].last;
                crunch = true;
                break;
            }
        }
        if !crunch {
            let a = self.solidsegs[next].last + 1;
            self.store_wall_range(a, last);
            self.solidsegs[start].last = last;
        }
        if next == start {
            return;
        }
        self.solidsegs.drain(start + 1..=next);
    }

    fn clip_pass_wall_segment(&mut self, first: i32, last: i32) {
        let mut start = 0;
        while self.solidsegs[start].last < first - 1 {
            start += 1;
        }
        if first < self.solidsegs[start].first {
            if last < self.solidsegs[start].first - 1 {
                self.store_wall_range(first, last);
                return;
            }
            let sf = self.solidsegs[start].first;
            self.store_wall_range(first, sf - 1);
        }
        if last <= self.solidsegs[start].last {
            return;
        }
        while last >= self.solidsegs[start + 1].first - 1 {
            let (a, b) = (self.solidsegs[start].last + 1, self.solidsegs[start + 1].first - 1);
            self.store_wall_range(a, b);
            start += 1;
            if last <= self.solidsegs[start].last {
                return;
            }
        }
        let a = self.solidsegs[start].last + 1;
        self.store_wall_range(a, last);
    }

    /// `R_AddLine`.
    fn add_line(&mut self, segi: usize) {
        self.curline = segi;
        let seg = self.w.level.segs[segi];
        let v1 = self.w.level.vertexes[seg.v1];
        let v2 = self.w.level.vertexes[seg.v2];
        let mut angle1 = self.point_to_angle(v1.x, v1.y);
        let mut angle2 = self.point_to_angle(v2.x, v2.y);
        let span = angle1.wrapping_sub(angle2);
        if span >= ANG180 {
            return;
        }
        self.rw_angle1 = angle1;
        angle1 = angle1.wrapping_sub(self.viewangle);
        angle2 = angle2.wrapping_sub(self.viewangle);
        let clipangle = self.v.clipangle;
        let mut tspan = angle1.wrapping_add(clipangle);
        if tspan > clipangle.wrapping_mul(2) {
            tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
            if tspan >= span {
                return;
            }
            angle1 = clipangle;
        }
        tspan = clipangle.wrapping_sub(angle2);
        if tspan > clipangle.wrapping_mul(2) {
            tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
            if tspan >= span {
                return;
            }
            angle2 = clipangle.wrapping_neg();
        }
        let a1 = (angle1.wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;
        let a2 = (angle2.wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;
        let x1 = self.v.viewangletox[a1];
        let x2 = self.v.viewangletox[a2];
        if x1 == x2 {
            return;
        }
        let back = match seg.backsector {
            BackSector::None => {
                self.backsector = None;
                self.clip_solid_wall_segment(x1, x2 - 1);
                return;
            }
            BackSector::Sector(b) => b,
            BackSector::Null => {
                self.fail(WadError("not ported yet: R_AddLine null backsector".into()));
                return;
            }
        };
        self.backsector = Some(back);
        let l = &self.w.level;
        let (bs, fs) = (&l.sectors[back], &l.sectors[self.frontsector]);
        if bs.ceilingheight <= fs.floorheight || bs.floorheight >= fs.ceilingheight {
            self.clip_solid_wall_segment(x1, x2 - 1);
            return;
        }
        if bs.ceilingheight != fs.ceilingheight || bs.floorheight != fs.floorheight {
            self.clip_pass_wall_segment(x1, x2 - 1);
            return;
        }
        if bs.ceilingpic == fs.ceilingpic
            && bs.floorpic == fs.floorpic
            && bs.lightlevel == fs.lightlevel
            && l.sides[seg.sidedef].midtexture == 0
        {
            return;
        }
        self.clip_pass_wall_segment(x1, x2 - 1);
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
        let mut angle1 = self.point_to_angle(x1, y1).wrapping_sub(self.viewangle);
        let mut angle2 = self.point_to_angle(x2, y2).wrapping_sub(self.viewangle);
        let span = angle1.wrapping_sub(angle2);
        if span >= ANG180 {
            return true;
        }
        let clipangle = self.v.clipangle;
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
        let sx1 = self.v.viewangletox[a1];
        let mut sx2 = self.v.viewangletox[a2];
        if sx1 == sx2 {
            return false;
        }
        sx2 -= 1;
        let mut start = 0;
        while self.solidsegs[start].last < sx2 {
            start += 1;
        }
        !(sx1 >= self.solidsegs[start].first && sx2 <= self.solidsegs[start].last)
    }

    /// `R_Subsector`.
    fn subsector(&mut self, num: usize) {
        let sub = self.w.level.subsectors[num];
        self.frontsector = sub.sector;
        let fs = &self.w.level.sectors[sub.sector];
        let (fh, ch, fpic, cpic, light) = (
            fs.floorheight,
            fs.ceilingheight,
            i32::from(fs.floorpic),
            i32::from(fs.ceilingpic),
            i32::from(fs.lightlevel),
        );
        self.floorplane = if fh < self.viewz { self.find_plane(fh, fpic, light) } else { None };
        self.ceilingplane =
            if ch > self.viewz || cpic == self.skyflatnum { self.find_plane(ch, cpic, light) } else { None };
        self.add_sprites(sub.sector);
        let first = sub.firstline as u16 as usize;
        for segi in first..first + sub.numlines.max(0) as usize {
            self.add_line(segi);
        }
    }

    fn render_bsp_node(&mut self, bspnum: i32) {
        if self.err.is_some() {
            return;
        }
        if bspnum & i32::from(NF_SUBSECTOR) != 0 {
            if bspnum == -1 {
                self.subsector(0);
            } else {
                self.subsector((bspnum & !i32::from(NF_SUBSECTOR)) as usize);
            }
            return;
        }
        let bsp = self.w.level.nodes[bspnum as usize];
        let side = point_on_side(self.viewx, self.viewy, &bsp);
        self.render_bsp_node(i32::from(bsp.children[side]));
        if self.check_bbox(&bsp.bbox[side ^ 1]) {
            self.render_bsp_node(i32::from(bsp.children[side ^ 1]));
        }
    }

    // ------------------------------------------------------------ r_plane

    fn clear_planes(&mut self) {
        for i in 0..self.v.viewwidth as usize {
            self.floorclip[i] = self.v.viewheight as i16;
            self.ceilingclip[i] = -1;
        }
        self.lastvisplane = 0;
        self.lastopening = 0;
        self.cachedheight = [0; SCREENHEIGHT as usize];
        let angle = (self.viewangle.wrapping_sub(ANG90) >> ANGLETOFINESHIFT) as usize;
        self.basexscale = fixed_div(finecosine(angle), self.v.centerxfrac);
        self.baseyscale = fixed_div(FINESINE[angle], self.v.centerxfrac).wrapping_neg();
    }

    fn plane_slot(&mut self, i: usize) -> &mut Visplane {
        while self.r.visplanes.len() <= i {
            self.r.visplanes.push(Visplane::default());
        }
        &mut self.r.visplanes[i]
    }

    /// `R_FindPlane`.
    fn find_plane(&mut self, mut height: Fixed, picnum: i32, mut lightlevel: i32) -> Option<usize> {
        if picnum == self.skyflatnum {
            height = 0;
            lightlevel = 0;
        }
        for i in 0..self.lastvisplane {
            let c = &self.r.visplanes[i];
            if height == c.height && picnum == c.picnum && lightlevel == c.lightlevel {
                return Some(i);
            }
        }
        if self.lastvisplane == MAXVISPLANES {
            self.fail(WadError("R_FindPlane: no more visplanes".into()));
            return None;
        }
        let i = self.lastvisplane;
        self.lastvisplane += 1;
        let pl = self.plane_slot(i);
        pl.height = height;
        pl.picnum = picnum;
        pl.lightlevel = lightlevel;
        pl.minx = SCREENWIDTH;
        pl.maxx = -1;
        pl.top = [0xff; SW + 2];
        Some(i)
    }

    /// `R_CheckPlane`.
    fn check_plane(&mut self, pi: usize, start: i32, stop: i32) -> usize {
        let pl = &self.r.visplanes[pi];
        let (intrl, unionl) = if start < pl.minx { (pl.minx, start) } else { (start, pl.minx) };
        let (intrh, unionh) = if stop > pl.maxx { (pl.maxx, stop) } else { (stop, pl.maxx) };
        let mut x = intrl;
        while x <= intrh {
            if pl.top[(x + 1) as usize] != 0xff {
                break;
            }
            x += 1;
        }
        if x > intrh {
            let pl = &mut self.r.visplanes[pi];
            pl.minx = unionl;
            pl.maxx = unionh;
            return pi;
        }
        let (h, p, l) = (pl.height, pl.picnum, pl.lightlevel);
        let ni = self.lastvisplane;
        self.lastvisplane += 1;
        let np = self.plane_slot(ni);
        np.height = h;
        np.picnum = p;
        np.lightlevel = l;
        np.minx = start;
        np.maxx = stop;
        np.top = [0xff; SW + 2];
        ni
    }

    /// `R_MapPlane`.
    #[allow(clippy::too_many_arguments)]
    fn map_plane(
        &mut self,
        y: i32,
        x1: i32,
        x2: i32,
        planeheight: Fixed,
        planezlight: &[usize; MAXLIGHTZ],
        src: &Source,
    ) {
        if x2 < x1 || x1 < 0 || x2 >= self.v.viewwidth || y > self.v.viewheight {
            self.fail(WadError(format!("R_MapPlane: {x1}, {x2} at {y}")));
            return;
        }
        let yu = y as usize;
        let (distance, xstep, ystep) = if planeheight != self.cachedheight[yu] {
            self.cachedheight[yu] = planeheight;
            let d = fixed_mul(planeheight, self.v.yslope[yu]);
            self.cacheddistance[yu] = d;
            self.cachedxstep[yu] = fixed_mul(d, self.basexscale);
            self.cachedystep[yu] = fixed_mul(d, self.baseyscale);
            (d, self.cachedxstep[yu], self.cachedystep[yu])
        } else {
            (self.cacheddistance[yu], self.cachedxstep[yu], self.cachedystep[yu])
        };
        let length = fixed_mul(distance, self.v.distscale[x1 as usize]);
        let angle = (self.viewangle.wrapping_add(self.v.xtoviewangle[x1 as usize]) >> ANGLETOFINESHIFT) as usize;
        let xfrac = self.viewx.wrapping_add(fixed_mul(finecosine(angle), length));
        let yfrac = self.viewy.wrapping_neg().wrapping_sub(fixed_mul(FINESINE[angle], length));
        let colormap = match self.fixedcolormap {
            Some(c) => c,
            None => {
                let index = ((distance >> LIGHTZSHIFT) as u32 as usize).min(MAXLIGHTZ - 1);
                planezlight[index]
            }
        };
        self.draw_span(y, x1, x2, xfrac, yfrac, xstep, ystep, colormap, src);
    }

    /// `R_MakeSpans`.
    #[allow(clippy::too_many_arguments)]
    fn make_spans(
        &mut self,
        x: i32,
        mut t1: i32,
        mut b1: i32,
        mut t2: i32,
        mut b2: i32,
        ph: Fixed,
        zl: &[usize; MAXLIGHTZ],
        src: &Source,
    ) {
        while t1 < t2 && t1 <= b1 {
            let s = self.spanstart[t1 as usize];
            self.map_plane(t1, s, x - 1, ph, zl, src);
            t1 += 1;
        }
        while b1 > b2 && b1 >= t1 {
            let s = self.spanstart[b1 as usize];
            self.map_plane(b1, s, x - 1, ph, zl, src);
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
    }

    /// `R_DrawPlanes`.
    fn draw_planes(&mut self) -> Result<(), WadError> {
        if self.lastvisplane > MAXVISPLANES {
            return Err(WadError(format!("R_DrawPlanes: visplane overflow ({})", self.lastvisplane)));
        }
        if self.lastopening > MAXOPENINGS {
            return Err(WadError(format!("R_DrawPlanes: opening overflow ({})", self.lastopening)));
        }
        for pi in 0..self.lastvisplane {
            let (minx, maxx, picnum, height, lightlevel) = {
                let p = &self.r.visplanes[pi];
                (p.minx, p.maxx, p.picnum, p.height, p.lightlevel)
            };
            if minx > maxx {
                continue;
            }
            if picnum == self.skyflatnum {
                let iscale = self.v.pspriteiscale >> self.v.detailshift;
                for x in minx..=maxx {
                    let p = &self.r.visplanes[pi];
                    let yl = i32::from(p.top[(x + 1) as usize]);
                    let yh = i32::from(p.bottom[(x + 1) as usize]);
                    if yl <= yh {
                        let angle =
                            (self.viewangle.wrapping_add(self.v.xtoviewangle[x as usize]) >> ANGLETOSKYSHIFT) as i32;
                        let Some(src) = self.texture_column(self.skytexture, angle) else { return self.take_err() };
                        self.draw_column(ColKind::Base, x, yl, yh, iscale, SKYTEXTUREMID, 0, &src);
                    }
                }
                continue;
            }
            let ft = self.rd.flattranslation.get(picnum as usize).copied().unwrap_or(0);
            let lumpnum = self.rd.firstflat + ft;
            let data = self.r.lump(self.wad, lumpnum)?;
            let src = Source { data, start: 0 };
            let planeheight = height.wrapping_sub(self.viewz).wrapping_abs();
            let light = ((lightlevel >> LIGHTSEGSHIFT) + self.extralight).clamp(0, LIGHTLEVELS as i32 - 1);
            let zl = self.r.zlight[light as usize];
            {
                let p = &mut self.r.visplanes[pi];
                p.top[(maxx + 2) as usize] = 0xff;
                p.top[minx as usize] = 0xff;
            }
            let stop = maxx + 1;
            for x in minx..=stop {
                let p = &self.r.visplanes[pi];
                let (t1, b1, t2, b2) = (
                    i32::from(p.top[x as usize]),
                    i32::from(p.bottom[x as usize]),
                    i32::from(p.top[(x + 1) as usize]),
                    i32::from(p.bottom[(x + 1) as usize]),
                );
                self.make_spans(x, t1, b1, t2, b2, planeheight, &zl, &src);
            }
            if self.err.is_some() {
                return self.take_err();
            }
        }
        Ok(())
    }

    fn take_err(&mut self) -> Result<(), WadError> {
        match self.err.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    // ------------------------------------------------------------ r_segs

    fn scale_from_global_angle(&self, visangle: Angle, rw_normalangle: Angle, rw_distance: Fixed) -> Fixed {
        let anglea = ANG90.wrapping_add(visangle.wrapping_sub(self.viewangle));
        let angleb = ANG90.wrapping_add(visangle.wrapping_sub(rw_normalangle));
        let sinea = FINESINE[(anglea >> ANGLETOFINESHIFT) as usize];
        let sineb = FINESINE[(angleb >> ANGLETOFINESHIFT) as usize];
        let num = fixed_mul(self.v.projection, sineb) << self.v.detailshift;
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

    fn opening(&self, base: isize, x: i32) -> i16 {
        let i = base + x as isize;
        usize::try_from(i).ok().and_then(|i| self.openings.get(i)).copied().unwrap_or(0)
    }

    fn set_opening(&mut self, base: isize, x: i32, v: i16) {
        let i = base + x as isize;
        if let Ok(i) = usize::try_from(i) {
            if i >= self.openings.len() {
                self.openings.resize(i + 1, 0);
            }
            self.openings[i] = v;
        }
    }

    /// `R_StoreWallRange`.
    fn store_wall_range(&mut self, start: i32, stop: i32) {
        if self.drawsegs.len() == MAXDRAWSEGS || self.err.is_some() {
            return;
        }
        if start >= self.v.viewwidth || start > stop {
            self.fail(WadError(format!("Bad R_RenderWallRange: {start} to {stop}")));
            return;
        }
        let seg: Seg = self.w.level.segs[self.curline];
        let side = self.w.level.sides[seg.sidedef];
        let linedef = seg.linedef;
        self.w.level.lines[linedef].flags |= ML_MAPPED;
        let lflags = self.w.level.lines[linedef].flags;
        let v1 = self.w.level.vertexes[seg.v1];
        let v2 = self.w.level.vertexes[seg.v2];
        let rw_normalangle = seg.angle.wrapping_add(ANG90);
        let mut offsetangle = (rw_normalangle.wrapping_sub(self.rw_angle1) as i32).wrapping_abs() as u32;
        if offsetangle > ANG90 {
            offsetangle = ANG90;
        }
        let distangle = ANG90.wrapping_sub(offsetangle);
        let hyp = point_to_dist(self.viewx, self.viewy, v1.x, v1.y);
        let sineval = FINESINE[(distangle >> ANGLETOFINESHIFT) as usize];
        let mut s =
            SegLoop { rw_distance: fixed_mul(hyp, sineval), rw_x: start, rw_stopx: stop + 1, ..SegLoop::default() };
        let mut ds = DrawSeg {
            curline: self.curline,
            x1: start,
            x2: stop,
            scale1: 0,
            scale2: 0,
            scalestep: 0,
            silhouette: 0,
            bsilheight: 0,
            tsilheight: 0,
            sprtopclip: Clip::None,
            sprbottomclip: Clip::None,
            maskedtexturecol: None,
        };
        s.rw_scale = self.scale_from_global_angle(
            self.viewangle.wrapping_add(self.v.xtoviewangle[start as usize]),
            rw_normalangle,
            s.rw_distance,
        );
        ds.scale1 = s.rw_scale;
        if stop > start {
            ds.scale2 = self.scale_from_global_angle(
                self.viewangle.wrapping_add(self.v.xtoviewangle[stop as usize]),
                rw_normalangle,
                s.rw_distance,
            );
            s.rw_scalestep = ds.scale2.wrapping_sub(s.rw_scale) / (stop - start);
            ds.scalestep = s.rw_scalestep;
        } else {
            ds.scale2 = ds.scale1;
        }

        let fs = self.w.level.sectors[self.frontsector].clone();
        let mut worldtop = fs.ceilingheight.wrapping_sub(self.viewz);
        let mut worldbottom = fs.floorheight.wrapping_sub(self.viewz);
        let mut worldhigh = 0;
        let mut worldlow = 0;
        let th = |rd: &RenderData, t: i16| rd.textureheight.get(t as usize).copied().unwrap_or(0);
        let tt = |rd: &RenderData, t: i16| rd.texturetranslation.get(t as usize).copied().unwrap_or(0);

        match self.backsector {
            None => {
                s.midtexture = tt(self.rd, side.midtexture);
                s.markfloor = true;
                s.markceiling = true;
                s.rw_midtexturemid = if lflags & ML_DONTPEGBOTTOM != 0 {
                    fs.floorheight.wrapping_add(th(self.rd, side.midtexture)).wrapping_sub(self.viewz)
                } else {
                    worldtop
                };
                s.rw_midtexturemid = s.rw_midtexturemid.wrapping_add(side.rowoffset);
                ds.silhouette = SIL_BOTH;
                ds.sprtopclip = Clip::ScreenHeight;
                ds.sprbottomclip = Clip::NegOne;
                ds.bsilheight = i32::MAX;
                ds.tsilheight = i32::MIN;
            }
            Some(b) => {
                let bs = self.w.level.sectors[b].clone();
                ds.sprtopclip = Clip::None;
                ds.sprbottomclip = Clip::None;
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
                    ds.sprbottomclip = Clip::NegOne;
                    ds.bsilheight = i32::MAX;
                    ds.silhouette |= SIL_BOTTOM;
                }
                if bs.floorheight >= fs.ceilingheight {
                    ds.sprtopclip = Clip::ScreenHeight;
                    ds.tsilheight = i32::MIN;
                    ds.silhouette |= SIL_TOP;
                }
                worldhigh = bs.ceilingheight.wrapping_sub(self.viewz);
                worldlow = bs.floorheight.wrapping_sub(self.viewz);
                if i32::from(fs.ceilingpic) == self.skyflatnum && i32::from(bs.ceilingpic) == self.skyflatnum {
                    worldtop = worldhigh;
                }
                s.markfloor = worldlow != worldbottom || bs.floorpic != fs.floorpic || bs.lightlevel != fs.lightlevel;
                s.markceiling =
                    worldhigh != worldtop || bs.ceilingpic != fs.ceilingpic || bs.lightlevel != fs.lightlevel;
                if bs.ceilingheight <= fs.floorheight || bs.floorheight >= fs.ceilingheight {
                    s.markceiling = true;
                    s.markfloor = true;
                }
                if worldhigh < worldtop {
                    s.toptexture = tt(self.rd, side.toptexture);
                    s.rw_toptexturemid = if lflags & ML_DONTPEGTOP != 0 {
                        worldtop
                    } else {
                        bs.ceilingheight.wrapping_add(th(self.rd, side.toptexture)).wrapping_sub(self.viewz)
                    };
                }
                if worldlow > worldbottom {
                    s.bottomtexture = tt(self.rd, side.bottomtexture);
                    s.rw_bottomtexturemid = if lflags & ML_DONTPEGBOTTOM != 0 { worldtop } else { worldlow };
                }
                s.rw_toptexturemid = s.rw_toptexturemid.wrapping_add(side.rowoffset);
                s.rw_bottomtexturemid = s.rw_bottomtexturemid.wrapping_add(side.rowoffset);
                if side.midtexture != 0 {
                    s.maskedtexture = true;
                    s.maskedbase = self.lastopening as isize - s.rw_x as isize;
                    ds.maskedtexturecol = Some(s.maskedbase);
                    self.lastopening += (s.rw_stopx - s.rw_x) as usize;
                }
            }
        }

        s.segtextured = s.midtexture != 0 || s.toptexture != 0 || s.bottomtexture != 0 || s.maskedtexture;
        if s.segtextured {
            let mut offsetangle = rw_normalangle.wrapping_sub(self.rw_angle1);
            if offsetangle > ANG180 {
                offsetangle = offsetangle.wrapping_neg();
            }
            if offsetangle > ANG90 {
                offsetangle = ANG90;
            }
            let sineval = FINESINE[(offsetangle >> ANGLETOFINESHIFT) as usize];
            s.rw_offset = fixed_mul(hyp, sineval);
            if rw_normalangle.wrapping_sub(self.rw_angle1) < ANG180 {
                s.rw_offset = s.rw_offset.wrapping_neg();
            }
            s.rw_offset = s.rw_offset.wrapping_add(side.textureoffset).wrapping_add(seg.offset);
            s.rw_centerangle = ANG90.wrapping_add(self.viewangle).wrapping_sub(rw_normalangle);
            if self.fixedcolormap.is_none() {
                let mut lightnum = (i32::from(fs.lightlevel) >> LIGHTSEGSHIFT) + self.extralight;
                if v1.y == v2.y {
                    lightnum -= 1;
                } else if v1.x == v2.x {
                    lightnum += 1;
                }
                self.walllights = self.v.scalelight[lightnum.clamp(0, LIGHTLEVELS as i32 - 1) as usize];
            }
        }
        if fs.floorheight >= self.viewz {
            s.markfloor = false;
        }
        if fs.ceilingheight <= self.viewz && i32::from(fs.ceilingpic) != self.skyflatnum {
            s.markceiling = false;
        }
        worldtop >>= 4;
        worldbottom >>= 4;
        let cy4 = self.v.centeryfrac >> 4;
        s.topstep = fixed_mul(s.rw_scalestep, worldtop).wrapping_neg();
        s.topfrac = cy4.wrapping_sub(fixed_mul(worldtop, s.rw_scale));
        s.bottomstep = fixed_mul(s.rw_scalestep, worldbottom).wrapping_neg();
        s.bottomfrac = cy4.wrapping_sub(fixed_mul(worldbottom, s.rw_scale));
        if self.backsector.is_some() {
            worldhigh >>= 4;
            worldlow >>= 4;
            if worldhigh < worldtop {
                s.pixhigh = cy4.wrapping_sub(fixed_mul(worldhigh, s.rw_scale));
                s.pixhighstep = fixed_mul(s.rw_scalestep, worldhigh).wrapping_neg();
            }
            if worldlow > worldbottom {
                s.pixlow = cy4.wrapping_sub(fixed_mul(worldlow, s.rw_scale));
                s.pixlowstep = fixed_mul(s.rw_scalestep, worldlow).wrapping_neg();
            }
        }
        if s.markceiling {
            if let Some(cp) = self.ceilingplane {
                self.ceilingplane = Some(self.check_plane(cp, s.rw_x, s.rw_stopx - 1));
            }
        }
        if s.markfloor {
            if let Some(fp) = self.floorplane {
                self.floorplane = Some(self.check_plane(fp, s.rw_x, s.rw_stopx - 1));
            }
        }
        self.render_seg_loop(&mut s);

        let n = (s.rw_stopx - start) as usize;
        if (ds.silhouette & SIL_TOP != 0 || s.maskedtexture) && ds.sprtopclip == Clip::None {
            let base = self.lastopening as isize - start as isize;
            for k in 0..n {
                let v = self.ceilingclip[start as usize + k];
                self.set_opening(base, start + k as i32, v);
            }
            ds.sprtopclip = Clip::Open(base);
            self.lastopening += n;
        }
        if (ds.silhouette & SIL_BOTTOM != 0 || s.maskedtexture) && ds.sprbottomclip == Clip::None {
            let base = self.lastopening as isize - start as isize;
            for k in 0..n {
                let v = self.floorclip[start as usize + k];
                self.set_opening(base, start + k as i32, v);
            }
            ds.sprbottomclip = Clip::Open(base);
            self.lastopening += n;
        }
        if s.maskedtexture && ds.silhouette & SIL_TOP == 0 {
            ds.silhouette |= SIL_TOP;
            ds.tsilheight = i32::MIN;
        }
        if s.maskedtexture && ds.silhouette & SIL_BOTTOM == 0 {
            ds.silhouette |= SIL_BOTTOM;
            ds.bsilheight = i32::MAX;
        }
        self.drawsegs.push(ds);
    }

    /// `R_RenderSegLoop`.
    fn render_seg_loop(&mut self, s: &mut SegLoop) {
        while s.rw_x < s.rw_stopx {
            let x = s.rw_x as usize;
            let mut yl = (s.topfrac.wrapping_add(HEIGHTUNIT - 1)) >> HEIGHTBITS;
            if yl < i32::from(self.ceilingclip[x]) + 1 {
                yl = i32::from(self.ceilingclip[x]) + 1;
            }
            if s.markceiling {
                let top = i32::from(self.ceilingclip[x]) + 1;
                let mut bottom = yl - 1;
                if bottom >= i32::from(self.floorclip[x]) {
                    bottom = i32::from(self.floorclip[x]) - 1;
                }
                if top <= bottom {
                    if let Some(cp) = self.ceilingplane {
                        let p = &mut self.r.visplanes[cp];
                        p.top[x + 1] = top as u8;
                        p.bottom[x + 1] = bottom as u8;
                    }
                }
            }
            let mut yh = s.bottomfrac >> HEIGHTBITS;
            if yh >= i32::from(self.floorclip[x]) {
                yh = i32::from(self.floorclip[x]) - 1;
            }
            if s.markfloor {
                let mut top = yh + 1;
                let bottom = i32::from(self.floorclip[x]) - 1;
                if top <= i32::from(self.ceilingclip[x]) {
                    top = i32::from(self.ceilingclip[x]) + 1;
                }
                if top <= bottom {
                    if let Some(fp) = self.floorplane {
                        let p = &mut self.r.visplanes[fp];
                        p.top[x + 1] = top as u8;
                        p.bottom[x + 1] = bottom as u8;
                    }
                }
            }
            let mut texturecolumn = 0;
            let mut colormap = 0;
            let mut iscale = 0;
            if s.segtextured {
                let angle = (s.rw_centerangle.wrapping_add(self.v.xtoviewangle[x]) >> ANGLETOFINESHIFT) as usize;
                // finetangent has FINEANGLES / 2 entries; the C reads past
                // its end here (angle up to 8191), see `tables::finetangent`.
                texturecolumn = s.rw_offset.wrapping_sub(fixed_mul(finetangent(angle), s.rw_distance));
                texturecolumn >>= FRACBITS;
                let index = ((s.rw_scale >> LIGHTSCALESHIFT) as u32 as usize).min(MAXLIGHTSCALE - 1);
                colormap = self.walllights[index];
                iscale = (0xffff_ffffu32 / (s.rw_scale as u32)) as i32;
            }
            if s.midtexture != 0 {
                if let Some(src) = self.texture_column(s.midtexture, texturecolumn) {
                    self.draw_column(ColKind::Base, s.rw_x, yl, yh, iscale, s.rw_midtexturemid, colormap, &src);
                }
                self.ceilingclip[x] = self.v.viewheight as i16;
                self.floorclip[x] = -1;
            } else {
                if s.toptexture != 0 {
                    let mut mid = s.pixhigh >> HEIGHTBITS;
                    s.pixhigh = s.pixhigh.wrapping_add(s.pixhighstep);
                    if mid >= i32::from(self.floorclip[x]) {
                        mid = i32::from(self.floorclip[x]) - 1;
                    }
                    if mid >= yl {
                        if let Some(src) = self.texture_column(s.toptexture, texturecolumn) {
                            self.draw_column(
                                ColKind::Base,
                                s.rw_x,
                                yl,
                                mid,
                                iscale,
                                s.rw_toptexturemid,
                                colormap,
                                &src,
                            );
                        }
                        self.ceilingclip[x] = mid as i16;
                    } else {
                        self.ceilingclip[x] = (yl - 1) as i16;
                    }
                } else if s.markceiling {
                    self.ceilingclip[x] = (yl - 1) as i16;
                }
                if s.bottomtexture != 0 {
                    let mut mid = (s.pixlow.wrapping_add(HEIGHTUNIT - 1)) >> HEIGHTBITS;
                    s.pixlow = s.pixlow.wrapping_add(s.pixlowstep);
                    if mid <= i32::from(self.ceilingclip[x]) {
                        mid = i32::from(self.ceilingclip[x]) + 1;
                    }
                    if mid <= yh {
                        if let Some(src) = self.texture_column(s.bottomtexture, texturecolumn) {
                            self.draw_column(
                                ColKind::Base,
                                s.rw_x,
                                mid,
                                yh,
                                iscale,
                                s.rw_bottomtexturemid,
                                colormap,
                                &src,
                            );
                        }
                        self.floorclip[x] = mid as i16;
                    } else {
                        self.floorclip[x] = (yh + 1) as i16;
                    }
                } else if s.markfloor {
                    self.floorclip[x] = (yh + 1) as i16;
                }
                if s.maskedtexture {
                    self.set_opening(s.maskedbase, s.rw_x, texturecolumn as i16);
                }
            }
            s.rw_scale = s.rw_scale.wrapping_add(s.rw_scalestep);
            s.topfrac = s.topfrac.wrapping_add(s.topstep);
            s.bottomfrac = s.bottomfrac.wrapping_add(s.bottomstep);
            s.rw_x += 1;
        }
    }

    // ------------------------------------------------------------ r_things

    fn clip_at(&self, c: Clip, x: i32) -> i32 {
        match c {
            Clip::None => 0,
            Clip::ScreenHeight => self.v.viewheight,
            Clip::NegOne => -1,
            Clip::Open(base) => i32::from(self.opening(base, x)),
            Clip::SprBot => i32::from(self.clipbot[x as usize]),
            Clip::SprTop => i32::from(self.cliptop[x as usize]),
        }
    }

    /// `R_DrawMaskedColumn`: the posts of the column at `src`.
    #[allow(clippy::too_many_arguments)]
    fn draw_masked_column(
        &mut self,
        kind: ColKind,
        x: i32,
        src: &Source,
        sprtopscreen: Fixed,
        spryscale: Fixed,
        iscale: Fixed,
        texturemid: Fixed,
        colormap: usize,
        mfloorclip: Clip,
        mceilingclip: Clip,
    ) {
        let mut p: isize = 0;
        let limit = src.data.len() as isize + 256;
        loop {
            let topdelta = src.at(p);
            if topdelta == 0xff || src.start + p > limit {
                break;
            }
            let length = src.at(p + 1);
            let topscreen = sprtopscreen.wrapping_add(spryscale.wrapping_mul(i32::from(topdelta)));
            let bottomscreen = topscreen.wrapping_add(spryscale.wrapping_mul(i32::from(length)));
            let mut yl = (topscreen.wrapping_add(FRACUNIT - 1)) >> FRACBITS;
            let mut yh = (bottomscreen.wrapping_sub(1)) >> FRACBITS;
            let fc = self.clip_at(mfloorclip, x);
            if yh >= fc {
                yh = fc - 1;
            }
            let cc = self.clip_at(mceilingclip, x);
            if yl <= cc {
                yl = cc + 1;
            }
            if yl <= yh {
                let s = Source { data: Rc::clone(&src.data), start: src.start + p + 3 };
                let tm = texturemid.wrapping_sub(i32::from(topdelta) << FRACBITS);
                self.draw_column(kind, x, yl, yh, iscale, tm, colormap, &s);
            }
            p += isize::from(length) + 4;
        }
    }

    /// `R_RenderMaskedSegRange`.
    fn render_masked_seg_range(&mut self, dsi: usize, x1: i32, x2: i32) {
        let ds = self.drawsegs[dsi];
        let seg = self.w.level.segs[ds.curline];
        let fs = self.w.level.sectors[seg.frontsector].clone();
        let Some(b) = (match seg.backsector {
            BackSector::Sector(b) => Some(b),
            _ => None,
        }) else {
            return;
        };
        let bs = self.w.level.sectors[b].clone();
        let side = self.w.level.sides[seg.sidedef];
        let texnum = self.rd.texturetranslation.get(side.midtexture as usize).copied().unwrap_or(0);
        let v1 = self.w.level.vertexes[seg.v1];
        let v2 = self.w.level.vertexes[seg.v2];
        let mut lightnum = (i32::from(fs.lightlevel) >> LIGHTSEGSHIFT) + self.extralight;
        if v1.y == v2.y {
            lightnum -= 1;
        } else if v1.x == v2.x {
            lightnum += 1;
        }
        let walllights = self.v.scalelight[lightnum.clamp(0, LIGHTLEVELS as i32 - 1) as usize];
        let Some(mbase) = ds.maskedtexturecol else { return };
        let rw_scalestep = ds.scalestep;
        let mut spryscale = ds.scale1.wrapping_add((x1 - ds.x1).wrapping_mul(rw_scalestep));
        let lflags = self.w.level.lines[seg.linedef].flags;
        let th = self.rd.textureheight.get(texnum as usize).copied().unwrap_or(0);
        let mut texturemid = if lflags & ML_DONTPEGBOTTOM != 0 {
            fs.floorheight.max(bs.floorheight).wrapping_add(th).wrapping_sub(self.viewz)
        } else {
            fs.ceilingheight.min(bs.ceilingheight).wrapping_sub(self.viewz)
        };
        texturemid = texturemid.wrapping_add(side.rowoffset);
        let mut colormap = self.fixedcolormap.unwrap_or(0);
        for x in x1..=x2 {
            let col = self.opening(mbase, x);
            if col != i16::MAX {
                if self.fixedcolormap.is_none() {
                    let index = ((spryscale >> LIGHTSCALESHIFT) as u32 as usize).min(MAXLIGHTSCALE - 1);
                    colormap = walllights[index];
                }
                let sprtopscreen = self.v.centeryfrac.wrapping_sub(fixed_mul(texturemid, spryscale));
                let iscale = (0xffff_ffffu32 / (spryscale as u32)) as i32;
                if let Some(src) = self.texture_column(texnum, i32::from(col)) {
                    let s = Source { data: src.data, start: src.start - 3 };
                    self.draw_masked_column(
                        ColKind::Base,
                        x,
                        &s,
                        sprtopscreen,
                        spryscale,
                        iscale,
                        texturemid,
                        colormap,
                        ds.sprbottomclip,
                        ds.sprtopclip,
                    );
                }
                self.set_opening(mbase, x, i16::MAX);
            }
            spryscale = spryscale.wrapping_add(rw_scalestep);
        }
    }

    /// `R_AddSprites`.
    fn add_sprites(&mut self, sec: usize) {
        if self.w.level.sectors[sec].validcount == self.w.validcount {
            return;
        }
        self.w.level.sectors[sec].validcount = self.w.validcount;
        self.spritelights = self.lightrow(i32::from(self.w.level.sectors[sec].lightlevel));
        let mut t = self.w.level.sectors[sec].thinglist;
        while let Some(id) = t {
            self.project_sprite(id);
            t = self.w.mo(id).snext;
        }
    }

    /// `R_ProjectSprite`.
    fn project_sprite(&mut self, id: usize) {
        let m = self.w.mo(id);
        let (mx, my, mz, mangle, msprite, mframe, mflags) = (m.x, m.y, m.z, m.angle, m.sprite, m.frame, m.flags);
        let tr_x = mx.wrapping_sub(self.viewx);
        let tr_y = my.wrapping_sub(self.viewy);
        let gxt = fixed_mul(tr_x, self.viewcos);
        let gyt = fixed_mul(tr_y, self.viewsin).wrapping_neg();
        let tz = gxt.wrapping_sub(gyt);
        if tz < MINZ {
            return;
        }
        let xscale = fixed_div(self.v.projection, tz);
        let gxt = fixed_mul(tr_x, self.viewsin).wrapping_neg();
        let gyt = fixed_mul(tr_y, self.viewcos);
        let mut tx = gyt.wrapping_add(gxt).wrapping_neg();
        if tx.wrapping_abs() > tz << 2 {
            return;
        }
        if msprite as u32 >= self.rd.numsprites() as u32 {
            self.fail(WadError(format!("R_ProjectSprite: invalid sprite number {msprite} ")));
            return;
        }
        let sprdef = &self.rd.sprites[msprite as usize];
        if (mframe & FF_FRAMEMASK) >= sprdef.numframes() {
            self.fail(WadError(format!("R_ProjectSprite: invalid sprite frame {msprite} : {mframe} ")));
            return;
        }
        let sprframe = sprdef.frames[(mframe & FF_FRAMEMASK) as usize];
        let (lump, flip) = if sprframe.rotate != 0 {
            let ang = self.point_to_angle(mx, my);
            let rot =
                (ang.wrapping_sub(mangle).wrapping_add((crate::tables::ANG45 / 2).wrapping_mul(9)) >> 29) as usize;
            (i32::from(sprframe.lump[rot]), sprframe.flip[rot] != 0)
        } else {
            (i32::from(sprframe.lump[0]), sprframe.flip[0] != 0)
        };
        let l = lump as usize;
        tx = tx.wrapping_sub(self.rd.spriteoffset[l]);
        let x1 = (self.v.centerxfrac.wrapping_add(fixed_mul(tx, xscale))) >> FRACBITS;
        if x1 > self.v.viewwidth {
            return;
        }
        tx = tx.wrapping_add(self.rd.spritewidth[l]);
        let x2 = ((self.v.centerxfrac.wrapping_add(fixed_mul(tx, xscale))) >> FRACBITS) - 1;
        if x2 < 0 {
            return;
        }
        if self.vissprites.len() == MAXVISSPRITES {
            return;
        }
        let gzt = mz.wrapping_add(self.rd.spritetopoffset[l]);
        let iscale = fixed_div(FRACUNIT, xscale);
        let mut vis = VisSprite {
            mobjflags: mflags,
            scale: xscale << self.v.detailshift,
            gx: mx,
            gy: my,
            gz: mz,
            gzt,
            texturemid: gzt.wrapping_sub(self.viewz),
            x1: x1.max(0),
            x2: if x2 >= self.v.viewwidth { self.v.viewwidth - 1 } else { x2 },
            startfrac: 0,
            xiscale: iscale,
            patch: lump,
            colormap: None,
        };
        if flip {
            vis.startfrac = self.rd.spritewidth[l] - 1;
            vis.xiscale = iscale.wrapping_neg();
        }
        if vis.x1 > x1 {
            vis.startfrac = vis.startfrac.wrapping_add(vis.xiscale.wrapping_mul(vis.x1 - x1));
        }
        vis.colormap = if mflags & MF_SHADOW != 0 {
            None
        } else if let Some(fc) = self.fixedcolormap {
            Some(fc)
        } else if mframe & FF_FULLBRIGHT != 0 {
            Some(0)
        } else {
            let index = ((xscale >> (LIGHTSCALESHIFT - self.v.detailshift)) as u32 as usize).min(MAXLIGHTSCALE - 1);
            Some(self.spritelights[index])
        };
        self.vissprites.push(vis);
    }

    /// `R_DrawVisSprite`.
    fn draw_vis_sprite(&mut self, vis: &VisSprite, mfloorclip: Clip, mceilingclip: Clip) {
        let lumpnum = vis.patch + self.rd.firstspritelump;
        let patch = match self.r.lump(self.wad, lumpnum) {
            Ok(p) => p,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let (kind, colormap) = match vis.colormap {
            None => (ColKind::Fuzz, 0),
            Some(c) if vis.mobjflags & MF_TRANSLATION != 0 => {
                let t = ((vis.mobjflags & MF_TRANSLATION) >> (MF_TRANSSHIFT - 8)) as isize - 256;
                (ColKind::Trans(t.max(0) as usize), c)
            }
            Some(c) => (ColKind::Base, c),
        };
        let iscale = vis.xiscale.wrapping_abs() >> self.v.detailshift;
        let texturemid = vis.texturemid;
        let spryscale = vis.scale;
        let sprtopscreen = self.v.centeryfrac.wrapping_sub(fixed_mul(texturemid, spryscale));
        let src0 = Source { data: Rc::clone(&patch), start: 0 };
        let width = i32::from(i16::from_le_bytes([src0.at(0), src0.at(1)]));
        let mut frac = vis.startfrac;
        for x in vis.x1..=vis.x2 {
            let texturecolumn = frac >> FRACBITS;
            if texturecolumn < 0 || texturecolumn >= width {
                self.fail(WadError("R_DrawSpriteRange: bad texturecolumn".into()));
                return;
            }
            let o = 8 + 4 * texturecolumn as isize;
            let ofs = i32::from_le_bytes([src0.at(o), src0.at(o + 1), src0.at(o + 2), src0.at(o + 3)]);
            let col = Source { data: Rc::clone(&patch), start: ofs as isize };
            self.draw_masked_column(
                kind,
                x,
                &col,
                sprtopscreen,
                spryscale,
                iscale,
                texturemid,
                colormap,
                mfloorclip,
                mceilingclip,
            );
            frac = frac.wrapping_add(vis.xiscale);
        }
    }

    /// `R_PointOnSegSide`.
    fn point_on_seg_side(&self, x: Fixed, y: Fixed, segi: usize) -> bool {
        let seg = self.w.level.segs[segi];
        let v1 = self.w.level.vertexes[seg.v1];
        let v2 = self.w.level.vertexes[seg.v2];
        let (lx, ly) = (v1.x, v1.y);
        let ldx = v2.x.wrapping_sub(lx);
        let ldy = v2.y.wrapping_sub(ly);
        if ldx == 0 {
            if x <= lx {
                return ldy > 0;
            }
            return ldy < 0;
        }
        if ldy == 0 {
            if y <= ly {
                return ldx < 0;
            }
            return ldx > 0;
        }
        let dx = x.wrapping_sub(lx);
        let dy = y.wrapping_sub(ly);
        if (ldy ^ ldx ^ dx ^ dy) < 0 {
            return (ldy ^ dx) < 0;
        }
        let left = fixed_mul(ldy >> FRACBITS, dx);
        let right = fixed_mul(dy, ldx >> FRACBITS);
        right >= left
    }

    /// `R_DrawSprite`.
    fn draw_sprite(&mut self, spr: &VisSprite) {
        for x in spr.x1..=spr.x2 {
            self.clipbot[x as usize] = -2;
            self.cliptop[x as usize] = -2;
        }
        for dsi in (0..self.drawsegs.len()).rev() {
            let ds = self.drawsegs[dsi];
            if ds.x1 > spr.x2 || ds.x2 < spr.x1 || (ds.silhouette == 0 && ds.maskedtexturecol.is_none()) {
                continue;
            }
            let r1 = ds.x1.max(spr.x1);
            let r2 = ds.x2.min(spr.x2);
            let (lowscale, scale) = if ds.scale1 > ds.scale2 { (ds.scale2, ds.scale1) } else { (ds.scale1, ds.scale2) };
            if scale < spr.scale || (lowscale < spr.scale && !self.point_on_seg_side(spr.gx, spr.gy, ds.curline)) {
                if ds.maskedtexturecol.is_some() {
                    self.render_masked_seg_range(dsi, r1, r2);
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
                let xu = x as usize;
                if silhouette & SIL_BOTTOM != 0 && self.clipbot[xu] == -2 {
                    self.clipbot[xu] = self.clip_at(ds.sprbottomclip, x) as i16;
                }
                if silhouette & SIL_TOP != 0 && self.cliptop[xu] == -2 {
                    self.cliptop[xu] = self.clip_at(ds.sprtopclip, x) as i16;
                }
            }
        }
        for x in spr.x1..=spr.x2 {
            let xu = x as usize;
            if self.clipbot[xu] == -2 {
                self.clipbot[xu] = self.v.viewheight as i16;
            }
            if self.cliptop[xu] == -2 {
                self.cliptop[xu] = -1;
            }
        }
        self.draw_vis_sprite(spr, Clip::SprBot, Clip::SprTop);
    }

    /// `R_DrawPSprite`.
    fn draw_psprite(&mut self, state: usize, sx: Fixed, sy: Fixed) {
        let st = self.w.states[state];
        let (sprite, frame) = (st.sprite, st.frame);
        if sprite as u32 >= self.rd.numsprites() as u32 {
            self.fail(WadError(format!("R_ProjectSprite: invalid sprite number {sprite} ")));
            return;
        }
        let sprdef = &self.rd.sprites[sprite as usize];
        if (frame & FF_FRAMEMASK) >= sprdef.numframes() {
            self.fail(WadError(format!("R_ProjectSprite: invalid sprite frame {sprite} : {frame} ")));
            return;
        }
        let sprframe = sprdef.frames[(frame & FF_FRAMEMASK) as usize];
        let lump = i32::from(sprframe.lump[0]);
        let flip = sprframe.flip[0] != 0;
        let l = lump as usize;
        let mut tx = sx.wrapping_sub(160 * FRACUNIT);
        tx = tx.wrapping_sub(self.rd.spriteoffset[l]);
        let x1 = (self.v.centerxfrac.wrapping_add(fixed_mul(tx, self.v.pspritescale))) >> FRACBITS;
        if x1 > self.v.viewwidth {
            return;
        }
        tx = tx.wrapping_add(self.rd.spritewidth[l]);
        let x2 = ((self.v.centerxfrac.wrapping_add(fixed_mul(tx, self.v.pspritescale))) >> FRACBITS) - 1;
        if x2 < 0 {
            return;
        }
        let mut vis = VisSprite {
            mobjflags: 0,
            texturemid: (BASEYCENTER << FRACBITS) + FRACUNIT / 2 - sy.wrapping_sub(self.rd.spritetopoffset[l]),
            x1: x1.max(0),
            x2: if x2 >= self.v.viewwidth { self.v.viewwidth - 1 } else { x2 },
            scale: self.v.pspritescale << self.v.detailshift,
            xiscale: self.v.pspriteiscale,
            startfrac: 0,
            patch: lump,
            colormap: None,
            gx: 0,
            gy: 0,
            gz: 0,
            gzt: 0,
        };
        if flip {
            vis.xiscale = self.v.pspriteiscale.wrapping_neg();
            vis.startfrac = self.rd.spritewidth[l] - 1;
        }
        if vis.x1 > x1 {
            vis.startfrac = vis.startfrac.wrapping_add(vis.xiscale.wrapping_mul(vis.x1 - x1));
        }
        let inv = self.w.players[self.pn].powers[PW_INVISIBILITY];
        vis.colormap = if inv > 4 * 32 || inv & 8 != 0 {
            None
        } else if let Some(fc) = self.fixedcolormap {
            Some(fc)
        } else if frame & FF_FULLBRIGHT != 0 {
            Some(0)
        } else {
            Some(self.spritelights[MAXLIGHTSCALE - 1])
        };
        self.draw_vis_sprite(&vis, Clip::ScreenHeight, Clip::NegOne);
    }

    /// `R_DrawPlayerSprites`.
    fn draw_player_sprites(&mut self) {
        let Some(mo) = self.w.players[self.pn].mo else { return };
        let ss = self.w.mo(mo).subsector;
        let sec = self.w.level.subsectors[ss].sector;
        self.spritelights = self.lightrow(i32::from(self.w.level.sectors[sec].lightlevel));
        let psps = self.w.players[self.pn].psprites;
        for psp in psps.iter() {
            if let Some(st) = psp.state {
                self.draw_psprite(st as usize, psp.sx, psp.sy);
            }
        }
    }

    /// `R_DrawMasked`.
    fn draw_masked(&mut self) -> Result<(), WadError> {
        // R_SortVisSprites: a stable sort by scale, farthest first.
        let mut order: Vec<VisSprite> = self.vissprites.clone();
        order.sort_by_key(|v| v.scale);
        for spr in &order {
            self.draw_sprite(spr);
            if self.err.is_some() {
                return self.take_err();
            }
        }
        for dsi in (0..self.drawsegs.len()).rev() {
            if self.drawsegs[dsi].maskedtexturecol.is_some() {
                let (x1, x2) = (self.drawsegs[dsi].x1, self.drawsegs[dsi].x2);
                self.render_masked_seg_range(dsi, x1, x2);
            }
        }
        self.draw_player_sprites();
        self.take_err()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzz_table_balance() {
        assert_eq!(FUZZOFFSET.len(), 50);
        assert_eq!(FUZZOFFSET.iter().filter(|&&o| o > 0).count(), 29);
    }
}
