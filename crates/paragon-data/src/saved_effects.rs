//! A holder's effects as a save holds them, and back: core's [`EffectData`] to DAOLib's [`SavedEffect`] for a save's
//! writer, and a save's effects to core's for a load.
//!
//! A save writes each effect its holder lists and that is valid ([`queries::saved_effects`]), field by field:
//! id 0x40E5, type 0x40E6, duration type 0x40E7, duration 0x40E8 and time elapsed 0x40EA (both milliseconds), animation
//! 0x40EB, its animation priority 0x40EC (`GetAnimationPriority`'s answer, not the stored one), creator 0x40ED, ability
//! 0x40EE, area-of-effect object id 0x40F1 (+0x78, `SavegameEffectResource2`), flags 0x40F3, the script's arguments
//! 0x4100 and the engine's 0x40F0, each list whole (`CGameEffect::WriteToSave` 0x00A65490,
//! `CDataArrays::WriteToSave` 0x00A5AA60). It leaves out the invalid word, the started byte and the visual's handle,
//! which a load leaves clear: the load fills the list only, and the holder's placement applies it
//! (`CGameEffect::ReadFromSave` 0x00A656F0, `EffectList::ReadFromSave` 0x00A64B10).

use paragon_core::game::data_arrays::Lists;
use paragon_core::game::effects::{EffectData, EffectList, animation, queries};
use paragon_core::math::{Quat, Vec3};
use paragon_formats::save::{DataArrays, SavedEffect};

/// The effects a save writes for a holder, in its list's order.
pub fn saved_effects(effects: &EffectList) -> Vec<SavedEffect> {
    queries::saved_effects(effects).map(saved_effect).collect()
}

/// One effect as a save writes it.
pub fn saved_effect(e: &EffectData) -> SavedEffect {
    SavedEffect {
        id: e.id,
        kind: e.kind,
        duration_type: e.duration_type,
        duration_ms: e.duration_ms,
        elapsed_ms: e.elapsed_ms,
        animation: e.animation,
        saved_priority: Some(animation::animation_priority(e)), // the call at 0x00A6555D
        creator: e.creator,
        ability: e.ability,
        aoe_object_id: e.aoe_object_id,
        flags: Some(e.flags),
        engine: saved_arrays(&e.engine),
        data: saved_arrays(&e.script),
    }
}

/// One effect as a load fills it: listed, not applied, with no visual and not started.
pub fn effect(e: &SavedEffect) -> EffectData {
    EffectData {
        id: e.id,
        kind: e.kind,
        creator: e.creator,
        ability: e.ability,
        // A Paragon JSON save older than field 16625 (#373) has no word: its area-of-effect effect's object 0, set
        // together with the word by the apply (0x007A0230), stands for it. Read only here, never at run time.
        aoe_object_id: e
            .aoe_object_id
            .or_else(|| (e.kind == paragon_core::game::effects::TYPE_AOE).then(|| e.data.objects.first().copied())?)
            .filter(|&id| id != paragon_core::scripting::value::OBJECT_INVALID),
        duration_type: e.duration_type,
        duration_ms: e.duration_ms,
        elapsed_ms: e.elapsed_ms,
        flags: e.flags.unwrap_or(0),
        animation: e.animation,
        priority: e.priority(), // 0x40EC into +0x38
        script: core_arrays(&e.data),
        engine: core_arrays(&e.engine),
        ..EffectData::default()
    }
}

/// A block of core's (`CDataArrays`) as a save writes it (`CDataArrays::WriteToSave` 0x00A5AA60): each list whole, the
/// flags as the save's bools list (0x4103). The one conversion for every holder: an effect's, a command's, a
/// sub-action's, a queued event's.
pub fn saved_arrays(a: &paragon_core::game::data_arrays::DataArrays) -> DataArrays {
    saved_lists(a.to_lists())
}

pub(crate) fn saved_lists(lists: Lists) -> DataArrays {
    DataArrays {
        ints: lists.ints,
        floats: lists.floats,
        bools: lists.flags,
        objects: lists.objects,
        strings: lists.strings,
        vectors: lists.vectors.into_iter().map(Vec3::to_array).collect(),
        quaternions: lists.quaternions.into_iter().map(Quat::to_array).collect(),
    }
}

