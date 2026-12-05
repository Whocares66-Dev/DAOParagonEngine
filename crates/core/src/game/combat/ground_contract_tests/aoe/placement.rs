//! The area effect made and placed by its effect's apply (the effects area's type-5 handler, `ApplyAreaOfEffect`
//! 0x007A0230, and the placement, slot 62 `SetLocation` 0x007E60D0).

use super::*;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::scripting::commands::names::{GET_AOE_FLAGS, SET_AOE_FLAGS};

/// When an area-of-effect effect is applied to a holder in an area, the effects manager shall immediately make an area
/// effect at the place and facing the holder gives. [ApplyAreaOfEffect 0x007A0230, 0x007A0296..0x007A0320]
#[test]
fn an_applied_area_effect_stands_where_its_holder_says() {
    // (case, holder an area (else a creature at (4, 5, 0) facing 30), place, facing, stationary)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Holder {
        AtAnArea,
        OnAnObject,
    }
    use Holder::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Carry {
        Stationary,
        CarriedByOwner,
    }
    use Carry::*;
    struct Case {
        case: &'static str,
        at_area: Holder,
        place: Vec3,
        facing: f32,
        stationary: Carry,
    }
    const fn row(case: &'static str, at_area: Holder, place: Vec3, facing: f32, stationary: Carry) -> Case {
        Case {
            case,
            at_area,
            place,
            facing,
            stationary,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("at an area: the effect's place and facing", AtAnArea, xyz(2.0, 3.0, 0.0), 45.0, Stationary),
        row("on an object: its own place and facing", OnAnObject, xyz(4.0, 5.0, 0.0), 30.0, CarriedByOwner),
    ];
    for Case {
        case,
        at_area: at_area_is,
        place,
        facing,
        stationary: stationary_is,
    } in cases
    {
        let at_area = at_area_is == AtAnArea;
        let stationary = stationary_is == Stationary;
        let (mut w, area) = scan_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, xyz(4.0, 5.0, 0.0));
        w.place_mut(c).unwrap().set_facing(30.0);
        let mut e = aoe_effect(SPHERE_ROW);
        e.script.set_vectors(vec![xyz(2.0, 3.0, 0.0), xyz(45.0, 0.0, 0.0)]);
        let holder = if at_area { area } else { c };
        assert_eq!(apply(&mut w, holder, &mut e), AreaOfEffectApplied::Made, "{case}");
        let o = w.get(e.script.objects()[0]).unwrap();
        let at = w.place(e.script.objects()[0]).unwrap();
        assert_eq!((at.area, at.position), (area, place), "{case}");
        assert!((at.facing() - facing).abs() < 1e-3, "{case}: {}", at.facing());
        assert_eq!(o.aoe.as_ref().unwrap().stationary, stationary, "{case}");
        assert_eq!(o.aoe.as_ref().unwrap().owner, holder, "{case}: attached to its holder");
    }
}

