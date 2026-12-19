//! Ending and removing listed effects, with their remove handlers.

use super::super::manager::{Callback, EffectPredicate, Walked, effect_at, effect_at_mut, place_of};
use super::super::totals::{self, Change};
use super::super::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, EffectData, TYPE_UPKEEP, sync_pair, visuals};
use super::{CAMERA_FOLLOWS_MARK, EngineType, Notify, is_lone_simulated_death, raise_effect_event};
use crate::game::Game;
use crate::game::data_arrays::Lists;
use crate::world::World;

/// Ends a holder's valid effect of an id, as a script's RemoveEffect does. One not there, or already ended, is left
/// alone.
pub(crate) fn remove_effect(game: &mut Game<'_>, holder: u32, id: i32) {
    if super::end_effect(game, holder, id, Notify::Told) == Walked::Drop {
        super::drop_ended_effect(game.world, holder, id);
    }
}

/// Ends the effects of a holder that a test picks: never one already ended, nor an equipped, innate or death
/// effect.
pub fn remove_effects_where(game: &mut Game<'_>, holder: u32, pick: impl Fn(&EffectData) -> bool) {
    remove_matching_effects(game, holder, &|e| !e.invalid && pick(e), false);
}

/// Ends the effects of a holder that a filter matches (`EffectsHolder::RemoveMatchingEffects` 0x007A0C90, the
/// manager's `EndMatchingEffects` 0x007A0AF0 under it). The effects that are part of what the holder is or wears are
/// spared unless `include_protected`: the equipped (4), the innate (5) and the death (6).
pub(crate) fn remove_matching_effects(
    game: &mut Game<'_>,
    holder: u32,
    pick: EffectPredicate<'_>,
    include_protected: bool,
) {
    let filter = |e: &EffectData| {
        pick(e)
            && (include_protected || !matches!(e.duration_type, DURATION_DEATH | DURATION_INNATE | DURATION_EQUIPPED))
    };
    super::super::manager::for_each_matching_effect(game, holder, &filter, Callback::End, Notify::Told);
}

/// Ends the holder's first valid effect of an id ([`end_listed_effect`] on it), for a caller that names the effect by
/// its id alone.
pub(in crate::game::effects) fn end_effect(game: &mut Game<'_>, holder: u32, id: i32, notify: Notify) -> Walked {
    let Some(at) = game
        .world
        .effects(holder)
        .and_then(|listed| listed.list.iter().position(|e| e.id == id && !e.invalid))
    else {
        return Walked::Keep;
    };
    end_listed_effect(game, holder, id, at, notify)
}

/// Ends the effect the holder lists at `at` under `id`, if it is still valid: step 3 of the module's head
/// (`EffectsManager::EndEffect` 0x007A0A90, which is given the effect itself, so a walk ends the copy it reached and
/// never another listed under the same id: a copy keeps its id). The effect is invalid from before its removal runs,
/// so its REMOVE_EFFECT script and every query see it so. The answer says whether the caller's walk takes it off the
/// list now ([`Walked::Drop`]: only on a holder whose immediate byte is set, 0x007A0AC1) or leaves it for the
/// holder's next update.
///
/// Not ported: the undo (a removal answering other than 1 puts the invalid mark back, 0x007A0AD8); every removal
/// the exe installs, and the scripted path, answers 1.
pub(in crate::game::effects) fn end_listed_effect(
    game: &mut Game<'_>,
    holder: u32,
    id: i32,
    at: usize,
    notify: Notify,
) -> Walked {
    let Some(at) = place_of(game.world, holder, id, at) else {
        return Walked::Keep;
    };
    let Some(e) = game
        .world
        .effects_mut(holder)
        .and_then(|listed| listed.list.get_mut(at))
    else {
        return Walked::Keep;
    };
    // Nothing is done to an effect already invalid (0x007A0A9E).
    if e.invalid {
        return Walked::Keep;
    }
    let removed_record = crate::modding::EffectRemovedRecord {
        holder,
        creator: e.creator,
        effect_id: e.id,
        effect_type: e.kind,
        ability_id: e.ability,
    };
    e.invalid = true;
    game.world.mod_core_events_mut().push_effect_removed(removed_record);
    remove(game, holder, id, at, notify);
    crate::game::creature_update::mark_effects_dirty(game.world, holder); // the holder's slot 0x34, 0x007A0ABE
    if game.world.effect_events().keeping.contains(&holder) {
        Walked::Drop
    } else {
        Walked::Keep
    }
}

