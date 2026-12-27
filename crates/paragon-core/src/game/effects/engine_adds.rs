//! The visual effects the engine adds on its own, not a script: a use's conjure visual on its caster, the blood of a
//! deathblow and of a decapitation, and the conjure's removal at the use's end. Each is another class's (the commands',
//! the creature's animation events) handing an effect to a holder through the area's ordinary apply ([`super::life`]).

use super::visuals::{HELD, HELD_MARK, VFX_ROW, VisualOrder};
use super::{DURATION_INSTANT, DURATION_TEMPORARY, TYPE_VISUAL_EFFECT};
use crate::game::Game;
use crate::world::World;
use crate::world::game::Data;

/// A visual effect the engine places on an object itself, with no effect behind it (`VfxManager::Get` 0x0079E820 then
/// `VfxManager::Place` 0x0079EDC0 on the object), played once: what [`VisualOrder::Place`] tells the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VfxPlace {
    /// The object it is placed on.
    pub object: u32,
    /// The visual effects table's row.
    pub row: i32,
}

/// Spawns a native `vfx_base` visual effect on `target` (or on `target`'s area at `location`), returning the effect ID.
/// Pass `duration_secs = None` for an instant one-shot VFX, `Some(0.0)` for permanent until removed, or `Some(secs)`
/// for a temporary VFX.
pub fn spawn_mod_visual_effect(
    game: &mut Game<'_>,
    target: u32,
    vfx_row: i32,
    duration_secs: Option<f32>,
    location: Option<crate::math::Vec3>,
    tag: i32,
) -> i32 {
    let mut e = super::record::new_effect(game.world, game.tables, TYPE_VISUAL_EFFECT, target);
    e.ability = tag;
    match duration_secs {
        None => {
            e.duration_type = DURATION_INSTANT;
            e.duration_ms = 0;
        }
        Some(secs) if secs <= 0.0 => {
            e.duration_type = super::DURATION_PERMANENT;
            e.duration_ms = 0;
        }
        Some(secs) => {
            e.duration_type = DURATION_TEMPORARY;
            e.duration_ms = (secs * 1000.0).round() as i32;
        }
    }
    e.script.set(VFX_ROW, vfx_row);
    let id = e.id;
    if let Some(pos) = location {
        // ApplyEffectAtLocation stores the position and orientation on the area's effect.
        // The original target remains its creator, including when the target moves away.
        let owner = game.world.item(target).map_or(target, |item| item.owner);
        if let Some(area) = game.world.area(owner) {
            e.script.set_vectors(vec![pos, crate::math::Vec3::ZERO]);
            super::life::hold_effect(game, area, e);
        }
    } else {
        super::life::apply_effect_on_object(game, target, e);
    }
    id
}

/// Applies an arbitrary gameplay effect to `target` through the full rules pipeline (`apply_effect_on_object`),
/// returning the allocated effect ID.
#[allow(clippy::too_many_arguments)]
pub fn apply_mod_effect(
    game: &mut Game<'_>,
    target: u32,
    creator: u32,
    effect_type: i32,
    duration_type: i32,
    duration_secs: f32,
    ability_id: i32,
    ints: &[i32],
    floats: &[f32],
    strings: &[String],
) -> i32 {
    let mut e = super::record::new_effect(game.world, game.tables, effect_type, creator);
    e.duration_type = duration_type;
    e.duration_ms = if duration_type == DURATION_TEMPORARY && duration_secs.is_finite() && duration_secs > 0.0 {
        (duration_secs * 1000.0).round() as i32
    } else {
        0
    };
    e.ability = ability_id;
    if !ints.is_empty() {
        e.script.set_ints(ints.to_vec());
    }
    if !floats.is_empty() {
        e.script.set_floats(floats.to_vec());
    }
    if !strings.is_empty() {
        e.script.set_strings(strings.to_vec());
    }
    let id = e.id;
    super::life::apply_effect_on_object(game, target, e);
    id
}

/// Removes a previously spawned visual effect on `target` by `vfx_row` and optional `tag` (`ability` slot).
pub fn remove_mod_visual_effect(game: &mut Game<'_>, target: u32, vfx_row: i32, tag: Option<i32>) {
    let matches = |e: &super::EffectData| {
        e.kind == TYPE_VISUAL_EFFECT && e.script.get(VFX_ROW) == vfx_row && tag.is_none_or(|wanted| e.ability == wanted)
    };
    super::life::remove_effects_where(game, target, matches);
    // Fixed effects stay in their original area even after the creator changes areas.
    let located = |e: &super::EffectData| e.creator == target && matches(e);
    let areas: Vec<_> = game
        .world
        .area_objects()
        .0
        .keys()
        .copied()
        .filter(|&area| {
            game.world
                .effects(area)
                .is_some_and(|effects| effects.valid().any(located))
        })
        .collect();
    for area in areas {
        super::life::remove_effects_where(game, area, located);
    }
}

