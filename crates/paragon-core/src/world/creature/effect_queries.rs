//! `CCCreature`'s questions of its effects and appearance.

use crate::world::state::object::ObjectType;

/// `CCCreature::IsWithinCameraRange` (0x006A3E80): the object's own test (`CCObject::IsWithinCameraRange`, the
/// camera's, which the host answers as `object_in_range`), then the client's party (`GetParty` 0x006A2CC0 answering 0
/// returns false, the JZ at 0x006A3E99; a world whose party object is gone), and the party's sight, here the byte
/// +0xB80 ([`crate::game::combat::CreatureData::seen_by_party`]).
pub fn within_camera_range(world: &crate::world::World, creature: u32, object_in_range: bool) -> bool {
    object_in_range && world.get(world.party()).is_some() && world.creature(creature).is_some_and(|o| o.seen_by_party)
}

/// Part of `CCCreature::ShouldShowInteractiveEffect`: `CCCreature::ShouldShowInteractiveEffect` (0x006BA840): a dead
/// creature (slot 0x1D0 answers 1) that is interactive (+0x42C) and has something to loot (`HasLootableItems`
/// 0x006A90D0, [`crate::game::combat::body_bag`]) shows the interactive sparkle.
pub fn creature_should_show_interactive_effect(world: &crate::world::World, creature: u32) -> bool {
    let Some(o) = world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return false;
    };
    world.creature_dead(creature)
        && world
            .standing(creature)
            .is_some_and(crate::world::interact::interactive)
        && crate::game::combat::body_bag::has_loot(world, o)
}

/// `CCCreature::HasParalyzeEffect` (0x006B9050): an effect of type 8 (EFFECT_TYPE_PARALYZE) held; the portrait's
/// paralysis mark, kept by `RefreshPoolMemberState` (0x006BBCB0) for a member of the pool.
pub fn has_paralyze_effect(world: &crate::world::World, creature: u32) -> bool {
    holds_effect_of_type(world, creature, 8)
}

/// `CCCreature::HasPoisonEffect` (0x006B90E0): an effect of type 0x401 (1025) held; the portrait's poison mark.
pub fn has_poison_effect(world: &crate::world::World, creature: u32) -> bool {
    holds_effect_of_type(world, creature, 0x401)
}

fn holds_effect_of_type(world: &crate::world::World, creature: u32, kind: i32) -> bool {
    world
        .effects(creature)
        .is_some_and(|o| o.valid().any(|e| e.kind == kind))
}

/// `CCCreature::CanBleed` (0x006A3A30): apr_base's `BCanBleed` of the appearance (hash 0x423AD260, 1 where the cell is
/// absent); the decapitation's blood (`OnAnimEventDecapitateVFX` 0x006A5C10) and the second caller 0x006A6327 ask it.
pub fn can_bleed(data: &dyn crate::world::game::Data, appearance: i32) -> bool {
    data.m2da_int(crate::TABLE_APPEARANCE, "BCanBleed", appearance, "")
        .unwrap_or(1)
        != 0
}

/// `CCCreature::GetAppearanceHasTurnAttacks` (0x006A8AA0): apr_base's `HasTurnAttacks` (hash 0xB0EAC96B), which
/// `AttackPrepare` (0x007A6150, at 0x007A62C4) tests before it turns a creature toward a target well off its facing.
/// Its caller is `combat::attack::turn_attack_wanted`.
pub fn appearance_has_turn_attacks(data: &dyn crate::world::game::Data, appearance: i32) -> bool {
    data.m2da_int(crate::TABLE_APPEARANCE, "HasTurnAttacks", appearance, "")
        .unwrap_or(0)
        != 0
}
