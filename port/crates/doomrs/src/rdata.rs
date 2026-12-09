//! Textures, flats, sprite lumps, colormaps (r_data.c) and the sprite
//! frame tables (`R_InitSprites` of r_things.c).
//!
//! The zone allocations of the original become vectors. Reads past the end
//! of a lump give zero bytes, as the reference's zone does (every block is
//! followed by zeros, see spec/HARNESS.md).

use crate::wad::{lump_name_hash, Wad, WadError};

/// `sprnames` of info.c: the sprite name of every `spritenum_t`.
pub const SPRNAMES: [&[u8; 4]; 138] = [
    b"TROO", b"SHTG", b"PUNG", b"PISG", b"PISF", b"SHTF", b"SHT2", b"CHGG", b"CHGF", b"MISG",
    b"MISF", b"SAWG", b"PLSG", b"PLSF", b"BFGG", b"BFGF", b"BLUD", b"PUFF", b"BAL1", b"BAL2",
    b"PLSS", b"PLSE", b"MISL", b"BFS1", b"BFE1", b"BFE2", b"TFOG", b"IFOG", b"PLAY", b"POSS",
    b"SPOS", b"VILE", b"FIRE", b"FATB", b"FBXP", b"SKEL", b"MANF", b"FATT", b"CPOS", b"SARG",
    b"HEAD", b"BAL7", b"BOSS", b"BOS2", b"SKUL", b"SPID", b"BSPI", b"APLS", b"APBX", b"CYBR",
    b"PAIN", b"SSWV", b"KEEN", b"BBRN", b"BOSF", b"ARM1", b"ARM2", b"BAR1", b"BEXP", b"FCAN",
    b"BON1", b"BON2", b"BKEY", b"RKEY", b"YKEY", b"BSKU", b"RSKU", b"YSKU", b"STIM", b"MEDI",
    b"SOUL", b"PINV", b"PSTR", b"PINS", b"MEGA", b"SUIT", b"PMAP", b"PVIS", b"CLIP", b"AMMO",
    b"ROCK", b"BROK", b"CELL", b"CELP", b"SHEL", b"SBOX", b"BPAK", b"BFUG", b"MGUN", b"CSAW",
    b"LAUN", b"PLAS", b"SHOT", b"SGN2", b"COLU", b"SMT2", b"GOR1", b"POL2", b"POL5", b"POL4",
    b"POL3", b"POL1", b"POL6", b"GOR2", b"GOR3", b"GOR4", b"GOR5", b"SMIT", b"COL1", b"COL2",
    b"COL3", b"COL4", b"CAND", b"CBRA", b"COL6", b"TRE1", b"TRE2", b"ELEC", b"CEYE", b"FSKU",
    b"COL5", b"TBLU", b"TGRN", b"TRED", b"SMBT", b"SMGT", b"SMRT", b"HDB1", b"HDB2", b"HDB3",
    b"HDB4", b"HDB5", b"HDB6", b"POB1", b"POB2", b"BRS1", b"TLMP", b"TLP2",
];

const FRACBITS: i32 = 16;

/// A byte of `d`, zero past its end.
fn byte_at(d: &[u8], i: i64) -> u8 {
    if i < 0 {
        return 0;
    }
    d.get(i as usize).copied().unwrap_or(0)
}

/// `SHORT(*(short *)(d + i))`.
fn short_at(d: &[u8], i: i64) -> i16 {
    i16::from_le_bytes([byte_at(d, i), byte_at(d, i + 1)])
}

/// `LONG(*(int *)(d + i))`.
fn long_at(d: &[u8], i: i64) -> i32 {
    i32::from_le_bytes([byte_at(d, i), byte_at(d, i + 1), byte_at(d, i + 2), byte_at(d, i + 3)])
}

/// `strncasecmp(a, b, n) == 0`, a missing byte counting as NUL.
fn strncaseeq(a: &[u8], b: &[u8], n: usize) -> bool {
    for i in 0..n {
        let ca = a.get(i).copied().unwrap_or(0);
        let cb = b.get(i).copied().unwrap_or(0);
        if ca.to_ascii_lowercase() != cb.to_ascii_lowercase() {
            return false;
        }
        if ca == 0 {
            return true;
        }
    }
    true
}

/// `texpatch_t`.
#[derive(Clone, Copy, Debug)]
pub struct TexPatch {
    pub originx: i16,
    pub originy: i16,
    pub patch: i32,
}

