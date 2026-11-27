//! An area effect's update (slot 87, `CCAreaOfEffectObject::Update` 0x007E4AF0) and its end in two steps: the effect's
//! removal (`RemoveAreaOfEffect` 0x007A0520), the destroy event (0x007E4A50) and the removal from its area
//! (`RemoveFromArea` 0x007E5670, `ExitListedCreatures` 0x007E5560).

use super::*;
use crate::game::combat::aoe::{leave_areas_of_effect, update_area_of_effect};
use crate::game::combat::contract_support::Listing::*;
use crate::game::effects::{DURATION_INNATE, DURATION_INSTANT, DURATION_TEMPORARY};
use crate::scripting::commands::names::{DESTROY_OBJECT, ENGINE_APPLY_EFFECT_AT_LOCATION};

/// An owner creature at (4, 0, 0) in an area and a sphere of radius 1 it owns at the origin of that area, its heartbeat
/// done: (world, area, owner, area effect).
fn owned() -> (World, u32, u32, u32) {
    let (mut w, area) = scan_world();
    let owner = creature_at(&mut w, area, 4.0);
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
    a.owner = owner;
    a.heartbeat_pending = false;
    (w, area, owner, aoe)
}

/// One update of `aoe`, `ms` since its last: whether it went on to its effects and commands, and what its script ran.
fn update(w: &mut World, aoe: u32, ms: f32) -> (bool, Vec<String>) {
    let mut on = false;
    let log = with_scripts(w, |f| on = update_area_of_effect(&mut f.game, aoe, ms));
    (on, log)
}

/// When an area effect first updates, the area effect shall immediately run AOE_HEARTBEAT (74) on its script, creator
/// its creator, object 0 itself, int 0 its ability, and never again. [CCAreaOfEffectObject::Update 0x007E4AF0:
/// 0x007E4B63..0x007E4BE5; the constructor 0x007E5F10 at 0x007E5F83]
#[test]
fn an_area_effects_first_update_runs_its_one_heartbeat() {
    let (mut w, _, owner, aoe) = owned();
    let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
    (a.heartbeat_pending, a.creator, a.ability) = (true, owner, ABILITY);
    let mut beats = Vec::new();
    for _ in 0..3 {
        beats.push(update(&mut w, aoe, 16.0).1);
    }
    assert_eq!(
        beats,
        [
            printed(HEARTBEAT, owner, aoe, ABILITY, aoe, WhileUnlisted),
            Vec::new(),
            Vec::new()
        ]
    );
    // A new one has it pending: a sphere at a location beats at its first update, its creator none for the area.
    let (mut w, area) = scan_world();
    let mut e = aoe_effect(SPHERE_ROW);
    apply(&mut w, area, &mut e);
    let aoe = e.script.objects()[0];
    assert_eq!(
        frame(&mut w, 16),
        printed(HEARTBEAT, OBJECT_INVALID, aoe, ABILITY, aoe, WhileUnlisted)
    );
}

/// When a TEMPORARY area effect updates, the area effect shall immediately take the update's milliseconds off its time
/// left or, with no more left, ask its own destroy and go no further that update. [CCAreaOfEffectObject::Update
/// 0x007E4AF0: 0x007E4BFE, 0x007E4C16, 0x007E4C18..0x007E4C3A; ObjectTimer::Update 0x006FA1D0]
#[test]
fn a_temporary_area_effect_counts_its_time_down_then_asks_its_destroy() {
    // (case, duration type, ms left, ms left after, goes on, destroy asked)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Standing {
        StillOn,
        UsedUp,
    }
    use Standing::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum DestroyAsk {
        DestroyAsked,
        NoDestroyAsked,
    }
    use DestroyAsk::*;
    struct Case {
        case: &'static str,
        kind: i32,
        left: u32,
        after: u32,
        on: Standing,
        asked: DestroyAsk,
    }
    const fn row(case: &'static str, kind: i32, left: u32, after: u32, on: Standing, asked: DestroyAsk) -> Case {
        Case {
            case,
            kind,
            left,
            after,
            on,
            asked,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("more left than the update's: counted down", DURATION_TEMPORARY, 100, 70, StillOn, NoDestroyAsked),
        row("as many left: used up", DURATION_TEMPORARY, 30, 30, UsedUp, DestroyAsked),
        row("fewer left: used up", DURATION_TEMPORARY, 10, 10, UsedUp, DestroyAsked),
        row("instant: not counted", DURATION_INSTANT, 10, 10, StillOn, NoDestroyAsked),
        row("innate: not counted", DURATION_INNATE, 10, 10, StillOn, NoDestroyAsked),
        row("type 0: not counted", 0, 10, 10, StillOn, NoDestroyAsked),
        row("a new one's permanent: not counted", AoeData::default().duration_type, 0, 0, StillOn, NoDestroyAsked),
    ];
    for Case {
        case,
        kind,
        left,
        after,
        on: on_is,
        asked: asked_is,
    } in cases
    {
        let on = on_is == StillOn;
        let asked = asked_is == DestroyAsked;
        let (mut w, _, _, aoe) = owned();
        w.now = 5.0;
        let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
        (a.duration_type, a.duration_ms) = (kind, left);
        assert_eq!(update(&mut w, aoe, 30.0).0, on, "{case}");
        assert_eq!(record(&w, aoe).duration_ms, after, "{case}");
        let due = crate::world::destroy::due_at(&w, aoe);
        assert_eq!(
            (w.get(aoe).unwrap().destroy_pending, due),
            (asked, asked.then_some(w.world_ms())),
            "{case}"
        );
    }
}

