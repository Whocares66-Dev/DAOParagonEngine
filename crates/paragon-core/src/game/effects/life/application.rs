//! Taking effects onto a holder and running their apply handlers.

use super::super::animation::{DEATH_PRIORITY, PARALYZE_FLAGS, PARALYZE_PRIORITY};
use super::super::death::get_death_animation;
use super::super::totals::{self, Change};
use super::super::visuals::{self, VisualApplied};
use super::super::{DURATION_DEATH, DURATION_TEMPORARY, EffectData, EffectList, TYPE_UPKEEP};
use super::super::{shimmer, sync_pair};
use super::{Applied, Applying, CAMERA_FOLLOWS_MARK, EngineType, Notify, is_lone_simulated_death, raise_effect_event};
use crate::game::Game;
use crate::tables::effects;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// Puts an effect on an object as the script command ApplyEffectOnObject does (its tail, 0x0065CAFB to 0x0065CB07):
/// only a creature, a placeable, an item or an area of effect takes one; for any other object the effect is dropped.
/// The engine's own adds to those classes come this way too.
pub(crate) fn apply_effect_on_object(game: &mut Game<'_>, target: u32, e: EffectData) {
    let takes_effects = game.world.get(target).is_some_and(|o| {
        matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Item | ObjectType::AreaOfEffect
        )
    });
    if takes_effects {
        hold_effect(game, target, e);
    }
}

/// Hands an effect to its holder (an object, or an area for an effect at a location): applied unless it is invalid
/// already or a second death, then listed whatever became of it (`EffectsManager::AddEffect` 0x007A1920; the list's
/// add `EffectList::AddEffect` 0x00A64900, then the holder's slot 0x34).
pub(crate) fn hold_effect(game: &mut Game<'_>, holder: u32, mut e: EffectData) {
    let Some(listed) = game.world.effects(holder) else {
        return;
    };
    // Whatever the apply answers, the effect is listed: a refused one invalid, as the apply leaves it.
    if e.invalid || is_second_death(listed, &e) {
        e.invalid = true;
    } else {
        apply_effect(game, holder, &mut e, Notify::Told, Applying::HandedOver);
    }
    let Some(listed) = game.world.effects_mut(holder) else {
        return;
    };
    e.top_skipped = e.invalid; // an effect listed invalid does not become the list's top (0x00A6492B)
    listed.list.push(e);
    crate::game::creature_update::mark_effects_dirty(game.world, holder);
}

/// Applies an effect to its holder: step 2 of the module's head (`EffectsManager::ApplyEffect` 0x007A0E30). The
/// effect is not on the holder's list yet when it is handed over ([`Applying`]: or it is, applied again with the
/// holder's other effects); [`Notify`] says whether the holder's script hears of the apply.
pub(in crate::game::effects) fn apply_effect(
    game: &mut Game<'_>,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
    applying: Applying,
) -> Applied {
    if e.invalid || e.kind == 0 {
        e.invalid = true; // 0x007A0E80
        return Applied::Refused;
    }
    if applying == Applying::HandedOver
        && game.world.mod_hooks().has_effect_gates()
        && !game.world.evaluate_effect_gates(game.tables, holder, e)
    {
        e.invalid = true;
        return Applied::Refused;
    }
    follow_with_camera(game.world, game.tables, holder, e);
    let engine_type = EngineType::of(e.kind);
    let applied = match engine_type {
        Some(_) if !runs_engine_effects(game.world, holder) => return Applied::Waits,
        Some(engine_type) => apply_engine_type(game, engine_type, holder, e, notify, applying),
        None => apply_scripted_type(game, holder, e, notify, applying),
    };
    if applied == Applied::Refused {
        e.invalid = true;
    } else if applied == Applied::Stands && applying == Applying::HandedOver {
        use crate::game::data_arrays::{Float, Int};
        let events = game.world.mod_core_events_mut();
        events.push_effect_applied(crate::modding::EffectAppliedRecord {
            holder,
            creator: e.creator,
            effect_id: e.id,
            effect_type: e.kind,
            duration_type: e.duration_type,
            duration: e.duration_ms as f32 / 1000.0,
            ability_id: e.ability,
        });
        if e.kind == super::super::TYPE_DAMAGE {
            events.push_damage_dealt(crate::modding::DamageDealtRecord {
                attacker: e.creator,
                target: holder,
                amount: e.script.get(Float::at(0)),
                damage_type: e.script.get(Int::at(0)),
                ability_id: e.ability,
            });
        }
    }
    applied
}

