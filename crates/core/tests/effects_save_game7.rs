//! What a save keeps of an effect (`EffectsHolder::WriteToSave` 0x00A64E20, `CGameEffect::WriteToSave` 0x00A65490): which
//! effects are written and the animation priority each is written with (`CGameEffect::GetAnimationPriority` 0x00A65380).

use paragon_core::{
    DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, TYPE_VISUAL_EFFECT, animation_priority,
    saved_effects,
};

fn effect(id: i32, kind: i32, duration_type: i32, invalid: bool) -> EffectData {
    EffectData {
        id,
        kind,
        duration_type,
        invalid,
        ..EffectData::default()
    }
}

/// 0x00A64F33 (`CMP dword ptr [ESI + 0x48], 1`): an effect is skipped only where its invalid word is 1, so an instant effect still
/// held is written, and the list is not cut short for the invalid ones.
#[test]
fn effects_holder_write_to_save_0x00a64e20_writes_every_effect_not_invalid_in_order() {
    let held = [
        effect(1, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, false),
        effect(2, TYPE_VISUAL_EFFECT, DURATION_INSTANT, false),
        effect(3, 1040, DURATION_TEMPORARY, true),
        effect(4, 1014, DURATION_TEMPORARY, false),
    ];
    let ids: Vec<i32> = saved_effects(&held).iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 2, 4]);
}

/// 0x00A6555D: the priority a record is written with is `GetAnimationPriority`'s: 999 for the death's duration type, 0 for a
/// scripted type with no animation, else the effect's own.
#[test]
fn cgame_effect_write_to_save_0x00a65490_writes_the_animation_priority() {
    let held = EffectData {
        kind: 1014,
        duration_type: DURATION_TEMPORARY,
        animation: 148,
        priority: 981,
        ..EffectData::default()
    };
    assert_eq!(animation_priority(&held), 981);
    assert_eq!(
        animation_priority(&EffectData {
            animation: 0,
            ..held.clone()
        }),
        0
    );
    assert_eq!(
        animation_priority(&EffectData {
            duration_type: DURATION_DEATH,
            ..held
        }),
        999
    );
}
