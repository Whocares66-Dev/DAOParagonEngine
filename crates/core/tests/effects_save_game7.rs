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

/// The hide and show of an object (`CCObject::SetVisible` 0x0069A950 with the effects holder's slot 0x18 on a hide of a cutscene actor,
/// `CCCreature::SetEffectsActive` 0x006A0F10, and slot 0x14 with 0 on a show, 0x0069AA02): a visual stopped by the hide is made
/// once on the show, through the public requests the host drains.
#[test]
fn set_visible_0x0069a950_applies_the_effects_again_once_the_host_drains_the_request() {
    use paragon_core::{Functions, HolderEffects, ObjectType, World, set_visible};
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
    let c = w.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
    let mut vfx = effect(1, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, false);
    vfx.ints = vec![77];
    vfx.visual_stopped = true;
    w.get_mut(c).unwrap().effects.push(vfx);
    set_visible(&mut w, c, false, 0.0, 0.0);
    set_visible(&mut w, c, true, 0.0, 0.0);
    assert_eq!(w.effects_requests, [(c, HolderEffects::Apply)]);
    paragon_core::apply_requested_effects(&mut Functions::new(&mut w));
    assert!(w.effects_requests.is_empty());
    assert!(!w.get(c).unwrap().effects[0].visual_stopped);
    assert_eq!(w.applied_visuals, [(c, 1, 77)]);
    // Shown as it is: no second apply, no second visual.
    w.applied_visuals.clear();
    set_visible(&mut w, c, true, 0.0, 0.0);
    paragon_core::apply_requested_effects(&mut Functions::new(&mut w));
    assert!(w.applied_visuals.is_empty());
}