/// A type whose effects.gda row sets `CameraFollow` puts its holder on the explore camera's follow list, and the
/// effect is marked so that its removal takes the holder off again (0x007A0EA4 to 0x007A0EE3, before the type's own
/// step and whether or not the holder is active).
fn follow_with_camera(world: &mut World, tables: &dyn Data, holder: u32, e: &mut EffectData) {
    let follows = effects::camera_follow(tables, e.kind);
    if follows {
        world.interface_mut().camera_followed.push(holder);
        e.engine.set(CAMERA_FOLLOWS_MARK, 1);
    }
}

/// Whether the holder of id `holder` is active, which an engine type's step waits for (the holder's slot 0x6C:
/// `CCObject::IsActive` 0x00699FA0 for every object class, the active byte set and no deactivation pending; always true
/// for an area, `Stub::ReturnTrue` 0x004137C0). False for an id naming no object.
fn runs_engine_effects(world: &crate::world::World, holder: u32) -> bool {
    world.get(holder).is_some_and(|o| o.kind == ObjectType::Area)
        || world
            .activity(holder)
            .is_some_and(crate::world::state::activity::Activity::is_active)
}

/// The engine's own step for an effect of one of its types, whose answer is the apply's (the call through the
/// table at 0x007A0F18).
fn apply_engine_type(
    game: &mut Game<'_>,
    engine_type: EngineType,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
    applying: Applying,
) -> Applied {
    match engine_type {
        EngineType::Nothing => Applied::Stands,
        EngineType::Marker => shimmer::apply_marker(game.world, holder, e),
        EngineType::Visual => apply_visual(game.world, holder, e, applying),
        EngineType::AreaOfEffect
            if crate::game::combat::aoe::apply_area_of_effect(game.world, game.tables, holder, e, notify).refuses() =>
        {
            Applied::Refused
        }
        EngineType::AreaOfEffect => Applied::Stands,
        EngineType::CameraShake => apply_camera_shake(game.world, holder, e),
        EngineType::Death => apply_death(game, holder, e, notify),
        EngineType::Paralysis => apply_paralysis(game, holder, e),
        EngineType::Total => {
            totals::recompute(game.world, holder, e, Change::Applied);
            Applied::Stands
        }
    }
}

/// A visual effect's step: its visual made ([`visuals::make`], `EffectsManager::ApplyVisualEffect` 0x007A00A0). An
/// effect whose visual is refused for the holder's level of detail is refused with it (the answer 1 at 0x007A00E4),
/// handed over or applied again with the holder's other effects: the first lists it invalid (`AddEffect` 0x007A1920),
/// the second takes it off the list (the walk's drop, [`super::super::suspend::apply_listed_effect`]). One that has its
/// visual, or is left under a death, stands.
fn apply_visual(world: &mut World, holder: u32, e: &mut EffectData, applying: Applying) -> Applied {
    match visuals::make(world, holder, e) {
        VisualApplied::Refused => Applied::Refused,
        // An effect handed over with its visual made already (a copy of one that is on a holder) is shown on this
        // holder too; the exe leaves it with the first holder's visual.
        VisualApplied::Kept if applying == Applying::HandedOver => {
            visuals::show(world, holder, e);
            Applied::Stands
        }
        _ => Applied::Stands,
    }
}

/// The death's step (`EffectsManager::ApplyDeathEffectHandler` 0x007A12E0): the effect is made a death (its duration
/// type, the priority that outranks every animation, the death's animation; an unsynchronised death marked for the
/// execute-effect command, engine int 3), the holder's script is told and may refuse it; if it stands the holder's
/// innate visuals are stopped and the death is queued as its animation. The creature's dying itself
/// begins once. Resuming an inactive holder can be the first time its handler runs.
fn apply_death(game: &mut Game<'_>, holder: u32, e: &mut EffectData, notify: Notify) -> Applied {
    e.duration_type = DURATION_DEATH;
    e.priority = DEATH_PRIORITY;
    let row = e.script.get(super::super::death::DEATH_ROW);
    let unsync = e.script.get(super::super::death::DEATH_SYNC) == 0;
    e.animation = get_death_animation(game.tables, row, unsync, false);
    if unsync {
        e.engine.set(super::super::death::ENGINE_INT_UNSYNC, 1);
    }
    raise_apply_effect(game, holder, e, notify);
    if e.invalid {
        return Applied::Refused; // the test at 0x007A137B
    }
    if e.engine.get(super::super::death::DEATH_RAISED_MARK) == 1 {
        super::super::death::stop_innate_visuals(game.world, holder);
    } else {
        super::super::death::apply_death_natively(game.world, holder, e.creator);
    }
    super::super::animation::execute_effect(game, holder, e);
    Applied::Stands
}