/// A save's block as core's (`CDataArrays::ReadFromSave` 0x00A5BAD0), each list whole.
pub fn core_arrays(d: &DataArrays) -> paragon_core::game::data_arrays::DataArrays {
    Lists {
        ints: d.ints.clone(),
        floats: d.floats.clone(),
        flags: d.bools.clone(),
        objects: d.objects.clone(),
        strings: d.strings.clone(),
        vectors: d.vectors.iter().copied().map(Vec3::from_array).collect(),
        quaternions: d.quaternions.iter().copied().map(Quat::from_array).collect(),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game::effects::{DURATION_DEATH, DURATION_TEMPORARY, Visual};

    fn full() -> EffectData {
        let args = |n: i32| {
            paragon_core::game::data_arrays::DataArrays::from(Lists {
                ints: vec![n, n + 1],
                floats: vec![n as f32 * 0.5],
                flags: vec![0, 1],
                objects: vec![n as u32 + 100],
                strings: vec![format!("s{n}")],
                vectors: vec![Vec3::new(1.0, 2.0, n as f32)],
                quaternions: vec![Quat::from_array([0.0, 0.0, 0.0, 1.0])],
            })
        };
        EffectData {
            id: 7,
            kind: 1014,
            creator: 42,
            ability: 3003,
            aoe_object_id: Some(77),
            duration_type: DURATION_TEMPORARY,
            duration_ms: 4000,
            elapsed_ms: 1250,
            flags: 0x10,
            animation: 148,
            priority: 981,
            script: args(1),
            engine: args(5),
            ..EffectData::default()
        }
    }

    /// A Paragon JSON save older than field 16625 (#373) keeps its area of effect: an EFFECT_TYPE_AOE effect with no
    /// word takes its object 0 at the load, so its aura is still found and attached; any other type takes none.
    #[test]
    fn a_legacy_save_without_the_aoe_word_takes_object_0_at_the_load() {
        let mut e = saved_effect(&EffectData {
            kind: paragon_core::game::effects::TYPE_AOE,
            ..full()
        });
        e.aoe_object_id = None;
        assert_eq!(effect(&e).aoe_object_id, Some(101));
        e.kind = 1014;
        assert_eq!(effect(&e).aoe_object_id, None);
    }

    /// The contract's property 9 (`CGameEffect::WriteToSave` 0x00A65490, `ReadFromSave` 0x00A656F0): every field a save
    /// writes comes back as it was, the durations in milliseconds and both argument sets whole.
    #[test]
    fn p9_an_effect_comes_back_from_a_save_with_every_field_it_writes() {
        let e = full();
        assert_eq!(effect(&saved_effect(&e)), e);
    }

    /// Property 9: the invalid word, the started byte and the visual's handle are not written; a loaded effect is
    /// valid, not started and shows nothing until its holder's placement applies it.
    #[test]
    fn p9_a_save_leaves_out_the_invalid_word_the_started_byte_and_the_visual() {
        let mut e = full();
        e.started = true;
        e.visual = Visual::Made;
        let loaded = effect(&saved_effect(&e));
        assert!(!loaded.invalid && !loaded.started);
        assert_eq!(loaded.visual, Visual::None);
    }

    /// Property 9: the priority written is `GetAnimationPriority`'s (0x00A65380, at 0x00A6555D): 999 for a
    /// death-duration effect, 0 for a scripted type with no animation, else its own.
    #[test]
    fn p9_a_save_writes_the_animation_priority_the_effect_ranks_by() {
        let e = full();
        for (case, effect, written) in [
            ("its own", e.clone(), 981),
            (
                "none without an animation",
                EffectData {
                    animation: 0,
                    ..e.clone()
                },
                0,
            ),
            (
                "a death's",
                EffectData {
                    duration_type: DURATION_DEATH,
                    ..e
                },
                999,
            ),
        ] {
            assert_eq!(saved_effect(&effect).priority(), written, "{case}");
        }
    }

    /// Property 9: a holder's list is written without its invalid effects.
    #[test]
    fn p9_a_holders_invalid_effects_are_not_written() {
        let list: EffectList = vec![
            full(),
            EffectData {
                id: 8,
                invalid: true,
                ..full()
            },
        ]
        .into();
        let ids: Vec<i32> = saved_effects(&list).iter().map(|e| e.id).collect();
        assert_eq!(ids, [7]);
    }
}