/// `texture_t`.
#[derive(Clone, Debug)]
pub struct Texture {
    /// The 8 bytes of the definition, as copied with `memcpy`.
    pub name: [u8; 8],
    pub width: i16,
    pub height: i16,
    pub index: i32,
    pub patches: Vec<TexPatch>,
}

impl Texture {
    pub fn patchcount(&self) -> i16 {
        self.patches.len() as i16
    }
}

/// `spriteframe_t`. `rotate` keeps the -1 that `memset(sprtemp, -1, ...)`
/// leaves in a frame no lump touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteFrame {
    pub rotate: i32,
    pub lump: [i16; 8],
    pub flip: [u8; 8],
}

impl SpriteFrame {
    const UNSET: SpriteFrame = SpriteFrame { rotate: -1, lump: [-1; 8], flip: [0xff; 8] };
}

/// `spritedef_t`.
#[derive(Clone, Debug, Default)]
pub struct SpriteDef {
    pub frames: Vec<SpriteFrame>,
}

impl SpriteDef {
    pub fn numframes(&self) -> i32 {
        self.frames.len() as i32
    }
}

/// Where `R_GetColumn` found a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    /// Inside the cached lump `lump`, at byte `ofs`.
    Lump { lump: i32, ofs: i32 },
    /// Inside the texture's composite, at byte `ofs`.
    Composite { ofs: i32 },
}

/// Everything `R_InitData` and `R_InitSprites` set up.
#[derive(Debug, Default)]
pub struct RenderData {
    pub textures: Vec<Texture>,
    /// `textures_hashtable`: each chain in order, earlier textures first.
    hashtable: Vec<Vec<usize>>,
    pub texturewidthmask: Vec<i32>,
    pub textureheight: Vec<i32>,
    pub texturecompositesize: Vec<i32>,
    pub texturecolumnlump: Vec<Vec<i16>>,
    pub texturecolumnofs: Vec<Vec<u16>>,
    pub texturecomposite: Vec<Option<Vec<u8>>>,
    pub texturetranslation: Vec<i32>,

    pub firstflat: i32,
    pub lastflat: i32,
    pub numflats: i32,
    pub flattranslation: Vec<i32>,

    pub firstspritelump: i32,
    pub lastspritelump: i32,
    pub numspritelumps: i32,
    pub spritewidth: Vec<i32>,
    pub spriteoffset: Vec<i32>,
    pub spritetopoffset: Vec<i32>,

    /// The COLORMAP lump.
    pub colormaps: Vec<u8>,

    pub sprites: Vec<SpriteDef>,
}

fn err(s: String) -> WadError {
    WadError(s)
}

/// The NUL-terminated start of an 8-byte name, for messages.
fn cname(n: &[u8]) -> String {
    let end = n.iter().position(|&c| c == 0).unwrap_or(n.len());
    String::from_utf8_lossy(&n[..end]).into_owned()
}

/// `R_DrawColumnInCache`: copies the posts of the column at `col` of
/// `patch` into `cache[cache_at..]`, clipped to `cacheheight`.
fn draw_column_in_cache(patch: &[u8], col: i64, cache: &mut [u8], cache_at: usize, originy: i32, cacheheight: i32) {
    let mut p = col;
    // A well-formed column ends with 0xff; past the lump and its zero
    // padding the original reads memory it does not own, so stop there.
    let limit = patch.len() as i64 + 256;
    while byte_at(patch, p) != 0xff && p <= limit {
        let source = p + 3;
        let length = i32::from(byte_at(patch, p + 1));
        let mut count = length;
        let mut position = originy + i32::from(byte_at(patch, p));
        if position < 0 {
            count += position;
            position = 0;
        }
        if position + count > cacheheight {
            count = cacheheight - position;
        }
        for k in 0..count.max(0) {
            if let Some(dst) = cache.get_mut(cache_at + (position + k) as usize) {
                *dst = byte_at(patch, source + i64::from(k));
            }
        }
        p += i64::from(length) + 4;
    }
}

impl RenderData {
    /// `R_InitData` followed by `R_InitSprites(sprnames)`.
    pub fn init(wad: &mut Wad) -> Result<RenderData, WadError> {
        let mut rd = RenderData::default();
        rd.init_textures(wad)?;
        rd.init_flats(wad)?;
        rd.init_sprite_lumps(wad)?;
        rd.init_colormaps(wad)?;
        rd.init_sprite_defs(wad, &SPRNAMES)?;
        Ok(rd)
    }