/// If the holder is not there or in no area, then the effects manager shall immediately make nothing, refusing the
/// effect where the holder is not there or its scripts are told. [ApplyAreaOfEffect 0x007A0230: 0x007A028E, 0x007A04EC;
/// AddEffect 0x007A1920]
#[test]
fn a_holder_in_no_area_makes_no_area_effect() {
    // (case, holder there, notify, answer, refused)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum HolderIs {
        HolderThere,
        NoHolderThere,
    }
    use HolderIs::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum EffectIs {
        EffectRefused,
        EffectKept,
    }
    use EffectIs::*;
    struct Case {
        case: &'static str,
        there: HolderIs,
        notify: Notify,
        answer: AreaOfEffectApplied,
        refused: EffectIs,
    }
    const fn row(
        case: &'static str,
        there: HolderIs,
        notify: Notify,
        answer: AreaOfEffectApplied,
        refused: EffectIs,
    ) -> Case {
        Case {
            case,
            there,
            notify,
            answer,
            refused,
        }
    }
    use AreaOfEffectApplied::{NoArea, NoHolder};
    #[rustfmt::skip]
    let cases = [
        row("no area, told: refused", HolderThere, Notify::Told, NoArea(Notify::Told), EffectRefused),
        row("no area, quiet: stands", HolderThere, Notify::Quiet, NoArea(Notify::Quiet), EffectKept),
        row("no holder: refused", NoHolderThere, Notify::Told, NoHolder, EffectRefused),
    ];
    for Case {
        case,
        there: there_is,
        notify,
        answer,
        refused: refused_is,
    } in cases
    {
        let there = there_is == HolderThere;
        let refused = refused_is == EffectRefused;
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let holder = if there { c } else { 0xBEEF };
        let mut e = aoe_effect(SPHERE_ROW);
        let got = apply_with(&mut w, &PERSISTENT, holder, &mut e, notify);
        assert_eq!((got, got.refuses()), (answer, refused), "{case}");
        assert!(e.script.objects().is_empty(), "{case}: object 0 untouched");
        assert_eq!(areas_of_effect(&w), 0, "{case}");
        assert!(!e.visual.is_made(), "{case}: no StartEffectVisual");
    }
    // Through the script's apply: the effect is listed on the holder, invalid; one in an area stays valid.
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    apply_on(&mut w, c, c, SPHERE_ROW, crate::game::effects::DURATION_TEMPORARY, 30.0);
    let held = w.effects(c).unwrap();
    assert!(held.len() == 1 && held[0].invalid, "no area: listed invalid");
    let (mut w, area) = scan_world();
    let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::ZERO);
    if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
        h.durability.health = 1;
    }
    apply_on(
        &mut w,
        plate,
        plate,
        SPHERE_ROW,
        crate::game::effects::DURATION_TEMPORARY,
        30.0,
    );
    let held = w.effects(plate).unwrap();
    assert!(held.len() == 1 && !held[0].invalid, "made: valid");
    assert_eq!(areas_of_effect(&w), 1);
}