/// A paralysis's step (`EffectsManager::ApplyParalyze` 0x007A05B0): the effect is given the flags that disable its
/// holder and the priority just under a death's (the engine reads no table row for its own types), its visual is
/// started, and it is queued as the holder's animation.
fn apply_paralysis(game: &mut Game<'_>, holder: u32, e: &mut EffectData) -> Applied {
    e.flags = PARALYZE_FLAGS;
    e.priority = PARALYZE_PRIORITY;
    visuals::make_named(game.world, holder, e);
    super::super::animation::execute_effect(game, holder, e);
    Applied::Stands
}

/// The apply of a type that is the scripts' (the second branch of `ApplyEffect` 0x007A0E30, from 0x007A0F21): the
/// sync refusal; the script's event with the visual's start; the clip's length; and, for an effect still valid,
/// the holder's upkeep cost or death state, its animation, and a sync effect's start.
fn apply_scripted_type(
    game: &mut Game<'_>,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
    applying: Applying,
) -> Applied {
    let sync = game.tables.has_install() && sync_pair::is_sync(game.tables, e);
    if sync && sync_pair::refused(game, holder, e, applying) {
        e.invalid = true;
    } else {
        raise_apply_effect(game, holder, e, notify);
    }
    // The clip's length is taken for an effect refused above as well (0x007A11DC comes before the test at
    // 0x007A1260); an instant effect whose type the holder already lists is refused here.
    // Showing a sync pair resumes its command. The entry clip was already counted on first apply.
    let resuming_pair = sync && matches!(applying, Applying::Again(_));
    if !resuming_pair && !super::super::animation::animate_effect(game.world, game.tables, holder, e) {
        return Applied::Refused;
    }
    if e.invalid {
        return Applied::Refused;
    }
    // Vanilla sums upkeep at 0x007A1114 before checking script and animation refusals at 0x007A1260.
    // Paragon adds the new effect's cost only after it passes both checks (#523).
    if e.kind == TYPE_UPKEEP {
        totals::recompute(game.world, holder, e, Change::Applied);
    }
    if is_lone_simulated_death(game.world, holder, e) {
        super::super::death::on_death(game.world, game.tables, holder); // the holder's slot 0x78, 0x007A1226
    }
    super::super::animation::execute_effect(game, holder, e); // the holder's slot 0x1C, 0x007A129E
    sync_pair::start(game.world, game.tables, holder, e, notify);
    Applied::Stands
}

/// Tells the holder's script of an effect being applied, which may mark it invalid, then starts the effect's visual
/// (`EffectsHolder::RaiseApplyEffect` 0x0079FE90: EVENT_TYPE_APPLY_EFFECT unless the holder's notify byte is off,
/// 0x0079FEB2, then `StartEffectVisual` at 0x007A0078 whatever the script said: an invalid effect has its visual's
/// row cleared there).
fn raise_apply_effect(game: &mut Game<'_>, holder: u32, e: &mut EffectData, notify: Notify) {
    if notify == Notify::Told
        && !raise_effect_event(
            game,
            holder,
            crate::scripting::event_types::apply_effect::applying(e.clone()),
        )
    {
        e.invalid = true;
    }
    visuals::make_named(game.world, holder, e);
}

/// Whether an effect handed to a holder is a second death: a death-duration effect for a holder that lists a valid
/// one (`AddEffect` 0x007A1920, the collection at 0x007A1960). The duration type asked is the one the effect comes
/// with, before the death's own step makes every death effect one.
fn is_second_death(holder: &EffectList, e: &EffectData) -> bool {
    e.duration_type == DURATION_DEATH && holder.valid().any(|x| x.duration_type == DURATION_DEATH)
}

/// A temporary camera shake applied (`EffectsManager::ApplyCameraShake` 0x0079F300 through `CCObject::ApplyCameraShake`
/// 0x00695FE0): told to the host ([`crate::world::World::tell`]), which starts the shake
/// ([`crate::camera::CameraShake::apply_camera_shake_params`]). The host reads it as a message.
#[derive(Clone, Debug, bevy_ecs::message::Message)]
pub struct CameraShakeApplied {
    /// The effect's holder.
    pub holder: u32,
    /// The effect: its duration in its +0x2C, the shake's four floats in its script arguments.
    pub effect: EffectData,
}

/// A screen shake's step (`EffectsManager::ApplyCameraShake` 0x0079F300): only a temporary shake is carried out, handed
/// to the camera with the effect (the holder's slot 0x48; the host plays the [`CameraShakeApplied`] told). A shake of
/// any other duration type is refused. A shake has no removal: it runs for its own time.
fn apply_camera_shake(world: &mut World, holder: u32, e: &EffectData) -> Applied {
    if e.duration_type != DURATION_TEMPORARY {
        return Applied::Refused;
    }
    world.tell(CameraShakeApplied {
        holder,
        effect: e.clone(),
    });
    Applied::Stands
}
