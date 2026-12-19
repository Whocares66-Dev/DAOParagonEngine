use crate::game::party::membership::in_party;
use crate::world::World;
use crate::world::state::activity::Activity;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::Objects;

/// How far from the camera a creature is shown, by the graphics detail (`SetGraphicsDetailLevel` 0x00458EB0 writes
/// `g_creatureShowDistance`, 0x00BFD440, each time it applies the level: 0 gives 30 m, 1 gives 35, 3 gives 60 and any
/// other 50; the level is VideoOptions.GraphicsDetailLevel, clamped to 0..3 at start-up). `g_lowEndHardwareMode`
/// (0x00C1EB51) makes the level 0 there; it is set once at renderer start-up from the graphics device's capability
/// (`StartRenderer` 0x00529D44 through `SetLowEndHardwareMode` 0x004591C0), which Paragon's device has, so it is false.
pub fn creature_show_distance(detail: i32) -> f32 {
    match detail {
        0 => 30.0,
        1 => 35.0,
        3 => 60.0,
        _ => 50.0,
    }
}

/// The distance under which a creature past its show distance is still shown when it is fighting a party member
/// (the double at 0x00B03BF8, 60.0, read in `LodManager::PutInBand` 0x006184E0 at 0x0061862D).
const FIGHT_SHOW_DISTANCE: f32 = 60.0;

/// How far from the camera any object but a creature is shown: `g_objectShowDistance` (0x00BFD444), 60 m, read by
/// `LodManager::PutInBand` (0x006184E0, at 0x00618697) and by nothing else; nothing writes it. The band's distance is a
/// door's halved (`LodManager::BandDistance` 0x006170F0, at 0x00617240: the placeable's BaseType +0x638 is 1), so a
/// door is shown to 120 m.
const OBJECT_SHOW_DISTANCE: f32 = 60.0;

/// Whether `LodManager::PutInBand` (0x006184E0) has an object shown at this distance, the band's own (a creature's size
/// factor and a dead creature's 1.2 in it, a door's 0.5, 0x006170F0; the entry's +4). A creature: shown nearer than the
/// show distance of the graphics detail; else shown, if still under 60 m, while its attack target (the combat data's
/// +4, `GetAttackTarget`) is in the active party (`CCParty::IsInParty` 0x00631830), so a fight with the party is kept
/// animated. Any other object (the branch where object slot 0x10, the creature cast, is null): shown nearer than
/// [`OBJECT_SHOW_DISTANCE`] and no exception, a used, animated or scripted placeable no more than another.
pub fn shown_at(world: &World, o: u32, distance: f32) -> bool {
    if world.get(o).is_some_and(|c| c.kind != ObjectType::Creature) {
        return distance < OBJECT_SHOW_DISTANCE;
    }
    if distance < world.interface().creature_show_distance {
        return true;
    }
    distance < FIGHT_SHOW_DISTANCE
        && world
            .creature(o)
            .and_then(|c| c.combat.attack_target())
            .is_some_and(|target| in_party(world, target))
}

impl World {
    /// Whether an object is scene-controlled, the byte +0x23E that `CCObject::SetSceneControlled` (0x00698E50) sets: a
    /// creature, which is from its appearance on (`CCCreature::SetAppearance`, the call at 0x006C149C), and a placeable
    /// that has a model and is no body bag, which is as its model loads (`CCPlaceable::LoadModel`, the call at
    /// 0x00752679). No other kind of object is, nor an id naming no object.
    pub fn scene_controlled(&self, o: u32) -> bool {
        self.get(o).is_some_and(|object| match object.kind {
            ObjectType::Creature => true,
            ObjectType::Placeable => self
                .placeable(o)
                .is_some_and(|p| !p.no_model && p.container.is_body_bag == 0),
            _ => false,
        })
    }
}

/// The scene-controlled objects' list (0x00C33C6C) that `CCObject::SetSceneControlled` (0x00698E50) keeps, which the
/// LodManager's band pass walks. An object is on it, once, while it is scene-controlled (+0x23E, set at 0x00698E59:
/// [`World::scene_controlled`]) and active (vtable slot +0x6C `IsActive`, 0x00698E6A; 0x00698E9A pushes it unless
/// `VectorIndexOf` finds it, 0x00698E8E); otherwise it is off the list (`VectorRemoveValue` at 0x00698EB9). A placeable
/// is on it only once the host has its model loaded (`model_loaded`), and a destroyed object is off it (`~CCObject`,
/// the call at 0x0069A488: it is out of the world).
///
/// Left: the exe stores the list, in the order the objects were pushed (0x00698E9A), under the id `Attribute::Get`
/// reads (0x00698E70). It is derived here, in the world's order of ids, with no id to fetch: the band pass sorts its
/// queues by distance (`RebuildBands` 0x00618DC0), so the list's order gives no object its band.
pub fn scene_controlled_list(world: &World, model_loaded: impl Fn(u32) -> bool) -> Vec<u32> {
    let ecs = world.ecs();
    ecs.resource::<Objects>()
        .iter()
        .filter_map(|(id, entity)| {
            let kind = ecs.get::<Object>(entity)?.kind;
            let active = ecs.get::<Activity>(entity)?.is_active();
            let controlled = world.scene_controlled(id) && (kind != ObjectType::Placeable || model_loaded(id));
            (active && controlled).then_some(id)
        })
        .collect()
}
