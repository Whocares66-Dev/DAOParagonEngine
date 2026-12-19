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

/// Lod::IsModelLevelAtMost2 (0x007C4990) uses a signed comparison, so a missing
/// model (-1) passes the same gate as the last permitted level (2).
#[test]
fn instant_visual_uses_the_signed_model_level_cutoff() {
    for (level, plays) in [(None, 1), (Some(0), 1), (Some(2), 1), (Some(3), 0)] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        if let Some(level) = level {
            w.insert_model_level(c, level);
        } else {
            w.remove_model_level(c);
        }
        vfx_instant(&mut w, c, "5");
        assert_eq!(w.visuals().played_once().len(), plays, "level {level:?}");
    }
}

/// CCObject::OnAnimEventVFXInstant (0x00696DE0) creates an instant type-4 visual on the
/// object's holder. It plays once and is gone at the holder's next age (0x007A0B10).
#[test]
fn instant_visual_plays_the_row_once_on_its_creator() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    w.insert_model_level(c, 0);
    for row in ["1514", "3"] {
        vfx_instant(&mut w, c, row);
    }
    let played = w.visuals().played_once();
    assert_eq!(played.len(), 2);
    for ((target, e), row) in played.into_iter().zip([1514, 3]) {
        assert_eq!((target, e.creator), (c, c));
        assert_eq!((e.kind, e.duration_type, e.duration_ms), (4, 1, 0));
        assert_eq!(e.script.ints(), [row]);
    }
    crate::game::effects::age::expire_effects_in(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(w.effects(c).unwrap().is_empty());
    assert!(w.effects(other).unwrap().is_empty());
}
