//! Server and client update passes.

use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// The loading mode's area steps begun (`GameModeLoading`), whose drain has no budget.
pub(super) fn loading(w: &mut World) {
    w.begin_loading(crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32);
}

/// The world's time slice given a real clock the test moves (microseconds).
pub(super) fn slice_clock(w: &mut World) -> Arc<std::sync::atomic::AtomicI64> {
    let clock = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let read = clock.clone();
    w.slice_mut()
        .set_clock(move || read.load(std::sync::atomic::Ordering::Relaxed));
    clock
}

/// A creature in the hero's area (none: the module) on the update list of `level`.
pub(super) fn listed(w: &mut World, level: i32) -> u32 {
    let area = w.place(w.hero()).expect("the hero").area;
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    crate::ai::ai_level::store_ai_level(w, c, level);
    c
}

/// A creature given the id `id` (`WorldDatabase::AddObjectWithId` 0x004D6610) in the hero's area (none: the module), on
/// the update list of `level`.
pub(super) fn listed_as(w: &mut World, id: u32, level: i32) -> u32 {
    let area = w.place(w.hero()).expect("the hero").area;
    let c = w.add_as(Some(id), ObjectType::Creature, "c", "", area, Vec3::ZERO);
    crate::ai::ai_level::store_ai_level(w, c, level);
    c
}

/// One frame's level pass in which each object updated but the hero draws `Random(bound)` (0x0064EAB0) from the world's
/// stream: the objects and their draws, in order.
pub(super) fn level_pass_drawing(w: &mut World, bound: i32) -> Vec<(u32, i32)> {
    let mut drawn = Vec::new();
    crate::ai::ai_slice::run_pass(w, FRAME_MS_UNCOUNTED, false, &mut |w, id| {
        if id != w.hero() {
            drawn.push((id, w.random_below(bound)));
        }
    });
    drawn
}

/// The next `n` values `Random(bound)` would answer from the world's stream, the stream itself left where it stands.
pub(super) fn draws_ahead(w: &World, bound: i32, n: usize) -> Vec<i32> {
    let mut stream = *w.random();
    (0..n).map(|_| stream.below(bound)).collect()
}

/// A frame's milliseconds where a set-up does not count them.
const FRAME_MS_UNCOUNTED: f32 = 16.0;

/// One frame's level pass of `ms` milliseconds of world time (`AIMaster::UpdateObjects` 0x0064B010), each object's
/// update costing `cost_us` of real time: the objects updated but the hero, in order, each with the milliseconds it was
/// told.
pub(super) fn level_pass(
    w: &mut World,
    clock: &std::sync::atomic::AtomicI64,
    ms: f32,
    loading: bool,
    cost_us: i64,
) -> Vec<(u32, f32)> {
    let mut ran = Vec::new();
    crate::ai::ai_slice::run_pass(w, ms, loading, &mut |w, id| {
        if id != w.hero() {
            ran.push((id, w.update_ms(id, ms)));
            clock.fetch_add(cost_us, std::sync::atomic::Ordering::Relaxed);
        }
    });
    ran
}

/// Whether `id`'s update (slot +0x15C, the level pass) is held this frame.
pub(super) fn update_held(w: &World, id: u32) -> bool {
    w.update_held(id)
}

/// Whether the client master's walk (slot +0x160) is held this frame.
pub(super) fn client_held(w: &World) -> bool {
    w.client_update_held()
}

/// The seconds `id`'s client update (slot +0x160) is told this frame of `step` seconds; none where it gets none.
pub(super) fn client_step(w: &World, id: u32, step: f32) -> Option<f32> {
    w.client_secs(id, step)
}

/// The seconds the client master updates the projectile manager with this frame of `step` seconds; none where it does
/// not.
pub(super) fn projectile_step(w: &World, step: f32) -> Option<f32> {
    w.projectile_update_secs(step)
}

/// `id` shown or hidden at once (`CCObject::SetVisibilityImmediate` 0x00695C20).
pub(super) fn shown_at_once(w: &mut World, id: u32, shown: bool) {
    crate::world::objects::scene::set_visibility_immediate(w, id, shown);
}