/// A visual effect the engine applies itself to an object, its own creator: a type-4 effect (`CGameEffect(4)`
/// 0x00A652A0, taking the next effect id) of the duration type and milliseconds given, its script int 0 the visual's
/// row (`SetObjectActive`'s, 0x006618B0 at 0x00661B7A to 0x00661BCB).
pub(crate) fn apply_visual_effect(
    game: &mut Game<'_>,
    target: u32,
    row: i32,
    duration_type: i32,
    duration_ms: i32,
    ability: i32,
) {
    let mut e = super::record::new_effect(game.world, game.tables, TYPE_VISUAL_EFFECT, target);
    e.ability = ability;
    e.duration_type = duration_type;
    e.duration_ms = duration_ms;
    e.script.set(VFX_ROW, row);
    super::life::apply_effect_on_object(game, target, e);
}

/// A use's conjure effect as its builder adds it (`Commands::UseAbilityStart` 0x00743F50, 0x007446DA..0x0074479A): for
/// a `ConjureVFX` above 0, a new visual effect (`CGameEffect(4)` 0x00A652A0, taking the next effect id) of duration
/// type 2 and `duration_ms` (the conjure's ms over its speed, truncated:
/// [`crate::game::combat::ability::conjure_effect_ms`]; the effect's +0x2C is milliseconds, `CGameEffect::AddElapsed`
/// 0x0079F2A0), its creator the caster (0x0079F410), its ability, its int 0 the row, and its visual held (flag
/// [`HELD_MARK`] and int [`HELD`] of its engine arguments 1); added to the caster's effects at once
/// (`SEffectsHolder::AddEffect`, the call at 0x0074479A), so the scripts see it from the command's start, before the
/// approach and COMMAND_PENDING. Answers its id, which the use's sub-action 50 keeps as its int 3, 0 for none.
pub(crate) fn add_conjure_effect(game: &mut Game<'_>, caster: u32, row: i32, ability: i32, duration_ms: i32) -> i32 {
    if row <= 0 {
        return 0;
    }
    let mut e = super::record::new_effect(game.world, game.tables, TYPE_VISUAL_EFFECT, caster);
    e.duration_type = DURATION_TEMPORARY;
    e.duration_ms = duration_ms;
    e.ability = ability;
    e.script.set(VFX_ROW, row);
    e.engine.set(HELD_MARK, 1);
    e.engine.set(HELD, 1);
    let id = e.id;
    super::life::apply_effect_on_object(game, caster, e);
    id
}

/// The visual effects row of a deathblow's blood when the event names none (`OnAnimEventDeathblowDamage` 0x006A62F0,
/// 0x3F7).
pub(crate) const DEATHBLOW_BLOOD_EFFECT: i32 = 0x3F7;

/// `CCCreature::OnAnimEventDeathblowDamage` (0x006A62F0), the animation event 30 of a deathblow's clip: a creature that
/// can bleed (`CanBleed` 0x006A3A30, asked at 0x006A632E) is given a visual effect, as the event 38's: a type-4 effect
/// of duration type 1 and duration 0 (0x006A63B5, 0x006A63BC), its int 0 the row (`SetInteger(0, row)`) and the
/// creature its creator, added to its effects holder (`SEffectsHolder::AddEffect`). The row is
/// [`DEATHBLOW_BLOOD_EFFECT`] unless the event's string (an event given, 0x006A633B) parses (`ForScript_StringToInt`,
/// `wcstol` base 0) to a non-zero one (0x006A635D). The effect is instant, so it goes to the host to play once
/// ([`visuals::Order::PlayOnce`](crate::game::effects::visuals::Order::PlayOnce)).
pub(crate) fn on_anim_event_deathblow_damage(game: &mut Game<'_>, object: u32, text: &str) {
    // 0x006A6390: CanBleed false returns; 0x006A63C9: the effect is made and added to the creature's holder.
    if !bleeds(game.world, game.tables, object) {
        return;
    }
    let row = match crate::scripting::strings::wcstol(text) {
        0 => DEATHBLOW_BLOOD_EFFECT,
        parsed => parsed,
    };
    let mut e = super::record::new_effect(game.world, game.tables, TYPE_VISUAL_EFFECT, object);
    e.duration_type = DURATION_INSTANT;
    e.script.set(VFX_ROW, row);
    super::life::apply_effect_on_object(game, object, e);
}

/// Whether the object is a creature with a model that can bleed (`CCCreature::CanBleed` 0x006A3A30, by its appearance),
/// as the two blood events ask it; with no tables at hand, any creature with a model.
fn bleeds(world: &World, tables: &dyn Data, object: u32) -> bool {
    let Some(appearance) = world
        .get(object)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        .and(world.model_state(object))
        .map(|m| m.appearance)
    else {
        return false;
    };
    crate::world::creature::effect_queries::can_bleed(tables, appearance)
}