/// When an area effect whose time is used up first updates, the area effect shall do in this order: stand at its owner
/// where its placing is pending, run its heartbeat, ask its destroy. [CCAreaOfEffectObject::Update 0x007E4AF0:
/// 0x007E4B18, 0x007E4B63, 0x007E4BFE]
#[test]
fn a_used_up_area_effect_is_placed_and_beats_before_it_ends() {
    let (mut w, area) = scan_world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let owner = creature_at(&mut w, area, 4.0);
    let aoe = sphere_at(&mut w, other, 0.0, 1.0);
    let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
    (a.owner, a.linked, a.creator) = (owner, true, owner);
    (a.duration_type, a.duration_ms) = (DURATION_TEMPORARY, 0);
    let (on, log) = update(&mut w, aoe, 16.0);
    assert!(!on);
    assert_eq!(log, printed(HEARTBEAT, owner, aoe, 0, aoe, WhileUnlisted));
    let o = w.get(aoe).unwrap();
    assert_eq!(
        (o.area, o.position, o.destroy_pending),
        (area, xyz(4.0, 0.0, 0.0), true)
    );
}

/// What ends an area effect's effect in [`an_area_effects_effect_removed_asks_its_destroy`].
#[derive(Clone, Copy, Debug)]
enum Ending {
    /// The type-5 remove handler on the effect.
    Handler,
    /// The holder's `RemoveEffect` of the effect.
    RemoveEffect,
    /// `RemoveEffectById` of the effect.
    RemoveEffectById,
    /// The holder destroyed.
    HolderDestroyed,
}

/// Open item 10: when its effect is removed, the area effect shall immediately have no effect id and its destroy asked,
/// so it is gone at the next update, the effect's object 0 left none. [RemoveAreaOfEffect 0x007A0520: 0x007A056C,
/// 0x007A0580, 0x007A058F; EndEffect 0x007A0A90; RemoveEffectById 0x007A1740; the holder's bulk removal 0x007A16F0]
#[test]
fn an_area_effects_effect_removed_asks_its_destroy() {
    for ending in [
        Ending::Handler,
        Ending::RemoveEffect,
        Ending::RemoveEffectById,
        Ending::HolderDestroyed,
    ] {
        let (mut w, area) = scan_world();
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, xyz(10.0, 10.0, 0.0));
        if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
            h.durability.health = 1;
        }
        apply_on(&mut w, plate, plate, SPHERE_ROW, DURATION_TEMPORARY, 30.0);
        let aoe = the_aoe(&w).expect("an area effect made");
        let id = w.get(plate).unwrap().effects[0].id;
        match ending {
            Ending::Handler => {
                let mut e = w.get(plate).unwrap().effects[0].clone();
                crate::game::combat::aoe::remove_area_of_effect(
                    crate::scripting::delivery::functions(&mut w).game.world,
                    &mut e,
                );
                assert_eq!(e.script.objects(), [OBJECT_INVALID], "{ending:?}: object 0 none");
            }
            Ending::RemoveEffect => {
                crate::game::effects::life::remove_effect(
                    &mut crate::scripting::delivery::functions(&mut w).game,
                    plate,
                    id,
                );
            }
            Ending::RemoveEffectById => {
                crate::game::effects::life::remove_effect_by_id(
                    &mut crate::scripting::delivery::functions(&mut w).game,
                    plate,
                    id,
                );
            }
            Ending::HolderDestroyed => {
                w.destroy(plate);
            }
        }
        if let Some(p) = w.get(plate).filter(|_| !matches!(ending, Ending::Handler)) {
            assert!(p.effects.iter().all(|e| e.invalid), "{ending:?}: off its holder");
        }
        assert_eq!(
            w.get(aoe).map(|o| o.aoe.as_ref().unwrap().effect),
            Some(-1),
            "{ending:?}: only asked"
        );
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none(), "{ending:?}: gone at the next update");
    }
}

