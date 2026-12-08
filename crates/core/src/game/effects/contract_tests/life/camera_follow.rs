//! Effects that add or remove holders from the camera's follow list.

use super::*;

/// effects.gda's CameraFollow, set on rows 1014 and 10.
const FOLLOW_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(136, "CameraFollow", 1014, 1), (136, "CameraFollow", 10, 1)],
    ..crate::test_support::Tables::NONE
};

/// When an effect of a type whose effects.gda row sets CameraFollow is applied, the effects holder shall immediately
/// append its holder to the explore camera's follow list, once for each such effect. [`ApplyEffect` 0x007A0E30:
/// 0x007A0EB8, `SetObjectFollowed(id, true)` at 0x007A0ED7, before the handlers; `SetObjectFollowed` 0x007EED00]
#[test]
fn a_camera_follow_types_holder_is_appended_to_the_follow_list() {
    const FOLLOWED: Tables = Tables {
        ints: &[(136, "CameraFollow", SCRIPTED, 1), (136, "CameraFollow", TYPE_ALPHA, 1)],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert!(w.interface().camera_followed.is_empty(), "a type without the column");
    assert!(
        list_of(&w, c).iter().all(|e| e.engine.flags().get(3) != Some(&1)),
        "its flag 3 clear"
    );
    apply_kind(&mut w, Some(&FOLLOWED), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface().camera_followed, [c], "a scripted type");
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_ALPHA, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface().camera_followed, [c], "a type with an engine handler");
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let other = drawn(&mut w, "keeper");
    w.interface_mut().camera_followed.push(other);
    hand(&mut w, Some(&FOLLOW_ROWS), c, held(1014, DURATION_PERMANENT, 0, c, 1));
    assert_eq!(w.interface().camera_followed, [other, c], "after those listed");
    hand(&mut w, Some(&FOLLOW_ROWS), c, held(1014, DURATION_PERMANENT, 0, c, 2));
    assert_eq!(
        w.interface().camera_followed,
        [other, c, c],
        "an id followed twice is listed twice"
    );
    hand(&mut w, None, c, held(1014, DURATION_PERMANENT, 0, c, 3));
    assert_eq!(w.interface().camera_followed.len(), 3, "no table: no follow");
}

/// How a case of [`an_effect_with_flag_3_takes_its_holder_off_the_follow_list_at_its_removal`] removes the effect.
type Remove = fn(&mut World, u32);

/// A follow list of a case, from the holder and two other creatures.
type Followed = fn(u32, u32, u32) -> Vec<u32>;

/// When an effect that put its holder on the follow list is removed, kept or ended, the effects holder shall
/// immediately take every copy of the holder off the list, the others kept in order. [`RemoveEffect` 0x007A08E0:
/// flag 3 at 0x007A0928; `ListRemoveValue` 0x00745230 at 0x007EED1C]
#[test]
fn an_effect_with_flag_3_takes_its_holder_off_the_follow_list_at_its_removal() {
    struct Case {
        case: &'static str,
        before: Followed,
        remove: Remove,
        after: Followed,
    }

    let by_id: Remove = |w, c| {
        rule(w, None, |f| {
            crate::game::effects::life::remove_effect(&mut f.game, c, 1);
        });
    };
    let by_script: Remove = |w, c| {
        remove_kind(w, c, TYPE_DAMAGE);
    };
    let kept: Remove = |w, c| {
        rule(w, None, |f| {
            crate::game::effects::suspend::remove_all_effects_keep(&mut f.game, c);
        });
    };
    let any: Remove = |w, c| {
        rule(w, None, |f| {
            crate::game::effects::life::remove_effects_where(&mut f.game, c, |_| true);
        });
    };
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "removed by a script", before: |c, _, _| vec![c], remove: by_script, after: |_, _, _| vec![] },
        Case { case: "every copy goes, the others stay in order", before: |c, a, b| vec![a, c, b, c], remove: by_id, after: |_, a, b| vec![a, b] },
        Case { case: "a list without it is left", before: |_, a, _| vec![a], remove: by_id, after: |_, a, _| vec![a] },
        Case { case: "an empty list is left", before: |_, _, _| vec![], remove: by_id, after: |_, _, _| vec![] },
        Case { case: "removed and kept", before: |c, _, _| vec![c], remove: kept, after: |_, _, _| vec![] },
        Case { case: "removed by a rule's pick", before: |c, _, _| vec![c], remove: any, after: |_, _, _| vec![] },
    ];
    for Case {
        case,
        before,
        remove,
        after,
    } in cases
    {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (a, b) = (
            creature(&mut w, area, 0, Vec3::ZERO),
            creature(&mut w, area, 0, Vec3::ZERO),
        );
        apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        w.effects_mut(c).unwrap()[0].engine.set_flags(vec![0, 0, 0, 1]);
        w.interface_mut().camera_followed = before(c, a, b);
        remove(&mut w, c);
        assert_eq!(w.interface().camera_followed, after(c, a, b), "{case}");
    }
}
