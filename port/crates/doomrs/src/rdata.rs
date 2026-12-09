//! Textures, flats, colormaps and sprite setup: `R_InitData` and
//! `R_InitSprites` of doomgeneric (r_data.c, r_things.c, info.c).

use crate::patch::PatchBytes;
use crate::wad::{lump_name_hash, Wad, WadError};

pub const FRACBITS: i32 = 16;

/// The names `R_InitSprites` walks: `sprnames` of info.c.
pub const SPRNAMES: [&[u8]; 138] = [
    b"TROO", b"SHTG", b"PUNG", b"PISG", b"PISF", b"SHTF",
    b"SHT2", b"CHGG", b"CHGF", b"MISG", b"MISF", b"SAWG",
    b"PLSG", b"PLSF", b"BFGG", b"BFGF", b"BLUD", b"PUFF",
    b"BAL1", b"BAL2", b"PLSS", b"PLSE", b"MISL", b"BFS1",
    b"BFE1", b"BFE2", b"TFOG", b"IFOG", b"PLAY", b"POSS",
    b"SPOS", b"VILE", b"FIRE", b"FATB", b"FBXP", b"SKEL",
    b"MANF", b"FATT", b"CPOS", b"SARG", b"HEAD", b"BAL7",
    b"BOSS", b"BOS2", b"SKUL", b"SPID", b"BSPI", b"APLS",
    b"APBX", b"CYBR", b"PAIN", b"SSWV", b"KEEN", b"BBRN",
    b"BOSF", b"ARM1", b"ARM2", b"BAR1", b"BEXP", b"FCAN",
    b"BON1", b"BON2", b"BKEY", b"RKEY", b"YKEY", b"BSKU",
    b"RSKU", b"YSKU", b"STIM", b"MEDI", b"SOUL", b"PINV",
    b"PSTR", b"PINS", b"MEGA", b"SUIT", b"PMAP", b"PVIS",
    b"CLIP", b"AMMO", b"ROCK", b"BROK", b"CELL", b"CELP",
    b"SHEL", b"SBOX", b"BPAK", b"BFUG", b"MGUN", b"CSAW",
    b"LAUN", b"PLAS", b"SHOT", b"SGN2", b"COLU", b"SMT2",
    b"GOR1", b"POL2", b"POL5", b"POL4", b"POL3", b"POL1",
    b"POL6", b"GOR2", b"GOR3", b"GOR4", b"GOR5", b"SMIT",
    b"COL1", b"COL2", b"COL3", b"COL4", b"CAND", b"CBRA",
    b"COL6", b"TRE1", b"TRE2", b"ELEC", b"CEYE", b"FSKU",
    b"COL5", b"TBLU", b"TGRN", b"TRED", b"SMBT", b"SMGT",
    b"SMRT", b"HDB1", b"HDB2", b"HDB3", b"HDB4", b"HDB5",
    b"HDB6", b"POB1", b"POB2", b"BRS1", b"TLMP", b"TLP2",
];