/// If the removed effect's object 0 names no area effect, then the effects manager shall immediately destroy nothing
/// and set the effect's object 0 to none, giving one with no object its object 0. [RemoveAreaOfEffect 0x007A0520:
/// 0x007A0568, SetObject 0x00A5B950 at 0x007A058F, 0x00A5B9CF]
#[test]
fn an_effects_removal_naming_no_area_effect_destroys_nothing() {
    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.0);
    // (case, object 0)
    for (case, objects) in [
        ("a creature", vec![c]),
        ("no object at all", vec![0xBEEF]),
        ("an area", vec![area]),
        ("none", Vec::new()),
    ] {
        let mut e = aoe_effect(SPHERE_ROW);
        e.script.set_objects(objects);
        crate::game::combat::aoe::remove_area_of_effect(
            crate::scripting::delivery::functions(&mut w).game.world,
            &mut e,
        );
        assert_eq!(e.script.objects(), [OBJECT_INVALID], "{case}");
    }
    frame(&mut w, 16);
    frame(&mut w, 16);
    assert_eq!(
        w.get(c).map(|o| o.kind),
        Some(ObjectType::Creature),
        "nothing destroyed"
    );
    assert!(w.get(area).is_some());
}

/// Open item 10: after an effect kept through a removal of all its holder's effects is applied again, the effects
/// manager shall immediately make a new area effect, the old one gone at the next update. [RemoveEffectKeep 0x007A1710;
/// RemoveAreaOfEffect 0x007A0520 at 0x007A058F; ApplyAreaOfEffect 0x007A0230 at 0x007A0334]
#[test]
fn a_kept_effect_applied_again_makes_a_new_area_effect() {
    let (mut w, area) = scan_world();
    let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::ZERO);
    if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
        h.durability.health = 1;
    }
    apply_on(&mut w, plate, plate, SPHERE_ROW, DURATION_TEMPORARY, 30.0);
    let first = the_aoe(&w).unwrap();
    crate::game::effects::suspend::remove_all_effects_keep(
        &mut crate::scripting::delivery::functions(&mut w).game,
        plate,
    );
    let mut kept = w.get(plate).unwrap().effects[0].clone();
    assert_eq!(kept.script.objects(), [OBJECT_INVALID]);
    frame(&mut w, 16);
    assert!(w.get(first).is_none());
    assert_eq!(apply(&mut w, plate, &mut kept), AreaOfEffectApplied::Made);
    let second = the_aoe(&w).unwrap();
    assert!(second != first && kept.script.objects() == [second]);
}

/// The destroy event's case in [`the_destroy_event_removes_a_standing_effect_before_the_area_effect`].
#[derive(Clone, Copy, Debug)]
enum Destroy {
    /// Its effect on its owner, an object holding it.
    EffectOnOwner,
    /// Its effect id one its owner does not hold.
    OwnerLacksIt,
    /// Its effect id standing, its owner no object there.
    OwnerGone,
    /// No effect id, destroyable.
    NoEffect,
    /// No effect id, not destroyable.
    NotDestroyable,
}

