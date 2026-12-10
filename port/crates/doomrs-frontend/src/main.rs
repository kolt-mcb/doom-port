//! `doomrs`: the game in a window, played with the keyboard, with sound
//! effects and music out loud (README.md, "Playing it").
//!
//! The engine runs as under doomgeneric: one `doomgeneric_Tick` 35 times a
//! second of real time, the virtual clock following the real one, every
//! presented frame shown in the window, and the sound and music devices'
//! calls turned into audio.
#![forbid(unsafe_code)]

mod audio;
mod music;
mod pulse;
mod x11;

use std::collections::{HashMap, VecDeque};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use doomrs::display::Video;
use doomrs::game::{Game, MusicEvent};
use doomrs::mainloop::{Hooks, MainLoop};
use doomrs::sounds::{S_MUSIC_NAMES, S_SFX};
use doomrs::wad::Wad;

use audio::{Audio, Msg};
use x11::{WinEvent, Window};

/// Doom's tic rate.
const TICRATE: u64 = 35;

struct Front {
    win: Window,
    /// Window gone or failing: stop.
    closed: bool,
    keys: VecDeque<(bool, u8)>,
    held: Vec<u8>,
    audio: Option<Audio>,
    sfx: bool,
    music: bool,
    /// Sound lumps already read: rate and samples, by sfx number.
    cache: HashMap<usize, Option<(u32, Arc<Vec<u8>>)>>,
}

impl Front {
    fn window_events(&mut self) {
        for e in self.win.poll() {
            match e {
                WinEvent::Key(down, sym) => {
                    let Some(k) = x11::doom_key(sym) else { continue };
                    if down {
                        if !self.held.contains(&k) {
                            self.held.push(k);
                        }
                    } else {
                        self.held.retain(|&h| h != k);
                    }
                    self.keys.push_back((down, k));
                }
                WinEvent::FocusOut => {
                    for k in self.held.drain(..) {
                        self.keys.push_back((false, k));
                    }
                }
                WinEvent::Resize(..) | WinEvent::Expose => {
                    if self.win.redraw(true).is_err() {
                        self.closed = true;
                    }
                }
                WinEvent::Close | WinEvent::Gone => self.closed = true,
            }
        }
    }

    fn sound_lump(&mut self, g: &mut Game, sfx: usize) -> Option<(u32, Arc<Vec<u8>>)> {
        self.cache
            .entry(sfx)
            .or_insert_with(|| {
                let info = &S_SFX[sfx];
                // A linked sound plays its link's samples.
                let src = if info.link >= 0 { &S_SFX[info.link as usize] } else { info };
                let lump = g.wad.check_num_for_name(format!("ds{}", src.name).as_bytes());
                if lump < 0 {
                    return None;
                }
                let data = g.wad.cache_lump_num(lump).ok()?;
                audio::dmx_samples(data).map(|(r, s)| (r, Arc::new(s)))
            })
            .clone()
    }

    /// Turns the sound device's calls (`S ...` lines) and the music
    /// device's into audio.
    fn flush_sound(&mut self, g: &mut Game) {
        let lines: Vec<String> = g.world.snd.out.drain(..).collect();
        let music: Vec<MusicEvent> = g.music.drain(..).collect();
        if self.audio.is_none() {
            return;
        }
        for l in lines {
            let f: Vec<&str> = l.split(' ').collect();
            let num = |i: usize| f.get(i).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            let msg = match (f.first().copied(), f.get(1).copied()) {
                (Some("S"), Some("start")) if self.sfx => {
                    let name = f.get(2).copied().unwrap_or("");
                    let Some(sfx) = S_SFX.iter().position(|s| s.name == name) else { continue };
                    let Some((rate, samples)) = self.sound_lump(g, sfx) else { continue };
                    Msg::Start { ch: num(3).max(0) as usize, samples, rate, vol: num(4), sep: num(5) }
                }
                (Some("S"), Some("param")) => Msg::Param { ch: num(2).max(0) as usize, vol: num(3), sep: num(4) },
                (Some("S"), Some("stop")) => Msg::Stop { ch: num(2).max(0) as usize },
                _ => continue,
            };
            if let Some(a) = &self.audio {
                a.send(msg);
            }
        }
        if !self.music {
            return;
        }
        for e in music {
            let msg = match e {
                MusicEvent::Volume(v) => Msg::MusicVolume(v),
                MusicEvent::Play { looping } => {
                    let Some(n) = g.mus_playing else { continue };
                    let name = format!("d_{}", S_MUSIC_NAMES[n as usize]);
                    let lump = g.wad.check_num_for_name(name.as_bytes());
                    let song = if lump >= 0 { g.wad.cache_lump_num(lump).ok().and_then(music::parse) } else { None };
                    match song {
                        Some(s) => Msg::Music(Some((s, looping))),
                        None => {
                            eprintln!("doomrs: cannot play music lump {name}");
                            continue;
                        }
                    }
                }
                MusicEvent::Stop | MusicEvent::Unregister => Msg::Music(None),
                MusicEvent::Pause => Msg::MusicPause(true),
                MusicEvent::Resume => Msg::MusicPause(false),
                MusicEvent::Register { .. } => continue,
            };
            if let Some(a) = &self.audio {
                a.send(msg);
            }
        }
    }
}