/// Undoes the apply of the effect the holder lists at `at` under `id`: step 4 of the module's head
/// (`EffectsManager::RemoveEffect` 0x007A08E0). The effect itself is left as it is, on the list: an end has marked
/// it invalid before, and a holder being suspended keeps it valid, to apply it again.
pub(in crate::game::effects) fn remove(game: &mut Game<'_>, holder: u32, id: i32, at: usize, notify: Notify) {
    let Some(e) = effect_at(game.world, holder, id, at) else {
        return;
    };
    let kind = e.kind;
    if e.engine.get(CAMERA_FOLLOWS_MARK) == 1 {
        game.world.interface_mut().camera_followed.retain(|&c| c != holder); // 0x007A0928
    }
    match EngineType::of(kind) {
        Some(EngineType::Nothing | EngineType::CameraShake) => {}
        // `RemoveVisualEffect` 0x007A0150, for a paralysis through `RemoveParalyze` 0x007A05F0.
        Some(EngineType::Marker | EngineType::Visual | EngineType::Paralysis) => {
            visuals::stop_listed(game.world, holder, id, at);
        }
        // `RemoveAreaOfEffect` 0x007A0520: the visual stopped, the object the apply made asked to end, and the
        // effect's link to it cleared (0x007A0588).
        Some(EngineType::AreaOfEffect) => {
            visuals::stop_listed(game.world, holder, id, at);
            if let Some(e) = effect_at_mut(game.world, holder, id, at) {
                // Ending the area of effect only queues its destroy event.
                let mut unlinked = EffectData {
                    aoe_object_id: e.aoe_object_id.take(),
                    script: std::mem::take(&mut e.script),
                    ..EffectData::default()
                };
                crate::game::combat::aoe::remove_area_of_effect(game.world, &mut unlinked);
                if let Some(e) = effect_at_mut(game.world, holder, id, at) {
                    e.aoe_object_id = unlinked.aoe_object_id;
                    e.script = unlinked.script;
                }
            }
        }
        // `RemoveDeathEffectHandler` 0x007A1410: cancel pending death if no valid death effect remains, tell the
        // script, then show the holder's innate visuals again.
        Some(EngineType::Death) => {
            super::super::death::cancel_pending_death_if_unheld(game.world, holder);
            raise_remove_effect(game, holder, id, at, notify);
            super::super::death::restart_innate_visuals(game, holder, notify);
        }
        Some(EngineType::Total) => {
            totals::recompute(
                game.world,
                holder,
                &EffectData {
                    id,
                    kind,
                    ..EffectData::default()
                },
                Change::Removed,
            );
        }
        None => remove_scripted_type(game, holder, id, at, notify),
    }
}

/// The removal of a type that is the scripts' (`RemoveEffect` from 0x007A0975): the script told and the visual
/// stopped; what a sync effect took of the holder given back (the holder's slot 0x74, which clears the marks on
/// the effect, written back to the listed one); a
/// simulated death's holder revived unless a death or another simulated death still holds it down (the holder's
/// slot 0x7C, 0x007A09B0); an upkeep effect's cost taken out of the holder's total.
fn remove_scripted_type(game: &mut Game<'_>, holder: u32, id: i32, at: usize, notify: Notify) {
    let mut flags = std::mem::take(&mut game.world.effect_events_mut().release_flags);
    let Some(e) = effect_at(game.world, holder, id, at) else {
        game.world.effect_events_mut().release_flags = flags;
        return;
    };
    let ended = e.invalid;
    // The script can change the holder's list. Keep the release information from before it ran.
    flags.extend_from_slice(e.engine.flags());
    let mut release = EffectData {
        id,
        kind: e.kind,
        creator: e.creator,
        engine: Lists {
            flags,
            ..Lists::default()
        }
        .into(),
        ..EffectData::default()
    };
    raise_remove_effect(game, holder, id, at, notify);
    sync_pair::release(game.world, game.tables, holder, &mut release);
    let mut flags = Lists::from(std::mem::take(&mut release.engine)).flags;
    if let Some(listed) = effect_at_mut(game.world, holder, id, at)
        && listed.engine.flags() != flags.as_slice()
    {
        if listed.engine.flags().len() == flags.len() {
            for (index, &flag) in flags.iter().enumerate() {
                listed.engine.set_flag(index, flag);
            }
        } else {
            listed.engine.set_flags(std::mem::take(&mut flags));
        }
    }
    let cached = &mut game.world.effect_events_mut().release_flags;
    if flags.capacity() > cached.capacity() {
        flags.clear();
        *cached = flags;
    }
    if is_lone_simulated_death(game.world, holder, &release) {
        super::super::death::on_revive(game.world, game.tables, holder);
    }
    if release.kind == TYPE_UPKEEP {
        // EndEffect already invalidated just this entry. Exclude no script ID (-1 is
        // reserved), so valid copies still count. Suspension keeps the entry valid.
        if ended {
            release.id = -1;
        }
        totals::recompute(game.world, holder, &release, Change::Removed);
    }
}