/// When an area effect is made, the area effect shall immediately take the shape, sizes and tag of its row of table 96:
/// "C" a sphere, "R" a rectangle, any other none. [SetAreaEffectId 0x007E4DA0, SetShape 0x007E4920, the tag setter
/// 0x00696590]
#[test]
fn an_area_effect_is_shaped_and_tagged_by_its_row() {
    // persistent.gda rows, each row's every size cell given whatever its shape: 2 "R" 3 wide and 4 long; 3 "C" of
    // radius 2; 4 "X"; 5 "c"; 6 "r". Each row's Label is "ROW_" and its number.
    const ROWS: Tables = Tables {
        floats: &[
            (TABLE_PERSISTENT, "Width", 2, 3.0),
            (TABLE_PERSISTENT, "Length", 2, 4.0),
            (TABLE_PERSISTENT, "Radius", 2, 2.0),
            (TABLE_PERSISTENT, "Width", 3, 3.0),
            (TABLE_PERSISTENT, "Length", 3, 4.0),
            (TABLE_PERSISTENT, "Radius", 3, 2.0),
            (TABLE_PERSISTENT, "Width", 4, 3.0),
            (TABLE_PERSISTENT, "Length", 4, 4.0),
            (TABLE_PERSISTENT, "Radius", 4, 2.0),
            (TABLE_PERSISTENT, "Width", 5, 3.0),
            (TABLE_PERSISTENT, "Length", 5, 4.0),
            (TABLE_PERSISTENT, "Radius", 5, 2.0),
            (TABLE_PERSISTENT, "Width", 6, 3.0),
            (TABLE_PERSISTENT, "Length", 6, 4.0),
            (TABLE_PERSISTENT, "Radius", 6, 2.0),
        ],
        strings: &[
            (TABLE_PERSISTENT, "Shape", 2, "R"),
            (TABLE_PERSISTENT, "Label", 2, "ROW_2"),
            (TABLE_PERSISTENT, "Shape", 3, "C"),
            (TABLE_PERSISTENT, "Label", 3, "ROW_3"),
            (TABLE_PERSISTENT, "Shape", 4, "X"),
            (TABLE_PERSISTENT, "Label", 4, "ROW_4"),
            (TABLE_PERSISTENT, "Shape", 5, "c"),
            (TABLE_PERSISTENT, "Label", 5, "ROW_5"),
            (TABLE_PERSISTENT, "Shape", 6, "r"),
            (TABLE_PERSISTENT, "Label", 6, "ROW_6"),
        ],
        ..Tables::NONE
    };
    // (case, row, shape, radius, width, length)
    struct Case {
        case: &'static str,
        row: i32,
        shape: u8,
        radius: f32,
        width: f32,
        length: f32,
    }
    const fn row(case: &'static str, row: i32, shape: u8, radius: f32, width: f32, length: f32) -> Case {
        Case {
            case,
            row,
            shape,
            radius,
            width,
            length,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("R: a rectangle, its radius the half diagonal", 2, b'R', 2.5, 3.0, 4.0),
        row("C: a sphere of the row's radius, no width or length", 3, b'S', 2.0, 0.0, 0.0),
        row("another shape: none, no size", 4, 0, 0.0, 0.0, 0.0),
        row("a lower-case c is no shape", 5, 0, 0.0, 0.0, 0.0),
        row("a lower-case r is no shape", 6, 0, 0.0, 0.0, 0.0),
    ];
    for Case {
        case,
        row,
        shape,
        radius,
        width,
        length,
    } in cases
    {
        let (mut w, area) = scan_world();
        let older = w.add(ObjectType::Placeable, &format!("ROW_{row}"), "p", area, Vec3::ZERO);
        let mut e = aoe_effect(row);
        assert_eq!(
            apply_with(&mut w, &ROWS, area, &mut e, Notify::Told),
            AreaOfEffectApplied::Made
        );
        let id = e.script.objects()[0];
        let a = record(&w, id);
        assert_eq!(
            (a.row, a.shape, a.radius, a.width, a.length),
            (row, shape, radius, width, length),
            "{case}"
        );
        assert_eq!(
            w.tagged(&format!("ROW_{row}")),
            [id, older],
            "{case}: tagged, the newest first"
        );
        if shape == 0 {
            assert!(!a.contains(Vec3::ZERO, Vec3::ZERO), "{case}: holds not even its centre");
        }
    }
}

/// When an area effect is made, the area effect shall immediately hold its effect's creator, ability and id, and its
/// string 0 as its event script. [ApplyAreaOfEffect 0x007A0230: 0x007A04BA, 0x007A0409; SetCreatorId 0x007E4720;
/// SetEventScript 0x00651A90]
#[test]
fn an_area_effect_holds_its_effects_creator_ability_id_and_script() {
    let (mut w, area) = scan_world();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    // (case, the effect's creator, the creator held, string 0, the script held)
    struct Case {
        case: &'static str,
        creator: u32,
        held: u32,
        string: &'static str,
        script: &'static str,
    }
    const fn row(case: &'static str, creator: u32, held: u32, string: &'static str, script: &'static str) -> Case {
        Case {
            case,
            creator,
            held,
            string,
            script,
        }
    }
    let cases = [
        row("a creature creator", caster, caster, "plate", "plate"),
        row("an id no object has is kept", 0xBEEF, 0xBEEF, "plate", "plate"),
        row("an area is no object: none", area, OBJECT_INVALID, "plate", "plate"),
        row("an empty string 0 sets no script", caster, caster, "", ""),
    ];
    for Case {
        case,
        creator,
        held,
        string,
        script,
    } in cases
    {
        let mut e = aoe_effect(SPHERE_ROW);
        e.creator = creator;
        e.script.set_strings(vec![string.into()]);
        apply(&mut w, area, &mut e);
        let o = w.get(e.script.objects()[0]).unwrap();
        let a = o.aoe.as_ref().unwrap();
        assert_eq!((a.creator, a.ability, a.effect), (held, ABILITY, EFFECT_ID), "{case}");
        assert_eq!(w.script_state(e.script.objects()[0]).unwrap().script, script, "{case}");
        assert_eq!(e.script.objects().len(), 1, "{case}: object 0 names it");
    }
    // A script's apply: "plate.ncs" kept as "plate".
    let plate = w.add(ObjectType::Placeable, "pad", "pad", area, xyz(30.0, 0.0, 0.0));
    if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
        h.durability.health = 1;
    }
    apply_on(
        &mut w,
        plate,
        plate,
        PLATE_ROW,
        crate::game::effects::DURATION_TEMPORARY,
        30.0,
    );
    let made = w.effects(plate).unwrap()[0].script.objects()[0];
    assert_eq!(w.script_state(made).unwrap().script, "plate");
}

