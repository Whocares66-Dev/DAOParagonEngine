use crate::game::combat::CreatureData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::effects_holder::Effects;
use bevy_ecs::entity::Entity;

/// `CCCreature::MarkEffectsDirty` (0x0069EB30, the holder's slot 0x34): the creature's effects-dirty byte set, for the
/// next [`refresh_pool_member_state`]. Nothing for an object that is no creature (a placeable's holder has no such byte
/// here).
pub(crate) fn mark_effects_dirty(world: &mut World, holder: u32) {
    if let Some(o) = world.creature_mut(holder) {
        o.timers.effects_dirty = true;
    }
}

/// The effects' flag bit `RefreshPoolMemberState` reads for the quickbar lock (`SHR EAX, 0x8` at 0x006BBD6D).
pub(super) const FLAG_QUICKBAR_LOCK_SHIFT: u32 = 8;
/// The effects' flag bit it reads for the equipment lock (`SHR EAX, 0x9` at 0x006BBD84).
pub(super) const FLAG_EQUIPMENT_LOCK_SHIFT: u32 = 9;

/// `CCCreature::RefreshPoolMemberState` (0x006BBCB0), called by the client update (`RefreshIsInParty` 0x006BD4D0,
/// CALL at 0x006BD6DC, in its Combatant block: [`super::client_update`]) and, for each member, by the party's GUI pass
/// (`CCParty::UpdateMemberGuiStats` 0x0062FD60, CALL at 0x0062FE2A, with no test of the creature's update): nothing
/// unless the dirty byte (+0xC3D, tested at 0x006BBCE0) is set, which it clears (0x006BBCE6), a party exists
/// (0x006BBD00) and the creature is in the party's pool (`IsInPartyPool` 0x006316F0, CALL 0x006BBD13). Then the
/// quickbar lock of its stats is the effects' flag 8 (`SetQuickbarLocked`, CALL 0x006BBD78), the creature's
/// `CanChangeEquipment` (+0x5F4) is NOT flag 9 (`NOT AL` 0x006BBD87, the store at 0x006BBDA3), and the summon-link pair
/// is set from a lone effect of type 0x3F1 (the count at 0x006BBE47 and 0x006BBE55, the stores to 0x006BBED3): with
/// exactly one, `IsSummonedCreature` is 1 and the `SummonedCreatureID` -1 where its object 0 is not the creature, else
/// 0 and its object 1; with none or several, 0 and -1. The paralysis and poison marks (+0x5D4, +0x5E4,
/// `HasParalyzeEffect`, `HasPoisonEffect`), the effect list's refresh and `RebuildBar` are read from the effects where
/// they are used, not kept; the controlled creature's input groups ([`refresh_input_effect_groups`]) are asked of the
/// host by [`crate::game::party::selection::take_input_group_refreshes`]. The flags are those of the effects alone
/// (`GetEffectsFlags` 0x00A64740 adds the appearance's default word, bits 0 and 1).
pub fn refresh_pool_member_state(world: &mut World, data: Option<&dyn crate::world::game::Data>, id: u32) {
    let Some(entity) = world.entity_of(id) else { return };
    refresh_pool_member_state_entity(world, data, id, entity);
}

pub(super) fn refresh_pool_member_state_entity(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    id: u32,
    entity: Entity,
) {
    if !world
        .ecs()
        .get::<CreatureData>(entity)
        .is_some_and(|o| o.timers.effects_dirty)
    {
        return;
    }
    if let Some(mut o) = world.ecs_mut().get_mut::<CreatureData>(entity) {
        o.timers.effects_dirty = false;
    }
    if world.get(world.party()).is_none() || !crate::game::party::membership::in_pool(world, id) {
        return;
    }
    // `GetEffectsFlags` (0x00A64740) starts from the holder's base flags, slot 0xC at 0x00A64749 (the appearance's
    // DefaultEffectFlags, read from the data), whatever its caller.
    let flags = crate::game::effects::queries::effects_flags(world, data, id);
    // `RefreshInputEffectGroups` (0x0069F200), called at 0x006BBDCB..0x006BBDD0 where the controlled creature (-1 with
    // none) is this one.
    if crate::game::party::selection::controlled(world.party_state()) == id {
        world.party_state_mut().selection.ask_input_group_refresh(id);
    }
    if let Some(bar) = world.interface_mut().quickbars.get_mut(&id) {
        bar.locked = flags >> FLAG_QUICKBAR_LOCK_SHIFT & 1 != 0;
    }
    let Some(effects) = world.ecs().get::<Effects>(entity) else {
        return;
    };
    // The summon link is collected by its type alone (`CollectEffectsMatchingPattern` 0x00A64A80 with `TypeIs`): no
    // validity asked. A creature that is itself summoned cannot also hold a self-owned summon link, so the second
    // scan is skipped when `summoned` is true.
    let list = effects.with_invalid();
    let summoned = crate::game::effects::holder::is_summoned_creature(list, id);
    let summoned_id = if summoned {
        None
    } else {
        crate::game::effects::holder::summoned_creature_id(list, id)
    };
    let Some(mut c) = world.ecs_mut().get_mut::<CreatureData>(entity) else {
        return;
    };
    c.gear.can_change_equipment = flags >> FLAG_EQUIPMENT_LOCK_SHIFT & 1 == 0;
    c.summon_link.is_summoned = summoned;
    c.summon_link.summoned_creature = Some(summoned_id.unwrap_or(OBJECT_INVALID));
}

/// `CCCreature::RefreshInputEffectGroups` (0x0069F200), run on the creatures
/// [`crate::game::party::selection::take_input_group_refreshes`] gives (`RefreshPoolMemberState` 0x006BBCB0 for the
/// controlled creature whose effects changed, `CCParty::SetSelection` 0x006368F0 for the creature selected):
/// `Effect_DisableInput` and `Effect_DisableMovement` are popped from the input modes (`Pop` 0x0088F8B0 at 0x0069F24A
/// and 0x0069F281), whatever the creature, then, by the creature's effects' flags (`GetEffectsFlags` 0x00A64740 at
/// 0x0069F296, [`crate::game::effects::queries::effects_flags`]), `Effect_DisableInput` is pushed for
/// [`crate::game::effects::FLAG_DISABLE_INPUT`] (the low byte's sign bit, `TEST BL, BL; JNS` at 0x0069F29D; `Push`
/// 0x00890D40 at 0x0069F2C3) and `Effect_DisableMovement` for
/// [`crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED`] (`TEST BL, 0x1` at 0x0069F2D5, the push at
/// 0x0069F2FC). The host's modes are handed in.
pub fn refresh_input_effect_groups(
    world: &World,
    data: Option<&dyn crate::world::game::Data>,
    id: u32,
    modes: &mut crate::input::modes::InputModes,
) {
    use crate::input::tables::Group;
    modes.pop(Group::EffectDisableInput);
    modes.pop(Group::EffectDisableMovement);
    let flags = crate::game::effects::queries::effects_flags(world, data, id);
    if flags & crate::game::effects::FLAG_DISABLE_INPUT != 0 {
        modes.push(Group::EffectDisableInput);
    }
    if flags & crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED != 0 {
        modes.push(Group::EffectDisableMovement);
    }
}
