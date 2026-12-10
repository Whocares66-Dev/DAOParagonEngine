use crate::game::combat::aoe::AoeData;
use crate::math::Vec3;
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `anim_event_vfx_instant` over a game with no tables, for the object `o` and the event's string `text`.
fn vfx_instant(w: &mut World, o: u32, text: &str) {
    super::anim_event_vfx_instant(&mut crate::scripting::delivery::functions(w).game, o, text);
}

/// 0x00696E9D: an instant visual raised on an area of effect has that area's creator for its creator.
#[test]
fn on_anim_event_vfx_instant_0x00696de0_gives_an_area_of_effect_its_creator() {
    let (mut w, area) = world();
    let owner = creature(&mut w, area, 0, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
    w.insert_part(
        aoe,
        AoeData {
            creator: owner,
            ..AoeData::default()
        },
    );
    vfx_instant(&mut w, aoe, "7");
    assert_eq!(w.visuals().played_once().len(), 1);
    assert_eq!(w.visuals().played_once()[0].1.creator, owner);
}

/// 0x004C0950 (`wcstol` base 0) and the JZ at 0x00696E39: the row is the string's number as wcstol reads it (hex
/// included); a row of 0, text not a number among them, adds nothing.
#[test]
fn on_anim_event_vfx_instant_0x00696de0_reads_the_row_as_wcstol_and_skips_0() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for text in ["0", "", "none"] {
        vfx_instant(&mut w, c, text);
    }
    assert!(w.visuals().played_once().is_empty());
    vfx_instant(&mut w, c, "0x10");
    vfx_instant(&mut w, c, "12abc");
    let rows: Vec<&[i32]> = w.visuals().played_once().iter().map(|(_, e)| e.script.ints()).collect();
    assert_eq!(rows, [&[16][..], &[12][..]]);
}

/// `Lod::IsModelLevelAtMost2` (0x007C4990, JZ at 0x00696E4A): a model drawn above level 2 gets nothing; level 2
/// passes.
#[test]
fn on_anim_event_vfx_instant_0x00696de0_skips_a_model_above_level_2() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.insert_model_level(c, super::VFX_INSTANT_LAST_MODEL_LEVEL + 1);
    vfx_instant(&mut w, c, "5");
    assert!(w.visuals().played_once().is_empty());
    w.insert_model_level(c, super::VFX_INSTANT_LAST_MODEL_LEVEL);
    vfx_instant(&mut w, c, "5");
    assert_eq!(w.visuals().played_once().len(), 1);
}

/// `SETLE` at 0x007C49A2 is signed: an object with no model (`GetModelLodLevel`'s -1) passes and gets its effect.
#[test]
fn on_anim_event_vfx_instant_0x00696de0_passes_an_object_with_no_model() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.remove_model_level(c);
    assert_eq!(
        w.get_model_lod_level(c),
        crate::rendering::model_lod_level::NO_MODEL_LEVEL
    );
    vfx_instant(&mut w, c, "5");
    assert_eq!(w.visuals().played_once().len(), 1);
}

/// 0x00696E67, 0x00696E80, 0x00696E87, 0x00696E8F: a type-4 effect, duration type 1 (instant), duration 0, int 0
/// the row.
#[test]
fn on_anim_event_vfx_instant_0x00696de0_makes_an_instant_visual_effect_of_the_row() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    vfx_instant(&mut w, c, "1514");
    let (target, e) = &w.visuals().played_once()[0];
    assert_eq!(*target, c);
    assert_eq!(e.kind, crate::game::effects::TYPE_VISUAL_EFFECT);
    assert_eq!(e.duration_type, crate::game::effects::DURATION_INSTANT);
    assert_eq!(e.duration_ms, 0);
    assert_eq!(e.script.ints(), [1514]);
}

/// 0x00696E9D: the creator is the object itself where it is no area of effect. `AddEffect` 0x007A1A20 on the
/// object's own holder: the visual is played once on it and, instant, not kept after the holder's next age
/// (0x007A0B10).
#[test]
fn on_anim_event_vfx_instant_0x00696de0_adds_to_the_objects_holder_and_keeps_nothing() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    vfx_instant(&mut w, c, "3");
    assert_eq!(w.visuals().played_once().len(), 1);
    assert_eq!(w.visuals().played_once()[0].0, c);
    assert_eq!(w.visuals().played_once()[0].1.creator, c);
    crate::game::effects::age::expire_effects(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(w.effects(c).unwrap().is_empty());
    assert!(w.effects(other).unwrap().is_empty());
}
