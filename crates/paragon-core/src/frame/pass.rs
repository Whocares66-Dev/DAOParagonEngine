//! The world pass, its perception frame, and its ordered object updates.

use super::{CreatureHost, Frame, HostPart, Owed, UpdateRun, object_update, take_owed, update_step};
use crate::scripting::commands::Functions;
use crate::scripting::events::Dispatched;
use crate::world::World;

/// The objects' update of a frame past its drain (`World_Update` 0x0064B010 from 0x0064B05F) as it is walked: the
/// frame's head ([`begin`]), the updates owed since the last pass, then each object the time slice takes, a creature's
/// update run to each of its host parts.
#[derive(Debug)]
pub struct Pass {
    frame: Frame,
    owed: std::collections::VecDeque<Owed>,
    update: Option<UpdateRun>,
}

impl Pass {
    /// The pass begun ([`begin`]) with the updates owed since the last ([`take_owed`]); none where World_Update returns
    /// at its head.
    pub fn begin(
        f: &mut Functions<'_>,
        host: &dyn CreatureHost,
        ms: f32,
        loading: bool,
        perceives: bool,
    ) -> Option<Self> {
        let frame = begin(f.game.world, ms, loading, perceives, host)?;
        Some(Self {
            frame,
            owed: take_owed(f.game.world).into(),
            update: None,
        })
    }

    /// Core's parts of the pass up to the host's next part of a creature's update, which it answers; none once the
    /// levels' walk is over.
    pub fn next(&mut self, f: &mut Functions<'_>, host: &dyn CreatureHost, done: &mut Dispatched) -> Option<HostPart> {
        loop {
            if let Some(run) = &mut self.update {
                if let Some(part) = run.next(f, &self.frame, host, done) {
                    return Some(part);
                }
                self.update = None;
            }
            // The updates called out of the pass's order since the last pass, each whole, before the levels' walk.
            if let Some(owed) = self.owed.pop_front() {
                self.update = Some(UpdateRun::owed(owed));
                continue;
            }
            let id = crate::ai::ai_slice::next_creature(f.game.world)?;
            if f.game
                .world
                .get(id)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            {
                self.update = Some(UpdateRun::at_turn(id));
            } else {
                // A placeable, a trigger, an area of effect or an item a script gave a level: its own update.
                object_update(f, &self.frame, id, done);
            }
        }
    }
}

/// The frame's head after the drain (`World_Update` 0x0064B010, from 0x0064B05F): perception's creature trees rebuilt,
/// in every mode (perception's own frame is made only where `perceives` asks: not in a conversation, whose mode does
/// not perceive), then the time slice's pass opened ([`crate::ai::ai_slice::begin_frame`]). The host then takes the
/// creatures with [`crate::ai::ai_slice::next_creature`] and runs each one's update. None where the world does not
/// update this frame (held, paused, a mode without the world pass): no creature is taken.
pub fn begin(
    world: &mut World,
    frame_ms: f32,
    loading: bool,
    perceives: bool,
    host: &dyn CreatureHost,
) -> Option<Frame> {
    // The hold byte (app+0x100) returns the whole function before the trees are rebuilt (`JNZ` 0x0064B027).
    if world.world_held() {
        return None;
    }
    // The areas' x lists kept to where their objects stand, as each move would have carried them.
    world.carry_areas_by_x();
    let view = |w: &World, a: u32, b: u32| host.views(w, a, b);
    let rooms = |w: &World, id: u32| host.rooms_seen(w, id);
    let perception = if perceives {
        crate::game::combat::perception::begin_perception(world, &view, &rooms)
    } else {
        crate::world::area::creature_tree::rebuild_creature_trees(world, &view, &rooms);
        None
    };
    crate::ai::ai_slice::begin_frame(world, frame_ms, loading).then_some(Frame { frame_ms, perception })
}

/// The objects' update of a frame alone (steps 7 to 10 of the module's head) for a host with no parts of its own (a
/// test, a tool): [`Pass`] walked, `step` standing for the host's command step, then the area list's step.
pub fn update_creatures(
    f: &mut Functions<'_>,
    frame_ms: f32,
    loading: bool,
    host: &dyn CreatureHost,
    step: &mut dyn FnMut(&mut Functions<'_>, u32),
) -> Dispatched {
    let mut done = Dispatched::default();
    let perceives = f.game.world.game_mode_controller().mode() != crate::gui::GameMode::Dialog;
    let Some(mut pass) = Pass::begin(f, host, frame_ms, loading, perceives) else {
        return done;
    };
    while let Some(part) = pass.next(f, host, &mut done) {
        if let HostPart::Step(turn) = part {
            step(f, turn.id);
        }
    }
    // The module's area step follows the levels' walk (`CCModule::UpdateAreaList`, its CALL of UpdateStep at
    // 0x005FE20D).
    update_step(f); // CALL 0x005FE20D
    done
}
