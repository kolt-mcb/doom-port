//! Teleporters: p_telept.c.

use crate::info;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANGLETOFINESHIFT};
use crate::world::*;

impl World {
    /// `EV_Teleport`: teleports `thing` to the teleport destination in the
    /// first sector tagged like `line`.
    pub fn ev_teleport(&mut self, line: usize, side: i32, thing: usize) -> bool {
        // don't teleport missiles
        if self.mo(thing).flags & info::MF_MISSILE != 0 {
            return false;
        }
        // Don't teleport if hit back of line,
        //  so you can get out of teleporter.
        if side == 1 {
            return false;
        }
        let tag = self.level.lines[line].tag;
        for i in 0..self.level.sectors.len() {
            if self.level.sectors[i].tag != tag {
                continue;
            }
            for id in 0..self.thinkers.len() {
                let t = &self.thinkers[id];
                // not a mobj
                if t.freed || t.removed {
                    continue;
                }
                let ThinkerKind::Mobj(m) = &t.kind else { continue };
                // not a teleportman
                if m.type_ != info::MT_TELEPORTMAN {
                    continue;
                }
                // wrong sector
                if self.level.subsectors[m.subsector].sector != i {
                    continue;
                }
                let (mx, my, mangle) = (m.x, m.y, m.angle);
                let (oldx, oldy, oldz) = {
                    let t = self.mo(thing);
                    (t.x, t.y, t.z)
                };
                if !self.teleport_move(thing, mx, my) {
                    return false;
                }
                // The first Final Doom executable does not set thing->z
                // when teleporting.
                if self.gameversion != GameVersion::Final {
                    let fz = self.mo(thing).floorz;
                    self.mo_mut(thing).z = fz;
                }
                let tz = self.mo(thing).z;
                if let Some(p) = self.mo(thing).player {
                    let pl = &mut self.players[p];
                    pl.viewz = tz.wrapping_add(pl.viewheight);
                }
                // spawn teleport fog at source and destination
                let fog = self.spawn_mobj(oldx, oldy, oldz, info::MT_TFOG);
                self.start_sound(SoundOrigin::Mobj(fog), sounds::SFX_TELEPT);
                let an = (mangle >> ANGLETOFINESHIFT) as usize;
                let fog = self.spawn_mobj(
                    mx.wrapping_add(20i32.wrapping_mul(finecosine(an))),
                    my.wrapping_add(20i32.wrapping_mul(finesine(an))),
                    tz,
                    info::MT_TFOG,
                );
                // emit sound, where?
                self.start_sound(SoundOrigin::Mobj(fog), sounds::SFX_TELEPT);
                // don't move for a bit
                let t = self.mo_mut(thing);
                if t.player.is_some() {
                    t.reactiontime = 18;
                }
                t.angle = mangle;
                t.momx = 0;
                t.momy = 0;
                t.momz = 0;
                return true;
            }
        }
        false
    }
}