impl Hooks for Front {
    fn get_key(&mut self) -> Option<(bool, u8)> {
        self.keys.pop_front()
    }

    fn after_ticker(&mut self, g: &mut Game, _ml: &MainLoop) {
        self.flush_sound(g);
    }

    fn before_display(&mut self, g: &mut Game) {
        self.flush_sound(g);
    }

    fn frame(&mut self, _framecount: i32, screen: &[u8], pal: &[[u8; 3]; 256]) {
        if self.win.show(screen, pal).is_err() {
            self.closed = true;
        }
    }
}

fn has(args: &[Vec<u8>], name: &str) -> bool {
    args.iter().skip(1).any(|a| a.eq_ignore_ascii_case(name.as_bytes()))
}

fn arg_after<'a>(args: &'a [Vec<u8>], name: &str) -> Option<&'a [u8]> {
    let i = args.iter().skip(1).position(|a| a.eq_ignore_ascii_case(name.as_bytes()))? + 1;
    args.get(i + 1).map(|v| v.as_slice())
}

/// `D_FindIWAD`: `-iwad`, else a known IWAD in `$DOOMWADDIR` or here.
fn find_iwad(args: &[Vec<u8>]) -> Option<Vec<u8>> {
    if let Some(p) = arg_after(args, "-iwad") {
        return Some(p.to_vec());
    }
    let dirs: Vec<String> = std::env::var("DOOMWADDIR").into_iter().chain(std::iter::once(".".to_string())).collect();
    for d in dirs {
        for n in ["doom2.wad", "plutonia.wad", "tnt.wad", "doom.wad", "doom1.wad", "freedoom2.wad", "freedoom1.wad"] {
            let p = std::path::Path::new(&d).join(n);
            if p.exists() {
                return Some(p.to_string_lossy().into_owned().into_bytes());
            }
        }
    }
    None
}

