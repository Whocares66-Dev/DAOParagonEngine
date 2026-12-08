//! Creature pools, reset, and reuse.

use super::creation_fixtures::{Templates, creating_world};
use super::{functions, object};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `c` made by the pool of the resource `pool`, as `CCArea::CreatePoolCreatures` makes a pool's creature.
pub(super) fn made_by_pool(w: &mut World, c: u32, pool: &str) {
    w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
        name: pool.into(),
        available: false,
    });
}

/// A creature parked in `area`'s pool `pool` as `CreatePoolCreatures` (0x00687570) leaves one: tagged `tag`, at the
/// parking place, inactive, its pool reference named `pool` and available, its id appended to the pool.
pub(super) fn parked(w: &mut World, area: u32, tag: &str, pool: &str) -> u32 {
    let id = object(w, area, ObjectType::Creature, tag, crate::world::pool::PARKING);
    w.activity_mut(id).expect("the creature").active = false;
    w.ensure_pool_ref(id, pool);
    w.add_pooled_object(area, id);
    id
}

/// A world whose controlled creature stands in an area, with a pool "hurlock" of two parked creatures:
/// (world, area, [first, second]).
pub(super) fn pooled() -> (World, u32, [u32; 2]) {
    let (mut w, area) = creating_world();
    let first = parked(&mut w, area, "pool_hurlock0", "hurlock");
    let second = parked(&mut w, area, "pool_hurlock1", "hurlock");
    (w, area, [first, second])
}

/// The script's CreatePool(template, size) on `area` (`CCArea::CreatePool` 0x00687410): whether a pool was opened.
pub(super) fn create_pool(w: &mut World, area: u32, template: &str, size: i32) -> bool {
    w.create_pool(area, template, size)
}

/// `area`'s pool of `template`: its slots, an empty one [`crate::world::pool::EMPTY_SLOT`].
pub(super) fn pool_slots(w: &World, area: u32, template: &str) -> Option<Vec<u32>> {
    w.pool(area, template).map(<[u32]>::to_vec)
}

/// `n` empty slots.
pub(super) fn empty_slots(n: usize) -> Vec<u32> {
    vec![crate::world::pool::EMPTY_SLOT; n]
}

/// Whether `id`'s pool reference is available (`CreaturePoolRef::GetAvailable` 0x0069E310; false with none).
pub(super) fn available(w: &World, id: u32) -> bool {
    w.get_pool_available(id)
}

/// `id`'s pool reference: its name and its available byte, as a save writes them (0x405F).
pub(super) fn pool_ref(w: &World, id: u32) -> Option<(String, bool)> {
    w.get(id).expect("the creature");
    w.creature_data(id).pool.as_ref().map(|p| (p.name.clone(), p.available))
}

/// `id` given a pool reference named `name` (`CreaturePoolRef::Ensure` 0x0069FCC0), its available byte then set where
/// `available` says, as a save's read leaves it.
pub(super) fn with_pool_ref(w: &mut World, id: u32, name: &str, available: Option<bool>) {
    w.ensure_pool_ref(id, name);
    if let Some(on) = available {
        w.set_pool_available(id, on);
    }
}

/// `id` rejoining `area`'s pool as the area's load of a saved member makes it (`CCArea::AddPooledObject` 0x00687360).
pub(super) fn rejoins_pool(w: &mut World, area: u32, id: u32) {
    w.add_pooled_object(area, id);
}

/// The load's `CCArea::CreatePoolCreatures` (0x00687570) on `area`, the templates [`Templates`] holds loading where
/// `templates`, every template loading with defaults otherwise.
pub(super) fn make_pool_creatures(w: &mut World, area: u32, templates: bool) {
    let mut f = functions(w);
    f.game.tables = Some(if templates {
        &Templates
    } else {
        &crate::test_support::EveryTemplate
    });
    crate::world::objects::create::create_pool_creatures(&mut f.game, area);
}

/// `id` deactivated by the engine (`CCCreature::SetActive(0)` 0x006B5D90).
pub(super) fn deactivated(w: &mut World, id: u32) {
    crate::world::objects::script_commands::set_active(&mut functions(w).game, id, false);
}