    pub fn numtextures(&self) -> i32 {
        self.textures.len() as i32
    }

    pub fn numsprites(&self) -> i32 {
        self.sprites.len() as i32
    }

    /// `R_InitTextures`.
    fn init_textures(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        // PNAMES.
        let names = wad.cache_lump_name(b"PNAMES")?;
        let nummappatches = long_at(names, 0);
        let mut namebufs: Vec<[u8; 8]> = Vec::new();
        for i in 0..i64::from(nummappatches.max(0)) {
            let mut name = [0u8; 8];
            for (k, slot) in name.iter_mut().enumerate() {
                let c = byte_at(names, 4 + i * 8 + k as i64);
                if c == 0 {
                    break;
                }
                *slot = c;
            }
            namebufs.push(name);
        }
        let patchlookup: Vec<i32> = namebufs.iter().map(|n| wad.check_num_for_name(n)).collect();

        // TEXTURE1 and TEXTURE2.
        let maptex1 = wad.cache_lump_name(b"TEXTURE1")?.to_vec();
        let numtextures1 = long_at(&maptex1, 0);
        let maxoff1 = wad.lump_length(wad.get_num_for_name(b"TEXTURE1")? as u32)?;
        let (maptex2, numtextures2, maxoff2) = if wad.check_num_for_name(b"TEXTURE2") != -1 {
            let m = wad.cache_lump_name(b"TEXTURE2")?.to_vec();
            let n = long_at(&m, 0);
            let mo = wad.lump_length(wad.get_num_for_name(b"TEXTURE2")? as u32)?;
            (m, n, mo)
        } else {
            (Vec::new(), 0, 0)
        };
        let numtextures = numtextures1.wrapping_add(numtextures2);
        if numtextures < 0 {
            return Err(err(format!("Z_Malloc: failed on allocation of {} bytes", numtextures.wrapping_mul(8))));
        }
        let n = numtextures as usize;
        self.textures = Vec::with_capacity(n);
        self.texturecolumnlump = Vec::with_capacity(n);
        self.texturecolumnofs = Vec::with_capacity(n);
        self.texturecomposite = vec![None; n];
        self.texturecompositesize = vec![0; n];
        self.texturewidthmask = vec![0; n];
        self.textureheight = vec![0; n];

        // The "really complex printing" needs these lumps to exist.
        wad.get_num_for_name(b"S_START")?;
        wad.get_num_for_name(b"S_END")?;

        let mut maptex: &[u8] = &maptex1;
        let mut maxoff = maxoff1;
        let mut dir: i64 = 4;
        for i in 0..numtextures {
            if i == numtextures1 {
                maptex = &maptex2;
                maxoff = maxoff2;
                dir = 4;
            }
            let offset = long_at(maptex, dir);
            dir += 4;
            if offset > maxoff {
                return Err(err("R_InitTextures: bad texture directory".into()));
            }
            let mt = i64::from(offset);
            let mut name = [0u8; 8];
            for (k, slot) in name.iter_mut().enumerate() {
                *slot = byte_at(maptex, mt + k as i64);
            }
            let width = short_at(maptex, mt + 12);
            let height = short_at(maptex, mt + 14);
            let patchcount = short_at(maptex, mt + 20);
            let mut patches = Vec::with_capacity(patchcount.max(0) as usize);
            for j in 0..i64::from(patchcount.max(0)) {
                let mp = mt + 22 + j * 10;
                let pidx = short_at(maptex, mp + 4);
                // Past the end of patchlookup the zone's padding reads 0.
                let patch = if pidx >= 0 { patchlookup.get(pidx as usize).copied().unwrap_or(0) } else { 0 };
                if patch == -1 {
                    return Err(err(format!("R_InitTextures: Missing patch in texture {}", cname(&name))));
                }
                patches.push(TexPatch { originx: short_at(maptex, mp), originy: short_at(maptex, mp + 2), patch });
            }
            let w = width.max(0) as usize;
            self.texturecolumnlump.push(vec![0; w]);
            self.texturecolumnofs.push(vec![0; w]);
            let mut j: i32 = 1;
            while j * 2 <= i32::from(width) {
                j <<= 1;
            }
            self.texturewidthmask[i as usize] = j - 1;
            self.textureheight[i as usize] = i32::from(height) << FRACBITS;
            self.textures.push(Texture { name, width, height, index: 0, patches });
        }

        for i in 0..n {
            self.generate_lookup(wad, i)?;
        }

        self.texturetranslation = (0..=numtextures).map(|i| if i < numtextures { i } else { 0 }).collect();

        // GenerateTextureHashTable: earlier textures stay first in a chain.
        self.hashtable = vec![Vec::new(); n];
        for i in 0..n {
            self.textures[i].index = i as i32;
            let key = (lump_name_hash(&self.textures[i].name) % n as u32) as usize;
            self.hashtable[key].push(i);
        }
        Ok(())
    }

