//! Placeable and inventory setup, and reads of placeable state.

use super::super::{Look, Placeable, is_usable_now};
use super::scripting::call_with;
use crate::math::Vec3;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::{Object, ObjectType};

/// What the model of `p` was last asked to show.
pub(crate) fn look(w: &World, p: u32) -> Option<Look> {
    w.placeable(p).unwrap().look().map(|(_, look)| look)
}

/// Whether `p` is interactive (the byte at `CCObject` +0x25C; 1 when never written).
pub(crate) fn interactive(w: &World, p: u32) -> bool {
    crate::world::interact::interactive(w.standing(p).unwrap())
}

/// The object `o`, as a reader finds it.
pub(crate) fn seen(w: &World, o: u32) -> &Object {
    w.get(o).unwrap()
}

/// The standing of `o`, to set a test's situation on it.
pub(crate) fn standing_of(w: &mut World, o: u32) -> &mut crate::world::state::standing::Standing {
    w.standing_mut(o).unwrap()
}

/// The standing of `o`, as a reader finds it.
pub(crate) fn seen_standing(w: &World, o: u32) -> &crate::world::state::standing::Standing {
    w.standing(o).unwrap()
}

/// The placeable's own words (`CCPlaceable`'s run-time state), to set a test's situation on them.
pub(crate) fn words(w: &mut World, p: u32) -> &mut Placeable {
    w.placeable_mut(p).unwrap()
}

/// An area of the module of `w`.
pub(crate) fn area_of(w: &mut World) -> u32 {
    w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO)
}

/// A placeable as made (`InitFields` 0x0074EA90's values, no template read), at the origin of `area`.
pub(crate) fn made_in(w: &mut World, area: u32) -> u32 {
    w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
}

/// A placeable as made, at the origin of an area of its own: (world, placeable).
pub(crate) fn made() -> (World, u32) {
    let mut w = World::default();
    let area = area_of(&mut w);
    let p = made_in(&mut w, area);
    (w, p)
}

/// A placeable as made with `appearance`, in an area of its own: (world, placeable).
pub(crate) fn made_of(appearance: i32) -> (World, u32) {
    let (mut w, p) = made();
    w.model_state_mut(p).unwrap().appearance = appearance;
    (w, p)
}

/// A placeable of `appearance` in `state`, active and alive (health 5), at the origin of an area of its own.
pub(crate) fn standing(w: &mut World, appearance: i32, state: i32) -> u32 {
    let area = area_of(w);
    let p = made_in(w, area);
    w.activity_mut(p).expect("the placeable").active = true;
    w.model_state_mut(p).unwrap().appearance = appearance;
    words(w, p).durability.health = 5;
    w.placeable_mut(p).unwrap().load(state);
    p
}

/// What `o` holds of a placeable's state (0 for what holds none).
pub(crate) fn stored(w: &World, o: u32) -> i32 {
    w.placeable(o).map_or(0, Placeable::state)
}

/// The action in use `o` holds (0 for what holds none).
pub(crate) fn in_use(w: &World, o: u32) -> i32 {
    w.placeable(o).map_or(0, Placeable::action_in_use)
}

/// Whether `o`'s non-looping transition is playing (+0x6CC).
pub(crate) fn transition_playing(w: &World, o: u32) -> bool {
    w.placeable(o).is_some_and(Placeable::transition_playing)
}

/// What `IsUsableNow` (0x00750F90) answers of `p`.
pub(crate) fn usable_now(w: &World, p: u32) -> bool {
    is_usable_now(w.placeable(p), seen_standing(w, p))
}

/// The interactive byte (the constructor's 1 where nothing wrote it).
pub(crate) fn interactive_byte(w: &World, o: u32) -> i32 {
    i32::from(seen_standing(w, o).interaction.interactive)
}

/// The two action labels the pointer shows (`None`: never written).
pub(crate) fn labels(w: &World, p: u32) -> (Option<String>, Option<String>) {
    (
        w.placeable(p).and_then(|h| h.labels.primary_action.text.clone()),
        w.placeable(p).and_then(|h| h.labels.secondary_action.text.clone()),
    )
}

/// When `o`'s destroy falls due, if one is queued, as the clock's seconds: the queue's millisecond less now's, from
/// now.
pub(crate) fn destroy_due(w: &World, o: u32) -> Option<f64> {
    crate::world::destroy::due_at(w, o).map(|ms| w.clock().now + (ms - w.world_ms()) as f64 / 1000.0)
}

/// Whether `o` has a destroy pending (+0x2BD).
pub(crate) fn destroy_pending(w: &World, o: u32) -> bool {
    w.activity(o).expect("the placeable").destroy_pending
}

/// What GetPlaceableAction(o) answers, with no rules.
pub(crate) fn action_asked(w: &mut World, o: u32) -> Vec<Value> {
    use crate::scripting::commands::names::GET_PLACEABLE_ACTION;
    call_with(w, None, OBJECT_INVALID, GET_PLACEABLE_ACTION, &[Value::Object(o)])
}

/// The object's valid innate effects of type 2, the interactive marker (`AddInteractiveEffect` 0x0069B900 adds one,
/// `RemoveInnateType2Effects` 0x0069B830 ends them).
pub(crate) fn markers(w: &World, o: u32) -> usize {
    use crate::game::effects::{DURATION_INNATE, shimmer::TYPE_INTERACTIVE_MARKER};
    let listed = w.effects(o).unwrap();
    listed
        .iter()
        .filter(|e| e.kind == TYPE_INTERACTIVE_MARKER && e.duration_type == DURATION_INNATE && !e.invalid)
        .count()
}

/// A stale interactive marker put on `o`: an innate effect of type 2 listed with no visual made.
pub(crate) fn stale_marker(w: &mut World, o: u32) {
    let marker = crate::game::effects::EffectData {
        id: 9001,
        kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    };
    *w.effects_mut(o).unwrap() = vec![marker].into();
}

/// An item of `base` and stack 1 with no ability (200000, the shipped items' none), held by no one.
pub(crate) fn loose_item(w: &mut World, base: i32) -> u32 {
    let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let t = crate::game::items::ItemTemplate {
        base_item: base,
        stack: 1,
        ability: -1,
        ..Default::default()
    };
    let mut data = crate::game::items::ItemData::of(&t);
    data.ability = 200_000;
    w.insert_part(id, data);
    id
}

/// An item of `base` put at the end of `holder`'s inventory.
pub(crate) fn held_item(w: &mut World, holder: u32, base: i32) -> u32 {
    let id = loose_item(w, base);
    w.holdings_mut(holder).unwrap().inventory.push(id);
    id
}

/// An item tagged `tag` put in `holder`'s inventory.
pub(crate) fn tagged_item(w: &mut World, holder: u32, tag: &str) {
    let item = w.add(ObjectType::Item, tag, "item", w.module(), Vec3::ZERO);
    w.holdings_mut(holder).unwrap().inventory.push(item);
}

/// Whether `p` is turning toward its target facing (`CCPlaceable` +0x6E0).
pub(crate) fn turning(w: &World, p: u32) -> bool {
    w.placeable(p).is_some_and(|p| p.turning)
}