/// `id`'s head gone (its appearance's +0x5D), as a decapitating deathblow leaves it.
pub(super) fn decapitated(w: &mut World, id: u32) {
    w.creature_data_mut(id).decapitated = true;
}

/// `c`'s corpse decayed to its end: dead for 59 s of a 60 s decay with its death effect raised, then 2 s of decay and
/// the destroys due run (`UpdateCorpseDecay` 0x006BC670, `DecayCorpse` 0x006B98E0).
pub(super) fn decayed(w: &mut World, c: u32) {
    w.set_dead_for_test(c, true);
    w.creature_data_mut(c).decay.dead_ms = 59_000.0;
    w.effects_mut(c)
        .expect("the creature")
        .push(crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                flags: vec![0, 0, 0, 1],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..Default::default()
        });
    w.clock_mut().now += 2.0;
    crate::game::combat::decay::decay_corpses(&mut functions(w), 2.0);
    w.destroy_due();
}

/// `c` dead (its death's flags), as a death leaves it.
pub(super) fn dead(w: &mut World, c: u32) {
    w.set_dead_for_test(c, true);
}

/// Whether `c` is dead.
pub(super) fn is_dead(w: &World, c: u32) -> bool {
    w.creature_dead(c)
}

/// `c`'s property `p` with its base and its current value, as its template's load leaves them.
pub(super) fn with_property(w: &mut World, c: u32, p: i32, base: f32, current: f32) {
    use crate::world::properties::{BASE, CURRENT};
    let o = w.properties_mut(c).expect("the creature");
    o.store(p, BASE, base);
    o.store(p, CURRENT, current);
}

/// `c`'s property `p`'s current value, none where it has no such property.
pub(super) fn current_of(w: &World, c: u32, p: i32) -> Option<f32> {
    let o = w.properties(c).expect("the creature");
    o.property(p)
        .map(|_| w.property(c, p, crate::world::properties::CURRENT))
}

/// properties.gda read with a health row (depletable, 0..1000) and no row for property 8.
pub(super) fn health_row_only(w: &mut World) {
    let health = crate::world::properties::definitions::Row {
        kind: crate::world::properties::property::Kind::Depletable,
        min: 0.0,
        max: 1000.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    w.set_property_rows([(crate::game::combat::HEALTH, health)].into_iter().collect());
}

/// The pooled creature `id` taken by CreateObject reset (`CCCreature::ResetPooledCreature` 0x006AB900), one run.
pub(super) fn reset_taken(w: &mut World, id: u32) {
    w.set_pool_available(id, false);
    crate::world::objects::create::reset_pooled_creature(&mut functions(w).game, id);
}

/// The pooled creature `id`, still available, run through the reset (`CCCreature::ResetPooledCreature` 0x006AB900).
pub(super) fn reset_untaken(w: &mut World, id: u32) {
    crate::world::objects::create::reset_pooled_creature(&mut functions(w).game, id);
}

/// The creatures the host was asked to play the idle row on (slot 0xB0, `Play(1, 1.0, -1.0, 1)`), in order.
pub(super) fn idle_plays(w: &World) -> Vec<u32> {
    w.told::<crate::animation::play::IdlePlay>()
        .into_iter()
        .map(|p| p.creature)
        .collect()
}

/// `id`'s pool reference made available or not (`CreaturePoolRef::SetAvailable` 0x0069E300), as a deactivation or a
/// take leaves it.
pub(super) fn pool_available(w: &mut World, id: u32, on: bool) {
    w.set_pool_available(id, on);
}

/// `c`'s health total (property 7's), as its template's load leaves it.
pub(super) fn health_total(w: &mut World, c: u32, total: f32) {
    let o = w.properties_mut(c).expect("the creature");
    o.store(crate::game::combat::HEALTH, crate::world::properties::TOTAL, total);
}

/// `c` made from the template `resref`, as its template's load records it.
pub(super) fn of_template(w: &mut World, c: u32, resref: &str) {
    w.get_mut(c).expect("the creature").resref = resref.into();
}
