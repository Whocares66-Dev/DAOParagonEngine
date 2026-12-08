use super::{MOST_RINGS, MeleeRings, OFFSET_SHARE, Ring, RingData, rings_of_mut};
use crate::TABLE_APPEARANCE;
use crate::game::combat::CreatureData;
use crate::game::combat::attack::reach;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place as ObjectPlace;
use crate::world::state::object_table::ObjectId;
use bevy_ecs::entity::Entity;

/// `meleering1` to `meleering9` are tables 125 to 133 (the dword table at `0x00B230FC`).
const TABLE_MELEERING: i32 = 124;

/// The bound `MeleeRingOffset` is clamped to, either way (`s_meleeRingOffsetLimit`, the float at `0x00C02204`;
/// `CreateMeleeRings` 0x006AC346..0x006AC393).
const MOST_OFFSET: f32 = 0.5;

/// `CCCreature::CreateMeleeRings` (0x006AC2A0), from `BuildModel` (0x006BDC70, at 0x006BE1E6, for a changed appearance)
/// and `OnModelLoaded` (0x006C04C0, at 0x006C058E): every ring of `creature` destroyed, its claims, bodies and marks
/// with it (`MeleeRings::DestroyRings` 0x007CCC20 at 0x006AC2B4); ring 0 made from the appearance row, rings 1 to 9
/// from the meleering rows ([`build_rings`]), each read once here; then the centres made (CALL 0x006AC4F9). Its own
/// claims on others' rings stay. Nothing for an object that is not a creature.
pub fn create_melee_rings(world: &mut World, tables: &dyn Data, creature: u32) {
    if !crate::game::combat::is_creature(world, creature) {
        return;
    }
    let rings = build_rings(world, tables, creature);
    if let Some(r) = rings_of_mut(world, creature) {
        *r = MeleeRings { rings };
    }
    update_melee_ring_centre(world, creature);
}

/// The build for a creature never given its model (a fixture's), at an ask that can write its rings: see the module's
/// head. A test's alone: every creature in play is built at its load, and the exe builds none at an ask.
#[cfg(test)]
pub(super) fn build_if_never_built(world: &mut World, tables: &dyn Data, creature: u32) {
    let never = world.creature(creature).is_some_and(|o| !o.melee_rings.built());
    if never {
        create_melee_rings(world, tables, creature);
    }
}

/// Ring 0's row (`CreateMeleeRings` 0x006AC2A0): the creature's personal space and its appearance row's ring columns.
fn ring_data(world: &World, tables: &dyn Data, object: u32) -> RingData {
    let appearance = world.model_state(object).map_or(0, |o| o.appearance);
    let float = |column: &str| tables.m2da_float(TABLE_APPEARANCE, column, appearance, "");
    // `CreateMeleeRings` (0x006AC2A0) reads ring 0's columns into zeroed locals (0x006AC2D8..0x006AC2F4), so a missing
    // one is 0; the offset is clamped to the limit either way (0x006AC346..0x006AC393), then scaled (0x006AC39E) and
    // stored at +0x24.
    RingData {
        space: reach::per_space_of(tables, appearance),
        offset: float("MeleeRingOffset").unwrap_or(0.0).clamp(-MOST_OFFSET, MOST_OFFSET) * OFFSET_SHARE,
        start: float("MeleeRingDisabledStart").unwrap_or(0.0),
        end: float("MeleeRingDisabledEnd").unwrap_or(0.0),
        always: float("MeleeRingUpdateAlways").is_some_and(|v| v != 0.0),
        crust: 0,
    }
}

/// A creature's rings' rows, ring 0 first, as `CCCreature::CreateMeleeRings` (0x006AC2A0) reads them: rings 1 to 9 from
/// the tables 125 to 133 by the appearance row (0x006AC3F0..0x006AC4D8). A table the install lacks is skipped
/// (0x006AC409) and a row with no `CrustID` ends them (0x006AC42D). The `Radius`, the arc's two ends and
/// `MeleeRingUpdateAlways` are read into the same locals ring 0's personal space, ends and flag were read into, never
/// cleared between rings: a column a row lacks keeps the ring before's value (ring 0's personal space for the radius).
/// A ring 1 to 9's offset is the constructor's 0 (`MeleeRing::MeleeRing` 0x007CBF30; +0x24 is not written).
///
/// Left: ring N is `MeleeRings::At(N)` (0x006AC489), which would fill the index of a table skipped before a present one
/// with a ring never built (`MeleeRings::At` 0x007CCC30: no places, radius 0). The exe's own claim cannot walk such a
/// ring (`MeleeRing::Claim` 0x007CC2B0 tries a place before it tests the count, and a ring with none gives it the
/// static default place pointer at 0x00C35568), so the game's tables leave no gap before a present one (the dragons'
/// are `meleering1` on, crust nodes 40 to 43); here the rings are in the order their tables are found.
fn build_rings(world: &World, tables: &dyn Data, object: u32) -> Vec<Ring> {
    let first = ring_data(world, tables, object);
    let mut rows = [first; MOST_RINGS as usize + 1];
    let mut count = 1;
    let appearance = world.model_state(object).map_or(0, |o| o.appearance);
    let mut last = RingData { offset: 0.0, ..first };
    for n in 1..=MOST_RINGS {
        let table = TABLE_MELEERING + n;
        if tables.m2da_rows(table, "").is_none() {
            continue;
        }
        let Some(crust) = tables.m2da_int(table, "CrustID", appearance, "") else {
            break;
        };
        let float = |column: &str, kept: f32| tables.m2da_float(table, column, appearance, "").unwrap_or(kept);
        last = RingData {
            space: float("Radius", last.space),
            offset: 0.0,
            start: float("MeleeRingDisabledStart", last.start),
            end: float("MeleeRingDisabledEnd", last.end),
            always: tables
                .m2da_float(table, "MeleeRingUpdateAlways", appearance, "")
                .map_or(last.always, |v| v != 0.0),
            crust,
        };
        rows[count] = last;
        count += 1;
    }
    rows.into_iter().take(count).map(Ring::new).collect()
}