/// When an effect that made its area effect is applied again, the effects manager shall immediately make no other
/// and start the effect's visual again only where the holder is in an area. [ApplyAreaOfEffect 0x007A0230:
/// 0x007A0334, 0x007A033B, StartEffectVisual 0x0079FC10 at 0x007A0348 and 0x007A0396]
#[test]
fn an_effect_makes_its_area_effect_once() {
    // (case, the holder moved out of every area before the second apply, the visual started again)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Leaves {
        LeavesItsArea,
        StaysInItsArea,
    }
    use Leaves::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Restart {
        StartedAgain,
        NotStarted,
    }
    use Restart::*;
    struct Case {
        case: &'static str,
        leaves: Leaves,
        again: Restart,
    }
    const fn row(case: &'static str, leaves: Leaves, again: Restart) -> Case {
        Case { case, leaves, again }
    }
    let cases = [
        row("in its area: started again", StaysInItsArea, StartedAgain),
        row("in no area: not started", LeavesItsArea, NotStarted),
    ];
    for Case {
        case,
        leaves: leaves_is,
        again: again_is,
    } in cases
    {
        let leaves = leaves_is == LeavesItsArea;
        let again = again_is == StartedAgain;
        let (mut w, area) = scan_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut e = aoe_effect(SPHERE_ROW);
        assert_eq!(apply(&mut w, c, &mut e), AreaOfEffectApplied::Made, "{case}");
        assert!(
            e.visual.is_made() && e.shown_row() == Some(VISUAL_ROW),
            "{case}: the first starts it"
        );
        let first = e.script.objects().to_vec();
        if leaves {
            let module = w.module();
            w.put_in_area(c, module);
        }
        e.visual = crate::game::effects::Visual::None;
        assert_eq!(apply(&mut w, c, &mut e), AreaOfEffectApplied::MadeAlready, "{case}");
        assert_eq!((areas_of_effect(&w), e.script.objects()), (1, &first[..]), "{case}");
        assert_eq!(e.visual.is_made(), again, "{case}");
    }
}

/// While an area-of-effect effect still names the area effect it made, the engine shall make no other when the effect is
/// applied again, also where that area effect has since been destroyed; only the effect's removal lets it make one
/// anew. [ApplyAreaOfEffect 0x007A0230: the test of the effect's +0x78 against -1; RemoveAreaOfEffect 0x007A0520]
#[test]
fn an_effect_whose_area_effect_is_gone_makes_no_second_one_until_it_is_removed() {
    let (mut w, area) = scan_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let mut e = aoe_effect(SPHERE_ROW);
    assert_eq!(apply(&mut w, c, &mut e), AreaOfEffectApplied::Made);
    let made = e.script.objects()[0];
    w.destroy(made);
    assert_eq!(areas_of_effect(&w), 0);
    assert_eq!(apply(&mut w, c, &mut e), AreaOfEffectApplied::MadeAlready);
    assert_eq!((areas_of_effect(&w), e.script.objects()[0]), (0, made));
    crate::game::combat::aoe::remove_area_of_effect(&mut w, &mut e);
    assert_eq!(apply(&mut w, c, &mut e), AreaOfEffectApplied::Made);
    assert_eq!(areas_of_effect(&w), 1);
}