/// `strncasecmp`: equal over the first `n` bytes, stopping at either's NUL.
fn strncasecmp(a: &[u8], b: &[u8], n: usize) -> bool {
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

/// The bytes up to the first NUL, as the C's `%s` would print them.
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

/// One patch of a texture definition: `texpatch_t` of r_data.c.
#[derive(Clone, Copy, Debug)]
pub struct TexPatch {
    pub originx: i16,
    pub originy: i16,
    /// The patch's lump number, resolved through PNAMES.
    pub patch: i32,
}

/// One texture: `texture_t` of r_data.c.
#[derive(Clone, Debug)]
pub struct Texture {
    pub name: [u8; 8],
    pub width: i16,
    pub height: i16,
    pub patchcount: i16,
    pub patches: Vec<TexPatch>,
    /// `texturecolumnlump`: the lump backing each column, -1 when the column
    /// is shared and so belongs to the composite.
    pub columnlump: Vec<i16>,
    /// `texturecolumnofs`.
    pub columnofs: Vec<u16>,
    /// `texturewidthmask`.
    pub widthmask: i32,
    /// `texturecompositesize`.
    pub compositesize: i32,
    /// `texturecomposite`, drawn on first use.
    pub composite: Option<Vec<u8>>,
    index: i32,
    next: Option<usize>,
}

/// One sprite frame: `spriteframe_t` of r_things.c.
#[derive(Clone, Copy, Debug)]
pub struct SpriteFrame {
    /// -1 before any lump is installed, 0 for a frame with one lump, 1 for a
    /// frame with eight rotations.
    pub rotate: i32,
    pub lump: [i16; 8],
    pub flip: [u8; 8],
}

/// One sprite: `spritedef_t` of r_things.c.
#[derive(Clone, Debug)]
pub struct Sprite {
    pub numframes: i32,
    pub frames: Vec<SpriteFrame>,
}

/// Everything `R_InitData` and `R_InitSprites` load.
pub struct RData {
    /// `numtextures` and `textures`.
    pub textures: Vec<Texture>,
    /// `texthashtable`.
    texthash: Vec<Option<usize>>,
    /// `firstflat` and `numflats`.
    pub firstflat: i32,
    pub numflats: i32,
    /// `firstspritelump`, `lastspritelump` and `numspritelumps`.
    pub firstspritelump: i32,
    pub lastspritelump: i32,
    pub numspritelumps: i32,
    /// `spritewidth`, `spriteoffset` and `spritetopoffset`.
    pub spritewidth: Vec<i32>,
    pub spriteoffset: Vec<i32>,
    pub spritetopoffset: Vec<i32>,
    /// `colormaps`.
    pub colormaps: Vec<u8>,
    /// `numsprites` and `sprites`.
    pub sprites: Vec<Sprite>,
}

impl RData {
    /// `R_InitData`, then `R_InitSprites(sprnames)`.
    pub fn new(wad: &mut Wad) -> Result<Self, WadError> {
        let mut rd = RData {
            textures: Vec::new(),
            texthash: Vec::new(),
            firstflat: 0,
            numflats: 0,
            firstspritelump: 0,
            lastspritelump: 0,
            numspritelumps: 0,
            spritewidth: Vec::new(),
            spriteoffset: Vec::new(),
            spritetopoffset: Vec::new(),
            colormaps: Vec::new(),
            sprites: Vec::new(),
        };
        rd.init_textures(wad)?;
        rd.init_flats(wad)?;
        rd.init_sprite_lumps(wad)?;
        rd.init_colormaps(wad)?;
        rd.init_sprites(wad)?;
        Ok(rd)
    }

    /// `R_CheckTextureNumForName`.
    pub fn check_texture_num_for_name(&self, name: &[u8]) -> i32 {
        if name.first() == Some(&b'-') {
            return 0;
        }
        if self.textures.is_empty() {
            return -1;
        }
        let key = (lump_name_hash(name) % self.textures.len() as u32) as usize;
        let mut t = self.texthash.get(key).copied().flatten();
        while let Some(i) = t {
            if strncasecmp(&self.textures[i].name, name, 8) {
                return self.textures[i].index;
            }
            t = self.textures[i].next;
        }
        -1
    }

    /// `R_GetColumn`, which draws `texturecomposite` the first time a column
    /// with no lump of its own is asked for.
    pub fn get_column(&mut self, wad: &mut Wad, texnum: usize, col: i32) -> Result<(), WadError> {
        let mask = self.textures[texnum].widthmask;
        let col = col & mask;
        let at = usize::try_from(col).unwrap_or(usize::MAX);
        let lump = self.textures[texnum].columnlump.get(at).copied().unwrap_or(0);
        if lump > 0 {
            return Ok(());
        }
        if self.textures[texnum].composite.is_none() {
            self.generate_composite(wad, texnum)?;
        }
        Ok(())
    }

    fn init_textures(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        // PNAMES names the patches TEXTURE1 and TEXTURE2 index into.
        let names = wad.cache_lump_name(b"PNAMES")?.to_vec();
        let nb = PatchBytes(&names);
        let nummappatches = nb.long(0);
        let mut patchlookup: Vec<i32> = Vec::new();
        for i in 0..nummappatches.max(0) as i64 {
            let at = 4 + 8 * i;
            // M_StringCopy is a strncpy of 9 bytes: the name runs to its
            // first NUL and is NULs after that.
            let mut name = [0u8; 9];
            for k in 0..9 {
                let c = nb.byte(at + k as i64);
                if c == 0 {
                    break;
                }
                name[k] = c;
            }
            patchlookup.push(wad.check_num_for_name(&name[..8]));
        }

        let texture1 = wad.cache_lump_name(b"TEXTURE1")?.to_vec();
        let numtextures1 = PatchBytes(&texture1).long(0);
        let maxoff1 = wad.lump_length(wad.get_num_for_name(b"TEXTURE1")? as u32)?;
        let texture2 = if wad.check_num_for_name(b"TEXTURE2") < 0 {
            None
        } else {
            Some(wad.cache_lump_name(b"TEXTURE2")?.to_vec())
        };
        let (numtextures2, maxoff2) = match &texture2 {
            None => (0, 0),
            Some(t) => (
                PatchBytes(t).long(0),
                wad.lump_length(wad.get_num_for_name(b"TEXTURE2")? as u32)?,
            ),
        };
        let numtextures = numtextures1.wrapping_add(numtextures2);

        for i in 0..numtextures.max(0) {
            // The original keeps a pointer that restarts at TEXTURE2's
            // directory once i reaches numtextures1, so every later texture
            // is read from TEXTURE2.
            let (maptex, maxoff, directory) = if i >= numtextures1 {
                match texture2.as_deref() {
                    Some(t) => (t, maxoff2, 4 + 4 * (i - numtextures1)),
                    None => (texture1.as_slice(), maxoff1, 4 + 4 * i),
                }
            } else {
                (texture1.as_slice(), maxoff1, 4 + 4 * i)
            };
            let mb = PatchBytes(maptex);
            let offset = mb.long(i64::from(directory));
            if offset > maxoff {
                return Err(WadError("R_InitTextures: bad texture directory".into()));
            }
            let base = i64::from(offset);

            let mut name = [0u8; 8];
            for k in 0..8 {
                name[k] = mb.byte(base + k as i64);
            }
            let width = mb.short(base + 12) as i16;
            let height = mb.short(base + 14) as i16;
            let patchcount = mb.short(base + 20) as i16;

            let mut patches = Vec::new();
            for j in 0..patchcount.max(0) as i64 {
                let at = base + 22 + 10 * j;
                let which = mb.short(at + 4);
                // The directory indexes PNAMES without a bounds check; past
                // its end the original reads zone memory, which is zero.
                let patch = usize::try_from(which)
                    .ok()
                    .and_then(|k| patchlookup.get(k).copied())
                    .unwrap_or(0);
                if patch < 0 {
                    return Err(WadError(format!(
                        "R_InitTextures: Missing patch in texture {}",
                        cstr(&name)
                    )));
                }
                patches.push(TexPatch {
                    originx: mb.short(at) as i16,
                    originy: mb.short(at + 2) as i16,
                    patch,
                });
            }

            let w = i32::from(width);
            let mut mask = 1i32;
            while mask * 2 <= w {
                mask *= 2;
            }
            self.textures.push(Texture {
                name,
                width,
                height,
                patchcount,
                patches,
                columnlump: vec![0; w.max(0) as usize],
                columnofs: vec![0u16; w.max(0) as usize],
                widthmask: mask - 1,
                compositesize: 0,
                composite: None,
                index: 0,
                next: None,
            });
        }

        for i in 0..self.textures.len() {
            self.generate_lookup(wad, i)?;
        }
        self.generate_texture_hash_table();
        Ok(())
    }

    /// `R_GenerateLookup`.
    fn generate_lookup(&mut self, wad: &mut Wad, texnum: usize) -> Result<(), WadError> {
        let texture = &mut self.textures[texnum];
        texture.composite = None;
        texture.compositesize = 0;
        let width = i32::from(texture.width);
        let mut patchcount = vec![0u8; width.max(0) as usize];

        for j in 0..texture.patchcount.max(0) as usize {
            let p = texture.patches[j];
            let realpatch = wad.cache_lump_num(p.patch)?.to_vec();
            let rb = PatchBytes(&realpatch);
            let x1 = i32::from(p.originx);
            let x2 = x1.wrapping_add(rb.short(0));
            let x2 = if x2 > width { width } else { x2 };
            let mut x = if x1 < 0 { 0 } else { x1 };
            while x < x2 {
                let at = usize::try_from(x).unwrap_or(usize::MAX);
                if let Some(slot) = patchcount.get_mut(at) {
                    *slot = slot.wrapping_add(1);
                }
                if let (Some(l), Some(o)) = (texture.columnlump.get_mut(at), texture.columnofs.get_mut(at)) {
                    *l = p.patch as i16;
                    *o = rb.long(8 + 4 * (x - x1) as i64).wrapping_add(3) as u16;
                }
                x += 1;
            }
        }

        for x in 0..width.max(0) {
            let at = x as usize;
            if patchcount[at] == 0 {
                // The original prints the texture's name and returns here,
                // leaving the later columns as the patches gave them.
                return Ok(());
            }
            if patchcount[at] > 1 {
                texture.columnlump[at] = -1;
                texture.columnofs[at] = texture.compositesize as u16;
                if texture.compositesize > 0x1_0000i32.wrapping_sub(i32::from(texture.height)) {
                    return Err(WadError(format!("R_GenerateLookup: texture {texnum} is >64k")));
                }
                texture.compositesize = texture.compositesize.wrapping_add(i32::from(texture.height));
            }
        }
        Ok(())
    }

    /// `R_GenerateComposite`.
    fn generate_composite(&mut self, wad: &mut Wad, texnum: usize) -> Result<(), WadError> {
        let height = i32::from(self.textures[texnum].height);
        let size = self.textures[texnum].compositesize;
        let mut block = vec![0u8; size.max(0) as usize];
        let width = i32::from(self.textures[texnum].width);

        for j in 0..self.textures[texnum].patchcount.max(0) as usize {
            let p = self.textures[texnum].patches[j];
            let realpatch = wad.cache_lump_num(p.patch)?.to_vec();
            let rb = PatchBytes(realpatch.as_slice());
            let x1 = i32::from(p.originx);
            let x2 = x1.wrapping_add(rb.short(0));
            let x2 = if x2 > width { width } else { x2 };
            let mut x = if x1 < 0 { 0 } else { x1 };
            while x < x2 {
                let at = usize::try_from(x).unwrap_or(usize::MAX);
                let lump = self.textures[texnum].columnlump.get(at).copied().unwrap_or(0);
                let ofs = self.textures[texnum].columnofs.get(at).copied().unwrap_or(0);
                if lump < 0 {
                    let column = rb.long(8 + 4 * (x - x1) as i64);
                    draw_column_in_cache(&rb, column, &mut block, i32::from(ofs), p.originy, height);
                }
                x += 1;
            }
        }
        self.textures[texnum].composite = Some(block);
        Ok(())
    }

    /// `GenerateTextureHashTable`: each chain holds its textures in increasing
    /// order, so a name lookup finds the lowest index.
    fn generate_texture_hash_table(&mut self) {
        let n = self.textures.len();
        self.texthash = vec![None; n];
        let mut tail = vec![usize::MAX; n];
        for i in 0..n {
            self.textures[i].index = i as i32;
            self.textures[i].next = None;
            let key = (lump_name_hash(&self.textures[i].name) % n as u32) as usize;
            match tail[key] {
                usize::MAX => {
                    self.texthash[key] = Some(i);
                    tail[key] = i;
                }
                j => {
                    self.textures[j].next = Some(i);
                    tail[key] = i;
                }
            }
        }
    }

    fn init_flats(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        // F_START and F_END bracket the 4096-byte flat lumps.
        let start = wad.get_num_for_name(b"F_START")?;
        let end = wad.get_num_for_name(b"F_END")?;
        self.firstflat = start + 1;
        self.numflats = end - 1 - self.firstflat + 1;
        Ok(())
    }

    /// `R_InitSpriteLumps`.
    fn init_sprite_lumps(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        let start = wad.get_num_for_name(b"S_START")?;
        let end = wad.get_num_for_name(b"S_END")?;
        self.firstspritelump = start + 1;
        self.lastspritelump = end - 1;
        self.numspritelumps = end - 1 - self.firstspritelump + 1;
        for i in 0..self.numspritelumps.max(0) {
            let lump = wad.cache_lump_num(self.firstspritelump + i)?.to_vec();
            let p = PatchBytes(&lump);
            self.spritewidth.push(p.short(0).wrapping_shl(FRACBITS as u32));
            self.spriteoffset.push(p.short(4).wrapping_shl(FRACBITS as u32));
            self.spritetopoffset.push(p.short(6).wrapping_shl(FRACBITS as u32));
        }
        Ok(())
    }

    fn init_colormaps(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        let lump = wad.get_num_for_name(b"COLORMAP")?;
        self.colormaps = wad.cache_lump_num(lump)?.to_vec();
        Ok(())
    }

    /// `R_InitSprites`, over the lump range S_START..S_END.
    fn init_sprites(&mut self, wad: &Wad) -> Result<(), WadError> {
        let start = self.firstspritelump - 1;
        let end = self.lastspritelump + 1;
        for name in SPRNAMES {
            let (frames, numframes) = self.scan_sprite(wad, name, start, end)?;
            self.sprites.push(Sprite { numframes, frames });
        }
        Ok(())
    }

    /// One sprite of `R_InitSpriteDefs`: install every lump that starts with
    /// its name, then check the frames it found.
    fn scan_sprite(&self, wad: &Wad, name: &[u8], start: i32, end: i32) -> Result<(Vec<SpriteFrame>, i32), WadError> {
        // memset(sprtemp, -1, sizeof sprtemp): every field starts as -1.
        let empty = SpriteFrame { rotate: -1, lump: [-1i16; 8], flip: [0xffu8; 8] };
        let mut sprtemp = [empty; 29];
        let mut maxframe: i32 = -1;

        for l in (start + 1)..end {
            let lname = match wad.lumps.get(usize::try_from(l).unwrap_or(usize::MAX)) {
                Some(info) => info.name,
                None => continue,
            };
            if !strncasecmp(&lname, name, 4) {
                continue;
            }
            // Both come from `char - 'A'` and `char - '0'` as `unsigned`.
            let frame = (i32::from(lname[4])).wrapping_sub(i32::from(b'A'));
            let rotation = (i32::from(lname[5])).wrapping_sub(i32::from(b'0'));
            install_sprite_lump(&mut sprtemp, &mut maxframe, l, self.firstspritelump, frame, rotation, false, name)?;
            if lname[6] != 0 {
                let frame = (i32::from(lname[6])).wrapping_sub(i32::from(b'A'));
                let rotation = (i32::from(lname[7])).wrapping_sub(i32::from(b'0'));
                install_sprite_lump(&mut sprtemp, &mut maxframe, l, self.firstspritelump, frame, rotation, true, name)?;
            }
        }

        if maxframe < 0 {
            return Ok((Vec::new(), 0));
        }
        let numframes = maxframe + 1;
        for f in 0..numframes as usize {
            let frame = ((b'A' as i32 + f as i32) as u8) as char;
            if sprtemp[f].rotate < 0 {
                return Err(WadError(format!(
                    "R_InitSprites: No patches found for {} frame {frame}",
                    cstr(name)
                )));
            }
            if sprtemp[f].rotate == 1 && sprtemp[f].lump.iter().any(|&l| l == -1) {
                return Err(WadError(format!(
                    "R_InitSprites: Sprite {} frame {frame} is missing rotations",
                    cstr(name)
                )));
            }
        }
        Ok((sprtemp[..numframes as usize].to_vec(), numframes))
    }
}

/// `R_InstallSpriteLump`.
fn install_sprite_lump(
    sprtemp: &mut [SpriteFrame; 29],
    maxframe: &mut i32,
    lump: i32,
    firstspritelump: i32,
    frame: i32,
    rotation: i32,
    flipped: bool,
    name: &[u8],
) -> Result<(), WadError> {
    // The original takes both as `unsigned`, so a NUL byte wraps them huge.
    let frame = frame as u32;
    let rotation = rotation as u32;
    if frame >= 29 || rotation > 8 {
        return Err(WadError(format!("R_InstallSpriteLump: Bad frame characters in lump {lump}")));
    }
    if i64::from(frame) > i64::from(*maxframe) {
        *maxframe = frame as i32;
    }
    let f = frame as usize;
    let which = (lump - firstspritelump) as i16;
    if rotation == 0 {
        if sprtemp[f].rotate == 0 || sprtemp[f].rotate == 1 {
            return Err(WadError(format!(
                "R_InstallSpriteLump: {} frame {} has more than one rot=0 lump",
                cstr(name),
                ((b'A' as u32 + frame) as u8) as char
            )));
        }
        sprtemp[f].rotate = 0;
        for r in 0..8 {
            sprtemp[f].lump[r] = which;
            sprtemp[f].flip[r] = u8::from(flipped);
        }
        return Ok(());
    }
    if sprtemp[f].rotate == 0 {
        return Err(WadError(format!(
            "R_InstallSpriteLump: {} frame {} has rotations and a rot=0 lump",
            cstr(name),
            (b'A' + frame as u8) as char
        )));
    }
    sprtemp[f].rotate = 1;
    let r = (rotation - 1) as usize;
    if sprtemp[f].lump[r] != -1 {
        return Err(WadError(format!(
            "R_InstallSpriteLump: {} frame {} has two lumps mapped to rotation {rotation}",
            cstr(name),
            (b'A' + frame as u8) as char
        )));
    }
    sprtemp[f].lump[r] = which;
    sprtemp[f].flip[r] = u8::from(flipped);
    Ok(())
}

/// `R_DrawColumnInCache`: one post of a patch into a texture's composite.
fn draw_column_in_cache(
    patch: &PatchBytes<'_>,
    column: i32,
    block: &mut [u8],
    destofs: i32,
    originy: i16,
    cacheheight: i32,
) {
    let mut at = i64::from(column);
    loop {
        let topdelta = patch.byte(at);
        if topdelta == 0xff {
            return;
        }
        let length = patch.byte(at + 1);
        let source = at + 3;
        let mut position = i32::from(originy).wrapping_add(i32::from(topdelta));
        let mut count = i32::from(length);
        if position < 0 {
            count = count.wrapping_add(position);
            position = 0;
        }
        if position.wrapping_add(count) > cacheheight {
            count = cacheheight - position;
        }
        if count > 0 {
            for k in 0..count {
                let d = i64::from(destofs) + i64::from(position) + i64::from(k);
                if let Some(slot) = usize::try_from(d).ok().and_then(|d| block.get_mut(d)) {
                    *slot = patch.byte(source + i64::from(k));
                }
            }
        }
        at += i64::from(length) + 4;
    }
}
