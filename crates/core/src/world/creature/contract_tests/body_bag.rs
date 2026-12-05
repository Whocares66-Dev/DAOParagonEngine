//! The creature's requirements: the corpse's body bag, made, filled, shown and emptied
//! (`CCCreature::ForScript_SpawnBodyBag`, `DecayCorpse`, `MoveLootToBag`, `HandleEmptiedBodyBag`).

use super::*;
use crate::game::combat::decay::decay_corpses;
use crate::game::effects::shimmer::has_marker;
use crate::scripting::commands::names::{GET_CREATURE_BODY_BAG, IS_PLOT, SPAWN_BODY_BAG};

/// The death the execute-effect command has run: a death effect on top with its engine flag 3 set, as it is once DEATH
/// was raised (`SEffectsHolder::HasTopDeathEffect(true)` 0x0079F4A0), so the corpse may decay.
fn executed_death() -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        duration_type: crate::game::effects::DURATION_DEATH,
        engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            flags: vec![0, 0, 0, 1],
            ..crate::game::data_arrays::Lists::default()
        }),
        ..Default::default()
    }
}

/// GetCreatureBodyBag of `c`.
fn bag_of(w: &mut World, c: u32) -> u32 {
    match call(w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] {
        [O(b)] => b,
        ref other => panic!("{other:?}"),
    }
}

/// When a script spawns a creature's body bag, the corpse shall immediately make one, unforced, only for a dead
/// creature with loot (money, or a droppable item), and forced for any creature. [ForScript_SpawnBodyBag 0x006A91E0;
/// HasLootableItems 0x006A90D0; GETCREATUREBODYBAG 0x0065F3D0]
#[test]
fn a_body_bag_is_made_for_a_dead_creature_with_loot_or_forced() {
    #[derive(Clone, Copy)]
    enum Loot {
        Nothing,
        Money,
        Droppable,
    }
    struct Row {
        case: &'static str,
        dead: bool,
        loot: Loot,
        force: i32,
        made: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "alive, with money, unforced", dead: false, loot: Loot::Money, force: 0, made: false },
        Row { case: "dead with nothing, unforced", dead: true, loot: Loot::Nothing, force: 0, made: false },
        Row { case: "dead with nothing, forced", dead: true, loot: Loot::Nothing, force: 1, made: true },
        Row { case: "dead with money", dead: true, loot: Loot::Money, force: 0, made: true },
        Row { case: "dead with a droppable item", dead: true, loot: Loot::Droppable, force: 0, made: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        match row.loot {
            Loot::Nothing => {}
            Loot::Money => money(&mut w, c, 30),
            Loot::Droppable => _ = droppable(&mut w, c, false),
        }
        if row.dead {
            set(&mut w, c, HEALTH, CURRENT, 0.0);
        }
        call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(row.force)]);
        assert_eq!(bag_of(&mut w, c) != OBJECT_INVALID, row.made, "{}", row.case);
    }
}

/// When SpawnBodyBag makes a bag, the corpse shall immediately answer GetCreatureBodyBag a placeable at the creature's
/// place, hidden, plot, interactive and empty, and give the creature its interactive marker. [ForScript_SpawnBodyBag
/// 0x006A91E0: 0x006A92F2, 0x006A933C, 0x006A9343-0x006A934D, 0x006A9353; AddInteractiveEffect 0x0069B900]
#[test]
fn a_new_body_bag_is_a_hidden_plot_interactive_empty_placeable() {
    let (mut w, area) = world();
    let at = Vec3::new(3.0, 4.0, 0.0);
    let c = creature(&mut w, area, 0, at);
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    droppable(&mut w, c, false);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let bag = bag_of(&mut w, c);
    let b = w.get(bag).expect("a bag");
    let b_place = w.place(bag).expect("abag");
    assert_eq!((b.kind, b_place.position), (ObjectType::Placeable, at));
    assert_eq!(
        b.placeable.as_ref().map(|h| h.container.is_body_bag),
        Some(1),
        "hidden: the corpse is drawn"
    );
    assert!(w.standing(bag).expect("a bag").interaction.interactive);
    assert!(w.backpack(bag).is_empty(), "nothing moved in yet");
    assert_eq!(int(&mut w, c, IS_PLOT, &[O(bag)]), 1);
    assert!(has_marker(&w, c), "the creature's marker");
}

