use super::{Batch, Floaty, FloatyLayer, Kind, Scene};
use crate::gui::floaty_stats::{distance_scale, near_alpha};
use crate::math::Vec3;

impl Floaty {
    fn set_shown(&mut self, id: u32, shown: bool, batch: &mut Batch) {
        if self.shown != shown {
            self.shown = shown;
            if shown {
                batch.show_ids.push(id);
            } else {
                batch.hide_ids.push(id);
            }
        }
    }
}

impl FloatyLayer {
    /// One floaty's update (slot 4): the base's (0x00764820) for stats, messages and icons, the stats' sending after it
    /// (0x00764E40), the arrow's own (0x00765210). A show or a hide is queued as it changes (`Floaty::QueueShow`
    /// 0x007647E0, `QueueHide` 0x00764800).
    fn update_one(id: u32, f: &mut Floaty, dt: f32, scene: &impl Scene, batch: &mut Batch) {
        if f.kind == Kind::Offscreen {
            if f.age(dt) {
                return;
            }
            let Some((kind, shows, (x, y))) = scene.arrow(f.owner) else {
                return;
            };
            f.set_shown(id, shows, batch);
            if !shows {
                return;
            }
            if (x, y) != f.arrow {
                f.arrow = (x, y);
                batch.offscreen_ids.push(id);
                batch.offscreen_types.push(kind);
                batch.offscreen_xs.push(x);
                batch.offscreen_ys.push(y);
            }
            return;
        }
        f.dirty = false;
        if f.age(dt) {
            return;
        }
        let at = f.fixed.or_else(|| scene.place(f.owner));
        // `WorldToStage`, called at 0x007648F9: its flag says whether the place is in front, and only then is the
        // floaty shown.
        let on = at.and_then(|at| scene.world_to_stage(at).map(|s| (at, s)));
        // Slot 2 (`IsKind`, 0x0076490D and 0x0076491C): a stats plate or a message shows wherever it is in front; an
        // icon or an action bar only in sight of the camera (0x00764922-0x0076497F).
        let seen = |at: Vec3| matches!(f.kind, Kind::Stats | Kind::Message) || scene.in_sight(f.owner, at);
        if let Some((at, (x, y, _))) = on
            .filter(|&(_, (_, _, front))| front)
            .filter(|&(at, _)| seen(at))
            .filter(|_| scene.mode_shows())
        {
            f.set_shown(id, true, batch);
            let stage = (x, y, scene.distance(at));
            if stage != f.stage {
                f.stage = stage;
                f.dirty = true;
            }
        } else {
            f.set_shown(id, false, batch);
        }
        // `ActionBarFloaty::Update` (0x00764B20) after the base's: an owner that is gone neither sends nor is
        // remembered.
        if f.kind == Kind::ActionBar
            && let Some(progress) = scene.progress(f.owner)
            && let Some((value, held)) = f.bar.update(&progress)
        {
            batch.bars.push((id, value, held));
        }
        if f.kind == Kind::Stats
            && let Some(s) = scene.stats_if_changed(f.owner, f.sent)
        {
            f.sent = s.numbers();
            batch.stats_ids.push(id);
            batch.stats_flags.push(s.flags);
            batch.stats_names.push(s.name);
            batch.stats_current.push(s.current);
            batch.stats_total.push(s.total);
            batch.stats_ranks.push(s.rank);
        }
    }

    /// The layer's update (0x0063E5B0), once a frame while its movie plays: each owner's messages counted, every floaty
    /// but those made this frame updated in ascending ids, the expired removed, a place sent where it is dirty or its
    /// stack offset changed (the count read before it is taken down: the oldest of N gets N, the newest 1); then the
    /// frame's lists, handed over and emptied. An expired floaty is removed as the walk reaches it (`RemoveFloaty` at
    /// 0x0063E84B), so its hide and destroy come in the lists among the later floaties' own, in id order.
    pub fn pass(&mut self, dt: f32, scene: &impl Scene) -> Batch {
        let per_owner = &mut self.message_counts;
        per_owner.clear();
        for f in self.floaties.values().filter(|f| f.kind == Kind::Message) {
            *per_owner.entry(f.owner).or_default() += 1;
        }
        let batch = &mut self.batch;
        self.floaties.retain(|&id, f| {
            if batch.create_ids.contains(&id) {
                return true;
            }
            if !f.expired {
                Self::update_one(id, f, dt, scene, batch);
            }
            let offset = if f.kind == Kind::Message {
                let count = per_owner.entry(f.owner).or_default();
                let offset = *count;
                *count -= 1;
                offset
            } else {
                0
            };
            if f.expired {
                batch.queue_destroy(id);
                return false;
            }
            if f.dirty || offset != f.offset {
                let (x, y, depth) = f.stage;
                batch.update_ids.push(id);
                batch
                    .update_values
                    .extend([x, y, depth, distance_scale(depth), near_alpha(depth)]);
                batch.update_offsets.push(offset);
            }
            f.offset = offset;
            true
        });
        std::mem::take(&mut self.batch)
    }
}