/// When an area effect is placed, the area effect shall immediately list each active living creature inside, queuing it
/// ENTER (8) only when the holder's scripts are told. [ApplyAreaOfEffect 0x007A0230: 0x007A0435..0x007A047D;
/// SetLocation 0x007E60D0; ScanCreatures 0x007E5950; RaiseEnterOrExitEvent 0x00698850]
#[test]
fn a_placed_area_effect_lists_those_inside_and_tells_them_when_told() {
    // (case, notify, ENTER queued)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Enter {
        EnterQueued,
        ListedSilently,
    }
    use Enter::*;
    struct Case {
        case: &'static str,
        notify: Notify,
        told: Enter,
    }
    const fn row(case: &'static str, notify: Notify, told: Enter) -> Case {
        Case { case, notify, told }
    }
    let cases = [
        row("told: ENTER queued", Notify::Told, EnterQueued),
        row("quiet: listed in silence", Notify::Quiet, ListedSilently),
    ];
    for Case {
        case,
        notify,
        told: told_is,
    } in cases
    {
        let told = told_is == EnterQueued;
        let (mut w, area) = scan_world();
        let inside = creature_at(&mut w, area, 1.0);
        let outside = creature_at(&mut w, area, 10.0);
        let caster = w.hero();
        let mut e = aoe_effect(SPHERE_ROW);
        e.creator = caster;
        e.script.set_vectors(vec![Vec3::ZERO, Vec3::ZERO]);
        crossings(&mut w);
        assert_eq!(
            apply_with(&mut w, &PERSISTENT, area, &mut e, notify),
            AreaOfEffectApplied::Made
        );
        let aoe = e.script.objects()[0];
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [inside], "{case}");
        assert!(!listed(&w, outside, aoe), "{case}");
        let due = queued_events(&mut w);
        let enters: Vec<_> = due
            .iter()
            .filter(|(_, e)| e.kind == ENTER)
            .map(|(to, e)| {
                (
                    *to,
                    e.creator,
                    e.target,
                    e.data.ints().to_vec(),
                    e.data.objects().to_vec(),
                )
            })
            .collect();
        let want = if told {
            vec![(aoe, caster, inside, vec![ABILITY], vec![aoe])]
        } else {
            Vec::new()
        };
        assert_eq!(enters, want, "{case}");
        assert!(
            !w.script_state(aoe).unwrap().disabled_events.contains(&ENTER),
            "{case}: ENTER on again after the join"
        );
    }
}