    /// `R_GenerateLookup`.
    fn generate_lookup(&mut self, wad: &mut Wad, texnum: usize) -> Result<(), WadError> {
        self.texturecomposite[texnum] = None;
        self.texturecompositesize[texnum] = 0;
        let tex = &self.textures[texnum];
        let width = i32::from(tex.width);
        let height = i32::from(tex.height);
        let mut patchcount = vec![0u8; width.max(0) as usize];
        let collump = &mut self.texturecolumnlump[texnum];
        let colofs = &mut self.texturecolumnofs[texnum];
        for p in &tex.patches {
            let realpatch = wad.cache_lump_num(p.patch)?;
            let x1 = i32::from(p.originx);
            let mut x2 = x1 + i32::from(short_at(realpatch, 0));
            let mut x = x1.max(0);
            if x2 > width {
                x2 = width;
            }
            while x < x2 {
                let xi = x as usize;
                patchcount[xi] = patchcount[xi].wrapping_add(1);
                collump[xi] = p.patch as i16;
                colofs[xi] = long_at(realpatch, 8 + 4 * i64::from(x - x1)).wrapping_add(3) as u16;
                x += 1;
            }
        }
        for x in 0..width.max(0) as usize {
            if patchcount[x] == 0 {
                // "R_GenerateLookup: column without a patch": printed, and
                // the rest of the texture is left as it is.
                return Ok(());
            }
            if patchcount[x] > 1 {
                collump[x] = -1;
                colofs[x] = self.texturecompositesize[texnum] as u16;
                if self.texturecompositesize[texnum] > 0x10000 - height {
                    return Err(err(format!("R_GenerateLookup: texture {texnum} is >64k")));
                }
                self.texturecompositesize[texnum] += height;
            }
        }
        Ok(())
    }

    /// `R_GenerateComposite`.
    pub fn generate_composite(&mut self, wad: &mut Wad, texnum: usize) -> Result<(), WadError> {
        let size = self.texturecompositesize[texnum].max(0) as usize;
        let mut block = vec![0u8; size];
        let tex = &self.textures[texnum];
        let collump = &self.texturecolumnlump[texnum];
        let colofs = &self.texturecolumnofs[texnum];
        let width = i32::from(tex.width);
        for p in &tex.patches {
            let realpatch = wad.cache_lump_num(p.patch)?;
            let x1 = i32::from(p.originx);
            let mut x2 = x1 + i32::from(short_at(realpatch, 0));
            let mut x = x1.max(0);
            if x2 > width {
                x2 = width;
            }
            while x < x2 {
                let xi = x as usize;
                if collump[xi] < 0 {
                    let col = i64::from(long_at(realpatch, 8 + 4 * i64::from(x - x1)));
                    draw_column_in_cache(
                        realpatch,
                        col,
                        &mut block,
                        usize::from(colofs[xi]),
                        i32::from(p.originy),
                        i32::from(tex.height),
                    );
                }
                x += 1;
            }
        }
        self.texturecomposite[texnum] = Some(block);
        Ok(())
    }

    /// `R_GetColumn`: builds the composite when the column needs it.
    pub fn get_column(&mut self, wad: &mut Wad, tex: usize, col: i32) -> Result<Column, WadError> {
        let col = (col & self.texturewidthmask[tex]) as usize;
        let lump = i32::from(self.texturecolumnlump[tex][col]);
        let ofs = i32::from(self.texturecolumnofs[tex][col]);
        if lump > 0 {
            return Ok(Column::Lump { lump, ofs });
        }
        if self.texturecomposite[tex].is_none() {
            self.generate_composite(wad, tex)?;
        }
        Ok(Column::Composite { ofs })
    }