/// Tells the holder's script of the effect `id`, listed at `at`, being removed, then stops that effect's visual
/// (`EffectsManager::RaiseRemoveEffect` 0x007A0840: EVENT_TYPE_REMOVE_EFFECT unless the holder's notify byte is
/// off, 0x007A0874, then `RemoveVisualEffect` at 0x007A08C0 either way).
fn raise_remove_effect(game: &mut Game<'_>, holder: u32, id: i32, at: usize, notify: Notify) {
    if notify == Notify::Told
        && let Some(e) = effect_at(game.world, holder, id, at).cloned()
    {
        raise_effect_event(game, holder, crate::scripting::event_types::remove_effect::removing(e));
    }
    visuals::stop_listed(game.world, holder, id, at);
}

/// Takes an ended effect off its holder's list (`EffectList::RemoveEffect` 0x00A64840, then the holder's slot
/// 0x34): what the holder's update does for every invalid effect, and a removal does at once on a holder that is
/// being emptied.
pub(crate) fn drop_ended_effect(world: &mut World, holder: u32, id: i32) {
    let Some(listed) = world.effects_mut(holder) else {
        return;
    };
    let Some(at) = listed.list.iter().position(|x| x.id == id && x.invalid) else {
        return;
    };
    super::super::animation::remove_effect(listed, at);
    crate::game::creature_update::mark_effects_dirty(world, holder);
}

/// Ends a holder's effect of an id unless it is equipped, innate or the death's (`SEffectsHolder::RemoveEffectById`
/// 0x007A1740: `RemoveMatchingEffects` with the id and the protected durations spared, 0x007A179C).
pub(crate) fn remove_effect_by_id(game: &mut Game<'_>, holder: u32, id: i32) {
    remove_matching_effects(game, holder, &|e| e.id == id, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::effects::DURATION_TEMPORARY;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// `EffectsManager::EndEffect` (0x007A0A90) guards reentrancy per effect instance via `effect->invalid`, so while
    /// copy 1's `REMOVE_EFFECT` runs, ending copy 2 sharing the same effect id still succeeds and re-ending copy 1 is
    /// skipped by `e.invalid`.
    #[test]
    fn remove_effect_handler_can_end_second_copy_with_same_id() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);

        let copy = EffectData {
            id: 77,
            kind: 1014,
            duration_type: DURATION_TEMPORARY,
            duration_ms: 5000,
            ..EffectData::default()
        };
        w.effects_mut(c).unwrap().push(copy.clone());
        w.effects_mut(c).unwrap().push(copy);

        // Copy 0 as its own `REMOVE_EFFECT` call finds it: already invalid.
        w.effects_mut(c).unwrap().list[0].invalid = true;

        {
            let mut f = crate::scripting::delivery::functions(&mut w);
            // Re-ending copy 0 directly is skipped because `e.invalid` is already true.
            assert_eq!(end_listed_effect(&mut f.game, c, 77, 0, Notify::Quiet), Walked::Keep);
            assert!(f.game.world.mod_core_events_mut().take_effect_removed().is_empty());

            // Ending by id finds valid copy 1 and removes it: copy 0's removal under way holds nothing of the id back.
            remove_effect(&mut f.game, c, 77);
            assert_eq!(f.game.world.mod_core_events_mut().take_effect_removed().len(), 1);

            // A third removal finds no valid copy left.
            remove_effect(&mut f.game, c, 77);
            assert!(f.game.world.mod_core_events_mut().take_effect_removed().is_empty());
        }

        let listed = &w.effects(c).unwrap().list;
        assert!(listed[0].invalid && listed[1].invalid);
    }
}