/// When a corpse with its bag unlooted has been dead `decay::TOTAL_MS` (60000 ms), the corpse shall within 61 decay
/// updates of 1 s, not by the 58th, be destroyed, its loot in the bag, the bag shown where it lay. [UpdateCorpseDecay
/// 0x006BC670; DecayCorpse 0x006B98E0; MoveLootToBag 0x006B9620; InitBodyBagFromCreature 0x007526F0]
#[test]
fn an_unlooted_corpse_decays_into_its_shown_bag() {
    /// The decay updates of 1 s the corpse is given, and the last by which it is still there (the step runs 1500 ms
    /// before the end).
    const UPDATES: usize = 61;
    const STILL_THERE: usize = 58;
    let (mut w, area) = world();
    let at = Vec3::new(3.0, 4.0, 0.0);
    let c = creature(&mut w, area, 0, at);
    give_effect(&mut w, c, executed_death());
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    let loot = droppable(&mut w, c, false);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let bag = bag_of(&mut w, c);
    let mut gone_at = None;
    let mut f = crate::scripting::delivery::functions(&mut w);
    for update in 1..=UPDATES {
        f.game.world.clock_mut().now += 1.0;
        decay_corpses(&mut f, 1.0);
        f.game.world.destroy_due();
        if gone_at.is_none() && f.game.world.get(c).is_none() {
            gone_at = Some(update);
        }
    }
    assert!(
        gone_at.is_some_and(|at| at > STILL_THERE),
        "destroyed at update {gone_at:?}"
    );
    assert!(w.backpack(bag).contains(&loot), "the loot in the bag");
    let b = w.get(bag).unwrap();
    let b_place = w.place(bag).unwrap();
    assert_eq!(
        b.placeable.as_ref().map(|h| h.container.is_body_bag).unwrap_or(0),
        0,
        "shown"
    );
    assert_eq!((b_place.position.x, b_place.position.y), (at.x, at.y));
}

/// When a corpse's bag is emptied, the corpse shall immediately make the creature no longer interactive and take its
/// marker off, and begin its fade at the next decay update. [HandleEmptiedBodyBag 0x006A93F0; SetDecayDelay
/// 0x0069F360; UpdateCorpseDecay 0x006BC670]
#[test]
fn an_emptied_bag_ends_the_corpses_interaction_and_starts_its_fade() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    give_effect(&mut w, c, executed_death());
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    droppable(&mut w, c, false);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let bag = bag_of(&mut w, c);
    // The body bag template's "nothing may be added" (+0x618), which a bag's emptying asks.
    template_field(&mut w, bag, crate::game::items::loot::CANNOT_ADD, 1);
    let mut f = crate::scripting::delivery::functions(&mut w);
    crate::game::items::loot::fill_body_bag(&mut f.game, bag);
    for item in f.game.world.backpack(bag).to_vec() {
        f.game.world.destroy(item);
    }
    crate::game::items::loot::emptied(&mut f.game, bag);
    let o = f.game.world.get(c).unwrap();
    assert_eq!(
        i32::from(f.game.world.standing(c).unwrap().interaction.interactive),
        0,
        "not interactive"
    );
    assert!(
        crate::test_support::creature_data(o).decay.fade.is_none(),
        "no fade before the next decay update"
    );
    assert!(!has_marker(f.game.world, c), "the marker off");
    decay_corpses(&mut f, 0.1);
    assert!(
        crate::test_support::creature_data(w.get(c).unwrap())
            .decay
            .fade
            .is_some(),
        "fading at the next decay update"
    );
}