/// When its destroy event comes while its effect id stands, the area effect shall immediately take that effect off its
/// owner and stay; with no effect id it is destroyed where destroyable. [EventHandler 0x007E4A50: 0x007E4A65,
/// 0x007E4A7B, 0x007E4A91, 0x007E4AAA; CCObject::EventHandler 0x00698B41]
#[test]
fn the_destroy_event_removes_a_standing_effect_before_the_area_effect() {
    // (case, the owner's effect after the event, the area effect after the next update)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum OwnersEffect {
        EffectStays,
        EffectRemoved,
    }
    use OwnersEffect::*;
    /// The area effect after the next update: there with its destroy pending or not, or gone.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Next {
        Gone,
        DestroyPending,
        NoDestroyPending,
    }
    use Next::*;
    struct Case {
        case: Destroy,
        valid: OwnersEffect,
        later: Next,
    }
    const fn row(case: Destroy, valid: OwnersEffect, later: Next) -> Case {
        Case { case, valid, later }
    }
    let cases = [
        row(Destroy::EffectOnOwner, EffectRemoved, Gone),
        row(Destroy::OwnerLacksIt, EffectStays, NoDestroyPending),
        row(Destroy::OwnerGone, EffectStays, Gone),
        row(Destroy::NoEffect, EffectStays, Gone),
        row(Destroy::NotDestroyable, EffectStays, DestroyPending),
    ];
    for Case {
        case,
        valid: valid_is,
        later: next,
    } in cases
    {
        let valid = valid_is == EffectStays;
        let later = match next {
            Gone => None,
            DestroyPending => Some(true),
            NoDestroyPending => Some(false),
        };
        let (mut w, area) = scan_world();
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, xyz(10.0, 10.0, 0.0));
        if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
            h.durability.health = 1;
        }
        apply_on(&mut w, plate, plate, SPHERE_ROW, DURATION_TEMPORARY, 30.0);
        let aoe = the_aoe(&w).unwrap();
        let held = w.get(plate).unwrap().effects[0].id;
        let o = w.get_mut(aoe).unwrap();
        let a = o.aoe.as_mut().unwrap();
        match case {
            Destroy::EffectOnOwner => {}
            Destroy::OwnerLacksIt => a.effect = held + 100,
            Destroy::OwnerGone => a.owner = 0x7fff_0000,
            Destroy::NoEffect => a.effect = -1,
            Destroy::NotDestroyable => {
                a.effect = -1;
                o.removal.destroyable = false;
            }
        }
        crate::world::destroy::queue(&mut w, aoe, 0);
        frame(&mut w, 16);
        let valid_now = w.get(plate).unwrap().effects.iter().any(|e| !e.invalid);
        assert_eq!(valid_now, valid, "{case:?}: the owner's effect after the event");
        frame(&mut w, 16);
        let pending = w.get(aoe).map(|o| o.destroy_pending);
        assert_eq!(pending, later, "{case:?}: after the next update");
    }
}

/// How the area effect's area stands at its removal in [`the_removal_runs_exit_for_each_listed_creature_inside`].
#[derive(Clone, Copy, Debug)]
enum AreaId {
    /// Its area, there.
    Found,
    /// An id naming nothing.
    Nothing,
    /// An id naming an object that is no area.
    NoArea,
}

/// When an area effect is removed from its area, the area effect shall immediately run EXIT (9) on its script for each
/// listed creature still inside, and then stand in no area. [RemoveFromArea 0x007E5670: 0x007E567E, 0x007E5742;
/// ExitListedCreatures 0x007E5560; CCObject::Area 0x00695180]
#[test]
fn the_removal_runs_exit_for_each_listed_creature_inside() {
    for area_id in [AreaId::Found, AreaId::Nothing, AreaId::NoArea] {
        // The plate, a creature standing on it and one listed that has walked off with no diff of its own.
        let (mut w, area) = scan_world();
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, xyz(10.0, 10.0, 0.0));
        if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
            h.durability.health = 1;
        }
        let on = creature_at(&mut w, area, 0.0);
        let off = creature_at(&mut w, area, 0.0);
        apply_on(&mut w, plate, plate, PLATE_ROW, DURATION_TEMPORARY, 30.0);
        let aoe = the_aoe(&w).unwrap();
        frame(&mut w, 16);
        for c in [on, off] {
            w.get_mut(c).unwrap().position = xyz(10.5, 10.6, 0.1);
        }
        assert_eq!(frame(&mut w, 16).len(), 12, "{area_id:?}: both entered");
        w.get_mut(off).unwrap().position = xyz(30.0, 0.0, 0.0);
        match area_id {
            AreaId::Found => {}
            AreaId::Nothing => w.put_in_area(aoe, 0x7fff_0001),
            AreaId::NoArea => w.put_in_area(aoe, plate),
        }
        let ran = with_scripts(&mut w, |f| leave_areas_of_effect(&mut f.game, plate));
        let found = matches!(area_id, AreaId::Found);
        let want = if found {
            printed(EXIT, plate, on, 0, aoe, WhileUnlisted)
        } else {
            Vec::new()
        };
        assert_eq!(ran, want, "{area_id:?}");
        assert_eq!(
            (listed(&w, on, aoe), listed(&w, off, aoe)),
            (!found, true),
            "{area_id:?}"
        );
        assert_eq!(w.get(aoe).unwrap().area, OBJECT_INVALID, "{area_id:?}: in no area");
        assert!(
            crossings(&mut w).iter().all(|e| e.1 != EXIT),
            "{area_id:?}: no EXIT queued"
        );
    }
    // Its effect run out: the effect goes first, then the destroy's EXIT at once, the area effect gone.
    let (mut w, area) = scan_world();
    let plate = w.add(ObjectType::Placeable, "pad", "pad", area, xyz(10.0, 10.0, 0.0));
    if let Some(h) = w.get_mut(plate).unwrap().placeable.as_mut() {
        h.durability.health = 1;
    }
    let c = joined_at(&mut w, ObjectType::Creature, area, xyz(9.5, 9.5, 0.0));
    apply_on(&mut w, plate, plate, PLATE_ROW, DURATION_TEMPORARY, 30.0);
    let aoe = the_aoe(&w).unwrap();
    frame(&mut w, 16);
    assert!(is_in_aoe(&mut w, c, aoe));
    let expire = |w: &mut World| with_scripts(w, crate::game::effects::age::expire_effects);
    assert!(expire(&mut w).is_empty(), "the plate's update before the time passes");
    w.now = 31.0;
    assert!(expire(&mut w).is_empty());
    assert!(
        w.get(plate).unwrap().effects.is_empty() && w.get(aoe).is_some(),
        "the effect first"
    );
    assert_eq!(frame(&mut w, 16), printed(EXIT, plate, c, 0, aoe, WhileUnlisted));
    assert!(w.get(aoe).is_none() && regions(&w, c).is_empty());
    assert!(frame(&mut w, 16).is_empty());
}