    /// `R_InitFlats`.
    fn init_flats(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        self.firstflat = wad.get_num_for_name(b"F_START")? + 1;
        self.lastflat = wad.get_num_for_name(b"F_END")? - 1;
        self.numflats = self.lastflat - self.firstflat + 1;
        self.flattranslation = (0..=self.numflats.max(0)).map(|i| if i < self.numflats { i } else { 0 }).collect();
        Ok(())
    }

    /// `R_InitSpriteLumps`.
    fn init_sprite_lumps(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        self.firstspritelump = wad.get_num_for_name(b"S_START")? + 1;
        self.lastspritelump = wad.get_num_for_name(b"S_END")? - 1;
        self.numspritelumps = self.lastspritelump - self.firstspritelump + 1;
        if self.numspritelumps < 0 {
            return Err(err(format!("Z_Malloc: failed on allocation of {} bytes", self.numspritelumps.wrapping_mul(4))));
        }
        for i in 0..self.numspritelumps {
            let patch = wad.cache_lump_num(self.firstspritelump + i)?;
            self.spritewidth.push(i32::from(short_at(patch, 0)) << FRACBITS);
            self.spriteoffset.push(i32::from(short_at(patch, 4)) << FRACBITS);
            self.spritetopoffset.push(i32::from(short_at(patch, 6)) << FRACBITS);
        }
        Ok(())
    }

    /// `R_InitColormaps`.
    fn init_colormaps(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        let lump = wad.get_num_for_name(b"COLORMAP")?;
        self.colormaps = wad.cache_lump_num(lump)?.to_vec();
        Ok(())
    }

    /// `R_InitSpriteDefs`.
    fn init_sprite_defs(&mut self, wad: &Wad, namelist: &[&[u8; 4]]) -> Result<(), WadError> {
        self.sprites = Vec::with_capacity(namelist.len());
        let start = self.firstspritelump - 1;
        let end = self.lastspritelump + 1;
        for spritename in namelist {
            let spritename: &[u8] = &spritename[..];
            let mut sprtemp = [SpriteFrame::UNSET; 29];
            let mut maxframe: i32 = -1;
            for l in (start + 1)..end {
                let lname = wad.lumps[l as usize].name;
                if !strncaseeq(&lname, spritename, 4) {
                    continue;
                }
                let frame = i32::from(lname[4] as i8) - i32::from(b'A');
                let rotation = i32::from(lname[5] as i8) - i32::from(b'0');
                install_sprite_lump(&mut sprtemp, &mut maxframe, spritename, l, self.firstspritelump, frame, rotation, false)?;
                if lname[6] != 0 {
                    let frame = i32::from(lname[6] as i8) - i32::from(b'A');
                    let rotation = i32::from(lname[7] as i8) - i32::from(b'0');
                    install_sprite_lump(&mut sprtemp, &mut maxframe, spritename, l, self.firstspritelump, frame, rotation, true)?;
                }
            }
            if maxframe == -1 {
                self.sprites.push(SpriteDef::default());
                continue;
            }
            maxframe += 1;
            let sname = String::from_utf8_lossy(spritename).into_owned();
            for (frame, f) in sprtemp.iter().enumerate().take(maxframe as usize) {
                let fc = char::from(b'A'.wrapping_add(frame as u8));
                match f.rotate {
                    -1 => return Err(err(format!("R_InitSprites: No patches found for {sname} frame {fc}"))),
                    1 => {
                        if f.lump.contains(&-1) {
                            return Err(err(format!("R_InitSprites: Sprite {sname} frame {fc} is missing rotations")));
                        }
                    }
                    _ => {}
                }
            }
            self.sprites.push(SpriteDef { frames: sprtemp[..maxframe as usize].to_vec() });
        }
        Ok(())
    }

    /// `R_CheckTextureNumForName`.
    pub fn check_texture_num_for_name(&self, name: &[u8]) -> i32 {
        if name.first() == Some(&b'-') {
            return 0;
        }
        if self.hashtable.is_empty() {
            // `% numtextures` by zero: the original would crash.
            return -1;
        }
        let key = (lump_name_hash(name) % self.hashtable.len() as u32) as usize;
        for &t in &self.hashtable[key] {
            if strncaseeq(&self.textures[t].name, name, 8) {
                return self.textures[t].index;
            }
        }
        -1
    }