/// `CCCreature::UpdateMeleeRingCentre` (0x006A3060) over every ring of `creature`: each centre made again from where it
/// stands now, the ring's node (its first crust node of the row's `CrustID`, as the host last placed it) or else the
/// creature's position, plus the ring's offset (+0x24) times the orientation vector (+0x130) as it is, its z too
/// (0x006A3112..0x006A3142). The exe's callers: the client update (`RefreshIsInParty` 0x006BD4D0, CALL 0x006BD5F4,
/// after the throttle), the owner's refresh for a creature whose visible byte (+0x1AC) is clear (CALL 0x006AC54C) and
/// the build (CALL 0x006AC4F9). Nothing for a creature whose rings were never built, nor for an object that is no
/// creature.
pub fn update_melee_ring_centre(world: &mut World, creature: u32) {
    let Some(entity) = world.entity_of(creature) else {
        return;
    };
    let Ok(mut entity) = world.ecs_mut().get_entity_mut(entity) else {
        return;
    };
    let Ok((place, model, mut creature)) =
        entity.get_components_mut::<(&ObjectPlace, &ModelState, &mut CreatureData)>()
    else {
        return;
    };
    update_ring_centres(place, model, &mut creature);
}

/// Repositions a creature's melee rings from its place and current model pose.
pub fn update_ring_centres(place: &ObjectPlace, model: &ModelState, creature: &mut CreatureData) {
    let (position, orientation) = (place.position, place.orientation);
    let crust_nodes = &model.posed.crust_nodes;
    let melee_rings = &mut creature.melee_rings;
    for ring in &mut melee_rings.rings {
        let node = crust_nodes
            .iter()
            .find(|(id, _)| ring.row.crust != 0 && *id == ring.row.crust)
            .map(|(_, at)| *at);
        let Vec3 { x, y, z } = node.unwrap_or(position);
        let offset = ring.row.offset;
        ring.centre = Vec3::new(
            x + orientation.x * offset,
            y + orientation.y * offset,
            z + orientation.z * offset,
        );
    }
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct ShownRings(Vec<(u32, Entity)>);

/// The client update's part of the rings (`CCCreature::AIUpdate` 0x006BD4D0: every ring's centre, the loop 0x006BD5D2
/// to 0x006BD5F4 calling `UpdateMeleeRingCentre` 0x006A3060, after the movement (slot 0x110) and the corpse's decay,
/// before the cooldowns' tick): each object whose client update runs this frame ([`World::client_secs`]: on
/// `ClientAIMaster`'s list and past its throttle) has its rings' centres made again from where it stands now. A shown
/// creature's rings follow it only here, so a claim on them stands about the creature, not where its model was loaded.
pub fn update_melee_ring_centres_shown(world: &mut World, seconds: f32) {
    if world.client_update_held() {
        return;
    }
    let ecs = world.ecs_mut();
    let mut shown = std::mem::take(&mut ecs.get_resource_or_init::<ShownRings>().0);
    shown.clear();
    ecs.resource_scope(
        |ecs, slice: bevy_ecs::change_detection::Mut<crate::ai::ai_slice::SliceState>| {
            let mut query = ecs.query::<(Entity, &ObjectId, &ObjectPlace, &ModelState, &mut CreatureData)>();
            shown.extend(query.iter(ecs).filter_map(|(entity, id, _, model, _)| {
                slice
                    .client_secs(id.0, model.scene.listed(), seconds)
                    .map(|_| (id.0, entity))
            }));
            shown.sort_unstable_by_key(|&(id, _)| id);
            for &(_, entity) in &shown {
                let (_, _, place, model, mut creature) = query.get_mut(ecs, entity).unwrap();
                update_ring_centres(place, model, &mut creature);
            }
        },
    );
    ecs.resource_mut::<ShownRings>().0 = shown;
}