/// Open item 10: when a script destroys an area effect at a location, the area effect shall at the next update run EXIT
/// at once for each listed creature inside, the effect off its area first. [DestroyObject; EventHandler 0x007E4A50;
/// RemoveAreaOfEffect 0x007A0520; AIMaster::UpdateState 0x0064AE30; RemoveFromArea 0x007E5670]
#[test]
fn a_script_destroying_an_area_effect_ends_its_effect_then_it() {
    let (mut w, area) = scan_world();
    let v = Vec3::new;
    let inside = joined_at(&mut w, ObjectType::Creature, area, v(1.0, 1.0, 1.0));
    let outside = joined_at(&mut w, ObjectType::Creature, area, v(3.0, 1.0, 0.0));
    let dead = joined_at(&mut w, ObjectType::Creature, area, Vec3::ZERO);
    w.set_dead_for_test(dead, true);
    let asleep = joined_at(&mut w, ObjectType::Creature, area, v(0.5, 0.0, 0.0));
    w.get_mut(asleep).unwrap().active = false;
    let l = crate::game::commands::script_commands::keep_location(
        crate::scripting::delivery::functions(&mut w).game.world,
        crate::game::commands::Location {
            area,
            position: Vec3::ZERO,
            facing: 0.0,
            orientation: None,
        },
    );
    let ops = vec![
        Op::Const(I(ABILITY)),
        Op::Const(O(OBJECT_INVALID)),
        Op::Const(Value::Float(0.0)),
        Op::Const(l),
        Op::Const(I(0)),
        Op::Const(Value::Resource(Arc::from("plate"))),
        Op::Const(I(SPHERE_ROW)),
        Op::Action {
            command: EFFECT_AREA_OF_EFFECT,
            args: 3,
        },
        Op::Const(I(crate::game::effects::DURATION_PERMANENT)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_AT_LOCATION,
            args: 6,
        },
        Op::Retn,
    ];
    assert!(run(&mut w, inside, ops).is_empty());
    let aoe = the_aoe(&w).unwrap();
    let a = record(&w, aoe);
    assert_eq!(
        (a.shape, a.radius, a.creator, a.owner, a.ability, a.stationary),
        (b'S', 3.0, OBJECT_INVALID, area, ABILITY, true)
    );
    assert_eq!(w.get(area).unwrap().effects[0].script.objects(), [aoe]);
    let listed_now = |w: &World| [inside, outside, dead, asleep].map(|c| listed(w, c, aoe));
    assert_eq!(
        listed_now(&w),
        [true, false, false, false],
        "only the active living one inside"
    );
    assert_eq!(
        drain(&mut w),
        printed(ENTER, OBJECT_INVALID, inside, ABILITY, aoe, WhileListed)
    );
    assert_eq!(
        frame(&mut w, 16),
        printed(HEARTBEAT, OBJECT_INVALID, aoe, ABILITY, aoe, WhileUnlisted)
    );
    call(&mut w, inside, DESTROY_OBJECT, &[O(aoe), I(0)]);
    assert_eq!(
        frame(&mut w, 16),
        printed(EXIT, OBJECT_INVALID, inside, ABILITY, aoe, WhileUnlisted)
    );
    assert!(w.get(aoe).is_none() && w.get(area).unwrap().effects.iter().all(|e| e.invalid));
    assert_eq!(listed_now(&w), [false; 4]);
}