    /// `R_TextureNumForName`.
    pub fn texture_num_for_name(&self, name: &[u8]) -> Result<i32, WadError> {
        let i = self.check_texture_num_for_name(name);
        if i == -1 {
            return Err(err(format!("R_TextureNumForName: {} not found", String::from_utf8_lossy(name))));
        }
        Ok(i)
    }

    /// `R_FlatNumForName`.
    pub fn flat_num_for_name(&self, wad: &Wad, name: &[u8]) -> Result<i32, WadError> {
        let i = wad.check_num_for_name(name);
        if i == -1 {
            let n: Vec<u8> = name.iter().take(8).copied().collect();
            return Err(err(format!("R_FlatNumForName: {} not found", cname(&n))));
        }
        Ok(i - self.firstflat)
    }
}

/// `R_InstallSpriteLump`.
#[allow(clippy::too_many_arguments)]
fn install_sprite_lump(
    sprtemp: &mut [SpriteFrame; 29],
    maxframe: &mut i32,
    spritename: &[u8],
    lump: i32,
    firstspritelump: i32,
    frame: i32,
    rotation: i32,
    flipped: bool,
) -> Result<(), WadError> {
    let sname = String::from_utf8_lossy(spritename).into_owned();
    // Both are passed as unsigned: a negative value is huge.
    let (frame, rotation) = (frame as u32, rotation as u32);
    if frame >= 29 || rotation > 8 {
        return Err(err(format!("R_InstallSpriteLump: Bad frame characters in lump {lump}")));
    }
    if frame as i32 > *maxframe {
        *maxframe = frame as i32;
    }
    let fc = char::from(b'A' + frame as u8);
    let f = &mut sprtemp[frame as usize];
    if rotation == 0 {
        if f.rotate == 0 {
            return Err(err(format!("R_InitSprites: Sprite {sname} frame {fc} has multip rot=0 lump")));
        }
        if f.rotate == 1 {
            return Err(err(format!("R_InitSprites: Sprite {sname} frame {fc} has rotations and a rot=0 lump")));
        }
        f.rotate = 0;
        for r in 0..8 {
            f.lump[r] = (lump - firstspritelump) as i16;
            f.flip[r] = u8::from(flipped);
        }
        return Ok(());
    }
    if f.rotate == 0 {
        return Err(err(format!("R_InitSprites: Sprite {sname} frame {fc} has rotations and a rot=0 lump")));
    }
    f.rotate = 1;
    let r = (rotation - 1) as usize;
    if f.lump[r] != -1 {
        let rc = char::from(b'1' + r as u8);
        return Err(err(format!("R_InitSprites: Sprite {sname} : {fc} : {rc} has two lumps mapped to it")));
    }
    f.lump[r] = (lump - firstspritelump) as i16;
    f.flip[r] = u8::from(flipped);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_in_cache_clips() {
        // One post: topdelta 1, length 3, pad, bytes 7 8 9, pad, end.
        let patch = [1u8, 3, 0, 7, 8, 9, 0, 0xff];
        let mut cache = [0u8; 4];
        // Clipped at the top, the original still copies from the post's
        // first byte (it does not advance `source`).
        draw_column_in_cache(&patch, 0, &mut cache, 0, -2, 4);
        assert_eq!(cache, [7, 8, 0, 0]);
        let mut cache = [0u8; 4];
        draw_column_in_cache(&patch, 0, &mut cache, 0, 1, 4);
        assert_eq!(cache, [0, 0, 7, 8]);
    }

    #[test]
    fn sprite_rotations() {
        let mut t = [SpriteFrame::UNSET; 29];
        let mut mf = -1;
        install_sprite_lump(&mut t, &mut mf, b"TROO", 10, 5, 0, 0, false).unwrap();
        assert_eq!(t[0].rotate, 0);
        assert_eq!(t[0].lump, [5; 8]);
        assert!(install_sprite_lump(&mut t, &mut mf, b"TROO", 11, 5, 0, 1, false).is_err());
        install_sprite_lump(&mut t, &mut mf, b"TROO", 12, 5, 2, 3, true).unwrap();
        assert_eq!(mf, 2);
        assert_eq!(t[2].rotate, 1);
        assert_eq!(t[2].lump[2], 7);
        assert_eq!(t[2].flip[2], 1);
        assert!(install_sprite_lump(&mut t, &mut mf, b"TROO", 12, 5, -1, 3, true).is_err());
    }
}