fn usage() -> ExitCode {
    eprintln!("usage: doomrs -iwad PATH [-file PWAD...] [-warp E M | -warp M] [-skill N] [-nomusic] [-nosfx] [-nosound] [-window | -scale K]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args: Vec<Vec<u8>> = std::env::args().map(String::into_bytes).collect();
    if args.is_empty() {
        args.push(b"doomrs".to_vec());
    }
    if has(&args, "-h") || has(&args, "-help") || has(&args, "--help") {
        return usage();
    }
    let Some(iwad) = find_iwad(&args) else {
        eprintln!("doomrs: no IWAD found; give one with -iwad PATH");
        return usage();
    };
    let mut wad = Wad::new();
    match wad.add_file(&iwad) {
        Ok(true) => {}
        Ok(false) => {
            eprintln!("doomrs: {}: not a WAD file", String::from_utf8_lossy(&iwad));
            return ExitCode::FAILURE;
        }
        Err(e) => {
            eprintln!("doomrs: {}", e.0);
            return ExitCode::FAILURE;
        }
    }
    // -file: PWADs after the IWAD, up to the next option.
    if let Some(i) = args.iter().skip(1).position(|a| a.eq_ignore_ascii_case(b"-file")) {
        for f in args.iter().skip(i + 2).take_while(|a| !a.starts_with(b"-")) {
            if let Err(e) = wad.add_file(f) {
                eprintln!("doomrs: {}", e.0);
                return ExitCode::FAILURE;
            }
        }
    }
    wad.generate_hash_table();
    // The engine reads the command line as the original does.
    let mut argv = args.clone();
    if arg_after(&args, "-iwad").is_none() {
        argv.push(b"-iwad".to_vec());
        argv.push(iwad.clone());
    }
    let mut g = match Game::boot(wad, &iwad, &argv) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("doomrs: {}", e.0);
            return ExitCode::FAILURE;
        }
    };
    let mut ml = MainLoop::new();
    match Video::new(&mut g) {
        Ok(v) => ml.video = Some(Box::new(v)),
        Err(e) => {
            eprintln!("doomrs: {}", e.0);
            return ExitCode::FAILURE;
        }
    }
    // Full screen, as the original's ports start; -window or -scale K
    // for a window of 320K x 200K (K = 2 with -window alone).
    let scale = arg_after(&args, "-scale")
        .and_then(|s| std::str::from_utf8(s).ok()?.parse::<u16>().ok())
        .filter(|&k| (1..=8).contains(&k))
        .or_else(|| has(&args, "-window").then_some(2));
    let win = match Window::open("doomrs", scale.map(|k| (320 * k, 200 * k))) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("doomrs: cannot open a window: {e}");
            return ExitCode::FAILURE;
        }
    };
    let nosound = has(&args, "-nosound");
    let sfx = !nosound && !has(&args, "-nosfx");
    let music = !nosound && !has(&args, "-nomusic");
    let audio = if sfx || music { Audio::open() } else { None };
    let mut front = Front { win, closed: false, keys: VecDeque::new(), held: Vec::new(), audio, sfx, music, cache: HashMap::new() };

    let started = if g.opts.autostart {
        let (skill, episode, map) = (g.opts.startskill, g.opts.startepisode, g.opts.startmap);
        ml.init_new(&mut g, skill, episode, map)
    } else {
        ml.start_title(&mut g);
        Ok(())
    };
    let report = |g: &Game, e: Option<doomrs::wad::WadError>| -> ExitCode {
        match e {
            Some(e) => eprintln!("doomrs: {}", e.0),
            None => eprintln!("doomrs: stopped: not ported yet: {}", g.world.unimplemented.clone().unwrap_or_default()),
        }
        ExitCode::FAILURE
    };
    if let Err(e) = started {
        return report(&g, Some(e));
    }

    // doomgeneric_Create, then doomgeneric_Tick 35 times a second.
    let t0 = Instant::now();
    let base = g.world.snd.vclock;
    front.window_events();
    if let Err(e) = ml.start(&mut g, &mut front) {
        return report(&g, Some(e));
    }
    let mut k: u64 = 0;
    loop {
        if g.world.quit {
            // I_Quit, from the menu's Quit Game: stop the music, let the
            // quit sound play out (DOS Doom's I_WaitVBL(105), 1.5 s), then
            // end the program normally.
            front.flush_sound(&mut g);
            if let Some(a) = &front.audio {
                a.send(Msg::Music(None));
                let until = Instant::now() + Duration::from_millis(1500);
                while !front.closed && Instant::now() < until {
                    front.window_events();
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            return ExitCode::SUCCESS;
        }
        if g.world.unimplemented.is_some() {
            // The game cannot go on: say why, and keep the last picture
            // up until the window is closed.
            let code = report(&g, None);
            if let Some(a) = &front.audio {
                a.send(Msg::Music(None));
            }
            while !front.closed {
                front.window_events();
                std::thread::sleep(Duration::from_millis(20));
            }
            return code;
        }
        if front.closed {
            return ExitCode::SUCCESS;
        }
        k += 1;
        let mut due = t0 + Duration::from_micros(k * 1_000_000 / TICRATE);
        loop {
            front.window_events();
            let now = Instant::now();
            if now >= due {
                // Too far behind (a slow machine, a suspended process):
                // carry on from now instead of rushing to catch up.
                if now - due > Duration::from_millis(250) {
                    k = (now - t0).as_micros() as u64 * TICRATE / 1_000_000;
                    due = t0 + Duration::from_micros(k * 1_000_000 / TICRATE);
                }
                break;
            }
            std::thread::sleep((due - now).min(Duration::from_millis(2)));
        }
        let t = base.wrapping_add((due - t0).as_millis() as u32);
        if g.world.snd.vclock < t {
            g.world.snd.vclock = t;
        }
        if let Err(e) = ml.tick(&mut g, &mut front) {
            return report(&g, Some(e));
        }
    }
}