/// When a stationary area effect is placed, the area effect shall immediately add one, up to 3, to the placeable
/// counter of each walk-grid cell in its reach whose middle it holds. [SetLocation 0x007E60D0: 0x007E6286..0x007E63B5;
/// RemoveFromArea 0x007E5670: 0x007E56BB..0x007E573D; AddPlaceableCounter 0x00A490B0, RemovePlaceableCounter
/// 0x00A49110]
#[test]
fn a_stationary_area_effect_counts_the_cells_it_holds() {
    use crate::ai::pathfinding::area_effect_marks::AOE_MARK_PAD;
    /// An open walk grid of 20 by 20 cells of 0.5 m: cell (r, c)'s middle is (c * 0.5 + 0.25, r * 0.5 + 0.25, 0).
    fn open_grid(cell: f32) -> WalkGrid {
        let mut g = WalkGrid::test_grid(vec![0; 400], 20);
        g.cell = cell;
        g
    }
    /// The world's grid of `area`, made `g` the first time, read back.
    fn synced(w: &mut World, area: u32, g: &WalkGrid) -> WalkGrid {
        if w.walk_grid(area).is_none() {
            let types = crate::world::objects::walk_patch::test_types::OneType::default();
            w.set_walk_grid(area, g.clone(), Arc::new(types));
        }
        w.walk_grid(area).expect("the area's grid").clone()
    }
    /// A sphere of radius 1 at `at`, stationary or not.
    fn placed(w: &mut World, area: u32, at: Vec3, stationary: bool) -> u32 {
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, at);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            stationary,
            ..AoeData::default()
        });
        aoe
    }
    // The middle of cell (10, 10) of a 0.5 m grid.
    let cell_10 = xyz(5.25, 5.25, 0.0);

    // Cells of 0.5 m: radius 1 holds the 13 cells (dr, dc) with dr² + dc² ≤ 4; on an object none.
    let mut held = Vec::new();
    for dc in -3i32..=3 {
        for dr in -3i32..=3 {
            if dr * dr + dc * dc <= 4 {
                held.push((10 + dr, 10 + dc));
            }
        }
    }
    let (mut w, area) = scan_world();
    let aoe = placed(&mut w, area, cell_10, true);
    let g = synced(&mut w, area, &open_grid(0.5));
    assert_eq!(
        g.area_of_effect_cells(aoe),
        held.as_slice(),
        "column by column, row by row"
    );
    assert_eq!(
        [
            g.placeable_count(10, 12),
            g.placeable_count(11, 12),
            g.placeable_count(10, 13)
        ],
        [1, 0, 0]
    );
    crate::game::combat::aoe::area_of_effect_destroy_event(
        &mut crate::scripting::delivery::functions(&mut w).game,
        aoe,
    );
    let g = synced(&mut w, area, &g);
    assert!(!g.area_of_effect_marked(aoe), "given back at its removal");
    assert_eq!([g.placeable_count(10, 10), g.placeable_count(10, 12)], [0, 0]);

    let (mut w, area) = scan_world();
    let aoe = placed(&mut w, area, cell_10, false);
    let g = synced(&mut w, area, &open_grid(0.5));
    assert!(
        !g.area_of_effect_marked(aoe) && g.placeable_count(10, 10) == 0,
        "on an object: no cell"
    );

    // Cells of 0.1 m: the reach (radius + the pad, truncated, and one more), not the radius, bounds them.
    let (mut w, area) = scan_world();
    let aoe = placed(&mut w, area, xyz(1.25, 1.25, 0.0), true);
    let g = synced(&mut w, area, &open_grid(0.1));
    let reach = (1.0 + AOE_MARK_PAD) as i32 + 1;
    let mut want = Vec::new();
    for c in 10 - reach..=10 + reach {
        for r in 10 - reach..=10 + reach {
            want.push((r, c));
        }
    }
    assert_eq!(g.area_of_effect_cells(aoe), want.as_slice());
    assert!(want.iter().all(|&(r, c)| g.placeable_count(r, c) == 1));
    assert_eq!(
        g.placeable_count(10, 10 + reach + 1),
        0,
        "within the radius, past the reach"
    );

    // Four on one cell count it to 3; their removals take it to 0 and no lower.
    let (mut w, area) = scan_world();
    let ids: Vec<u32> = (0..4).map(|_| placed(&mut w, area, cell_10, true)).collect();
    let g = synced(&mut w, area, &open_grid(0.5));
    assert_eq!(g.placeable_count(10, 10), 3);
    crate::game::combat::aoe::area_of_effect_destroy_event(
        &mut crate::scripting::delivery::functions(&mut w).game,
        ids[0],
    );
    let g = synced(&mut w, area, &g);
    assert_eq!(g.placeable_count(10, 10), 2, "one off the capped 3");
    for &id in &ids[1..] {
        crate::game::combat::aoe::area_of_effect_destroy_event(
            &mut crate::scripting::delivery::functions(&mut w).game,
            id,
        );
    }
    assert_eq!(synced(&mut w, area, &g).placeable_count(10, 10), 0);
}

/// When a script sets an area effect's flags, GetAOEFlags shall immediately answer them; a new area effect's are 0.
/// [SetAOEFlags, GetAOEFlags on +0x4DC; the constructor 0x007E5F10 at 0x007E60AF]
#[test]
fn an_area_effects_flags_are_the_scripts() {
    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.0);
    let mut e = aoe_effect(SPHERE_ROW);
    apply(&mut w, area, &mut e);
    let aoe = e.script.objects()[0];
    assert_eq!(call(&mut w, c, GET_AOE_FLAGS, &[O(aoe)]), [I(0)]);
    call(&mut w, c, SET_AOE_FLAGS, &[O(aoe), I(1)]);
    assert_eq!(call(&mut w, c, GET_AOE_FLAGS, &[O(aoe)]), [I(1)]);
}
