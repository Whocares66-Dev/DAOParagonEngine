use super::effects::refresh_pool_member_state_entity;
use crate::game::combat::CreatureData;
use crate::world::World;
use bevy_ecs::entity::Entity;

/// Whether the client update (slot 0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0), once past its throttle, gets into
/// its `Combatant` (+0xBD4) = 0 block (`CMP [ESI+0xBD4], 0` / `JNZ` at 0x006BD600): the combat and target attributes,
/// the cooldowns, the quickbar, the selection ring, the pool member's state and the hand items' stealth. That is the
/// creature's Combatant alone: the client pass is `ClientAIMaster`'s, over its id list
/// ([`crate::world::objects::scene::client_listed`]), not `CCCreature::Update`'s, so none of
/// [`super::updates`]' tests (the AI level list, active, the slice's budget, a hold) applies.
pub fn client_update_combatant_block(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.profile.combatant == 0)
}

/// Property 15, the level: element 15 of the interface's attributes, which `GetLevel` (0x00630460) and the party's
/// tracking read.
pub const LEVEL: i32 = 15;

/// The rest of a creature's per-frame update once its throttle lets it run and it has moved (`CCCreature::AIUpdate`
/// 0x006BD4D0, from 0x006BD591), in the exe's order: its shown-in-room flag made again from its room's darkness
/// (0x006BD591-0x006BD5D0; the host gives `darkness`, none for a creature in no room); its melee rings' centres made
/// again from where it stands (`UpdateMeleeRingCentre` over every ring, 0x006BD5F4); and, for a combatant (+0xBD4 = 0),
/// the interface's copy of its level ([`refresh_shown_level`], `RefreshCreatureAttributes` at 0x006BD6D5), its pool
/// member's state (0x006BD6DC) and its hand items' stealth (0x006BD6E3). The combatant block's other parts are the
/// interface's (its IsDead and CombatTarget attributes, the quickbar, the selection ring) or run in their own pass (the
/// cooldowns' tick). Last, its controller's capsule is grown toward its own extents (`UpdateControllerExtents`
/// 0x006B11D0 at 0x006BD6F3, [`crate::world::placement::update_controller_extents`]; the fade before it, `ApplyFade`,
/// is the host's). Whether its shown-in-room flag turned on, which wakes its throttle (`SetShownInRoom` 0x006A0EA0).
pub fn client_update(world: &mut World, data: &dyn crate::world::game::Data, id: u32, darkness: Option<f32>) -> bool {
    let woke = crate::world::creature::room_visibility::refresh_shown_in_room(world, id, darkness);
    crate::game::combat::melee_ring::update_melee_ring_centre(world, id);
    let entity = world.entity_of(id);
    let combatant_block = entity
        .and_then(|e| world.ecs().get::<CreatureData>(e))
        .is_some_and(|o| o.profile.combatant == 0);
    if combatant_block && let Some(entity) = entity {
        refresh_shown_level_entity(world, id, entity);
        refresh_pool_member_state_entity(world, data, id, entity);
    }
    let mut game = crate::game::Game::new(world, data, None);
    if combatant_block {
        crate::game::effects::hand_items::refresh_hand_item_stealth(&mut game, id);
    }
    crate::world::placement::update_controller_extents(&mut game, id);
    woke
}

/// Part of `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) (the shown level,
/// [`crate::world::properties::refresh_creature_attribute`]) for the one element a rule reads: the level's Total
/// (element 15, its +0x78) made property 15's total. The interface's other copies are read
/// from the properties themselves.
pub fn refresh_shown_level(world: &mut World, id: u32) {
    let Some(entity) = world.entity_of(id) else { return };
    refresh_shown_level_entity(world, id, entity);
}

fn refresh_shown_level_entity(world: &mut World, id: u32, entity: Entity) {
    let level = crate::world::properties::refresh_creature_attribute(world, id, LEVEL).total;
    if world
        .ecs()
        .get::<CreatureData>(entity)
        .is_some_and(|o| o.shown_level.to_bits() != level.to_bits())
        && let Some(mut o) = world.ecs_mut().get_mut::<CreatureData>(entity)
    {
        o.shown_level = level;
    }
}
