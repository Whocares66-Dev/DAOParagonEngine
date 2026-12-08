//! A creature's immortal flag.

use crate::world::state::object::ObjectType;

/// `IsImmortal` (219, main-vtable slot +0x168, objects.md): the immortal int as stored (+0x2C0)
/// for an object not a creature, so 5 set gives 5; for a creature (0x006A3750) 1 when it is
/// non-zero or the command it is doing (`GetCurrentCommandType` 0x0073C600: the one under way, a queued one not
/// counted) is a deathblow (COMMAND_TYPE_DEATHBLOW, 38), else
/// 0. No object, an area, the module or the party: 0.
pub(crate) fn is_immortal(world: &crate::world::World, o: u32) -> i32 {
    let (Some(x), Some(standing)) = (world.object(o), world.standing(o)) else {
        return 0;
    };
    let stored = standing.protection.immortal;
    if x.kind != ObjectType::Creature {
        return stored;
    }
    let deathblow = crate::game::commands::current_command_type(world, o) == crate::game::commands::DEATHBLOW;
    i32::from(stored != 0 || deathblow)
}

/// `Engine_SetImmortal` (220, slot +0x16C, objects.md): the int stored as given (+0x2C0). A
/// creature's (0x006AD130) also sets its Health's minimum to 1 for a non-zero int, 0 for zero
/// (Health's slot 12, 0x0079C490), so any later set of its current health stays at 1 or more
/// (properties.rs). Nothing for no object, an area, the module or the party. The death effect
/// calls it with 0 on an immortal creature before it is prepared (effects.rs).
pub fn set_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    let Some(standing) = world.object_standing_mut(o) else {
        return;
    };
    standing.protection.immortal = v;
    if world.get(o).is_some_and(|x| x.kind == ObjectType::Creature)
        && let Some(p) = world.properties_mut(o)
    {
        let minimum = if v != 0 { 1.0 } else { 0.0 };
        p.set_minimum_current(crate::game::combat::HEALTH, minimum);
    }
}

/// A saved object's immortal flag (SavegameObjectImmortal 16220) as the save load puts it back:
/// `CCObject::LoadFromStruct` (0x00698ED0) stores the byte alone (+0x2BC), as the template's is (area.rs), not
/// `set_immortal`'s property write. So a follower the save has immortal keeps Health's minimum at 0, as seen in the
/// original (`SetCreatureProperty` health 0 took it to 0, dead with no death effect), where after
/// `Engine_SetImmortal(1)` the same write stopped at 1.
pub fn restore_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    if let Some(x) = world.object_standing_mut(o) {
        x.protection.immortal = v;
    }
}