/// The visual effects row of a decapitation's blood (`OnAnimEventDecapitateVFX` 0x006A5C10: `MOV dword ptr [ESP + 0xc],
/// 0x402` at 0x006A5C59, the request's row).
pub(crate) const DECAPITATE_BLOOD_VFX: i32 = 0x402;

/// `CCCreature::OnAnimEventDecapitateVFX` (0x006A5C10; the animation event 29, `OnAnimationEvent` 0x006C0BF0's case
/// 0x1D, the call at 0x006C0C8D): a creature that can bleed (`CanBleed`, CALL 0x006A5C37, `JZ` at 0x006A5C3E) has the
/// blood [`DECAPITATE_BLOOD_VFX`] placed on it (`VfxManager::Get`, CALL 0x006A5C79, then `Place`, CALL 0x006A5C80), no
/// effect behind it; one that cannot bleed, nothing. Not for a thing that is not a creature.
pub(crate) fn on_anim_event_decapitate_vfx(world: &mut World, tables: &dyn Data, object: u32) {
    if !bleeds(world, tables, object) {
        return;
    }
    world.tell(VisualOrder::Place(VfxPlace {
        object,
        row: DECAPITATE_BLOOD_VFX,
    }));
}

/// The visual effects row of a blocked weapon's spark (`OnAnimEventWeaponBlocked` 0x006A5B70: `MOV dword ptr [ESP + 8],
/// 8` at 0x006A5BBC, the request's row).
pub(crate) const WEAPON_BLOCKED_VFX: i32 = 8;

/// The farthest model level of detail a blocked weapon still sparks at (`Lod::IsModelLevelAtMost2` 0x007C4990: `CMP
/// EAX, 2; SETLE AL` at 0x007C499F, signed, so a creature with no model, level -1, passes).
pub(crate) const WEAPON_BLOCKED_FARTHEST_LEVEL: i32 = 2;

/// `CCCreature::OnAnimEventWeaponBlocked` (0x006A5B70; the animation event 21): a creature whose model is drawn at
/// level of detail [`WEAPON_BLOCKED_FARTHEST_LEVEL`] or nearer (`GetModelLodLevel`, slot 0x64 of its effects holder,
/// CALL 0x006A5B97, `JE` at 0x006A5BA1) has the spark [`WEAPON_BLOCKED_VFX`] placed on it (`VfxManager::Place` with no
/// position and no effect behind it); a farther one, nothing. The event is taken either way. Not for a thing that is
/// not a creature. The level is the one the host last gave ([`crate::rendering::model_lod_level::ModelLevel`]).
pub(crate) fn on_anim_event_weapon_blocked(world: &mut World, object: u32) {
    let creature = world
        .get(object)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    if creature && world.get_model_lod_level(object) <= WEAPON_BLOCKED_FARTHEST_LEVEL {
        world.tell(VisualOrder::Place(VfxPlace {
            object,
            row: WEAPON_BLOCKED_VFX,
        }));
    }
}

/// Takes off an object's visual effects of a row and ability: a use's end takes its conjure effect with it, interrupted
/// or not (0x00746BA0, whose matchers are the effect type, the ability and `EffectMatcher::VfxIs` 0x00742D10:
/// `CDataArrays::GetInteger(2)` on the effect's engine arguments (+0x54, `00742d16 ADD ECX,0x54`), compared with the
/// row at `00742d20 CMP EAX,[ESP+8]`: the engine int 2 the native visual's start wrote its row in (`start_visual`,
/// 0x007A00A0), 0 for an array without one)).
pub(crate) fn remove_visual_effects(game: &mut Game<'_>, target: u32, row: i32, ability: i32) {
    super::life::remove_effects_where(game, target, |e| {
        e.kind == TYPE_VISUAL_EFFECT && e.ability == ability && e.engine.get(super::visuals::VISUAL_ROW) == row
    });
}

#[cfg(test)]
#[test]
fn mod_location_removal_matches_original_target_and_optional_tag_across_areas() {
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "first", "", world.module(), Vec3::ZERO);
    let next = world.add(ObjectType::Area, "next", "", world.module(), Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "other", "", area, Vec3::ZERO);
    world.put_in_area(hero, area);
    let mut game = Game::bare(&mut world);
    let mut spawn = |target, tag| spawn_mod_visual_effect(&mut game, target, 1018, Some(0.0), Some(Vec3::ZERO), tag);
    let first = spawn(hero, 1);
    let second = spawn(hero, 2);
    let separate = spawn(other, 1);
    let held = |world: &World, id| world.effects(area).unwrap().valid_of(id).is_some();
    assert!(held(game.world, first) && held(game.world, second) && held(game.world, separate));
    game.world.put_in_area(hero, next);
    remove_mod_visual_effect(&mut game, hero, 1018, Some(1));
    assert!(!held(game.world, first));
    assert!(held(game.world, second) && held(game.world, separate));
    remove_mod_visual_effect(&mut game, hero, 1018, None);
    assert!(!held(game.world, second));
    assert!(held(game.world, separate));
}
