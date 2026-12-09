use super::*;
use crate::conversation::cutscene::CHANGE_VISIBILITY;

/// Fixture: a permanent visual effect, its visual made, listed on `holder`, so a suspension of its effects
/// (`RemoveAllEffects` 0x007A1710) stops that visual at once.
fn hold_made_visual(world: &mut paragon_core::world::World, holder: u32) {
    world
        .effects_mut(holder)
        .unwrap()
        .with_invalid_mut()
        .push(paragon_core::game::effects::EffectData {
            id: 1,
            kind: paragon_core::game::effects::TYPE_VISUAL_EFFECT,
            duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
            visual: paragon_core::game::effects::Visual::Made,
            ..Default::default()
        });
}

/// The holders whose effects `Actor::SetVisible` took off since the last look, in order, taken: each suspension
/// (`RemoveAllEffects` 0x007A1710) stops its holder's made visual at once.
fn taken_off(world: &mut paragon_core::world::World) -> Vec<u32> {
    use paragon_core::game::effects::visuals::{Order, VisualOrder};
    world
        .take_told::<VisualOrder>()
        .into_iter()
        .filter_map(|told| match told {
            VisualOrder::Visual(Order::Stop {
                holder,
                immediate: true,
                ..
            }) => Some(holder),
            _ => None,
        })
        .collect()
}

/// Whether `Actor::SetVisible` ran the creature's effects since the last look, the mark cleared: a resume
/// (`ApplyAllEffects` 0x007A17D0) tells the creature its effects changed (slot 0x34, 0x007A16C5) whatever it lists.
fn run(world: &mut paragon_core::world::World, creature: u32) -> bool {
    std::mem::replace(&mut world.creature_mut(creature).unwrap().timers.effects_dirty, false)
}

/// `Actor::SetVisible` over a game of `world` with no tables, as a test's app has none.
fn set_visible_alone(
    world: &mut paragon_core::world::World,
    actors: &[Actor],
    i: usize,
    acted: &mut Acted,
    visible: bool,
) {
    set_visible(
        &mut paragon_core::scripting::delivery::functions(world).game,
        actors,
        i,
        acted,
        visible,
    );
}

/// `Actor::SetVisible` (0x007D4220): an actor another has as its crust parent only has its model's flag changed
/// (the branch at 0x007D42DC), so a hide leaves its creature's effects running; any other actor's hide takes them
/// off (CALL at 0x007D43D6) inside the call, and its show puts them back (0x007D43BA).
#[test]
fn set_visible_0x007d4220_a_crust_parent_keeps_its_effects() {
    /// Fixture: the ids of the two actors the test chooses.
    const PARENT: u32 = 1;
    /// Fixture: the actor that has `PARENT` as its crust parent.
    const CRUST: u32 = 2;
    let actor = |id: u32, crust_target: Option<u32>| Actor {
        id,
        crust_target,
        ..blank_actor()
    };
    let hide = |actors: &[Actor]| {
        let mut world = paragon_core::world::World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO.core());
        hold_made_visual(&mut world, creature);
        let mut acted = Acted {
            object: Some(creature),
            entity: Some(bevy::prelude::World::new().spawn_empty().id()),
            ..Default::default()
        };
        set_visible_alone(&mut world, actors, 0, &mut acted, false);
        (taken_off(&mut world), creature, acted.out_of_scene)
    };
    let (taken, _, out) = hide(&[actor(PARENT, None), actor(CRUST, Some(PARENT))]);
    assert!(taken.is_empty() && !out, "a crust parent's creature keeps its effects");
    let (taken, creature, out) = hide(&[actor(PARENT, None), actor(CRUST, None)]);
    assert_eq!(taken, [creature]);
    assert!(out);
}

/// Fixture for `Actor::SetVisible` (0x007D4220): a world with one creature holding a made visual, its effects'
/// change mark cleared, and an actor's record mapped to it (when `mapped`) with a model (when `model`), out of the
/// scene as `out`.
fn visible_fixture(mapped: bool, model: bool, out: bool) -> (paragon_core::world::World, u32, Acted) {
    let mut world = paragon_core::world::World::default();
    let creature = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO.core());
    hold_made_visual(&mut world, creature);
    run(&mut world, creature);
    let acted = Acted {
        object: mapped.then_some(creature),
        entity: model.then(|| bevy::prelude::World::new().spawn_empty().id()),
        out_of_scene: out,
        ..Default::default()
    };
    (world, creature, acted)
}

/// Fixture: a cut's actors, the first with id 1, the second with id 2 and `crust_target`.
fn visible_actors(crust_target: Option<u32>) -> Vec<Actor> {
    vec![
        Actor { id: 1, ..blank_actor() },
        Actor {
            id: 2,
            crust_target,
            ..blank_actor()
        },
    ]
}

/// `Actor::SetVisible` (0x007D4220): a crust parent's show takes the first branch too (0x007D42D1 to 0x007D4322):
/// only its model's flag, so a creature out of the scene stays out and its effects are not run.
#[test]
fn set_visible_0x007d4220_a_crust_parents_show_runs_no_effects() {
    let (mut world, creature, mut acted) = visible_fixture(true, true, true);
    set_visible_alone(&mut world, &visible_actors(Some(1)), 0, &mut acted, true);
    assert!(!run(&mut world, creature) && taken_off(&mut world).is_empty());
    assert!(acted.out_of_scene, "the scene's list is not touched");
}

/// `Actor::SetVisible` (0x007D4220): a model already in the scene's list asked to show, or already out of it asked
/// to hide, is left alone (the Contains test at 0x007D4358, the returns at 0x007D4368 and 0x007D4374).
#[test]
fn set_visible_0x007d4220_membership_as_asked_changes_nothing() {
    for (out, visible) in [(false, true), (true, false)] {
        let (mut world, creature, mut acted) = visible_fixture(true, true, out);
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, visible);
        assert!(
            !run(&mut world, creature) && taken_off(&mut world).is_empty(),
            "out {out}, visible {visible}"
        );
        assert_eq!(acted.out_of_scene, out);
    }
}

/// `Actor::SetVisible` (0x007D4220): a mapped creature's model in the scene, hidden, is taken out (slot 8 at
/// 0x007D43CC) and the creature's effects are taken off inside the call (`SetEffectsActive(false)`, CALL at
/// 0x007D43D6).
#[test]
fn set_visible_0x007d4220_a_hide_takes_the_creatures_effects_off() {
    let (mut world, creature, mut acted) = visible_fixture(true, true, false);
    set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, false);
    assert_eq!(taken_off(&mut world), [creature]);
    assert!(acted.out_of_scene);
}

/// `Actor::SetVisible` (0x007D4220): a mapped creature's model out of the scene, shown, is put back (slot 4 at
/// 0x007D43B0) and the creature's effects are run inside the call (`SetEffectsActive(true)`, CALL at 0x007D43BA).
#[test]
fn set_visible_0x007d4220_a_show_runs_the_creatures_effects() {
    let (mut world, creature, mut acted) = visible_fixture(true, true, true);
    set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, true);
    assert!(run(&mut world, creature) && taken_off(&mut world).is_empty());
    assert!(!acted.out_of_scene);
}

/// `Actor::SetVisible` (0x007D4220): once hidden the model is out of the scene's list, so ChangeVisibility's next
/// updates asking the same (0x007D44C0, every live update) take the effects off only once; a show then runs them
/// once.
#[test]
fn set_visible_0x007d4220_a_repeated_ask_is_a_no_op() {
    let (mut world, creature, mut acted) = visible_fixture(true, true, false);
    let actors = visible_actors(None);
    for n in 0..3 {
        set_visible_alone(&mut world, &actors, 0, &mut acted, false);
        let once: &[u32] = if n == 0 { &[creature] } else { &[] };
        assert_eq!(taken_off(&mut world), once, "hide {n}");
        run(&mut world, creature);
    }
    for n in 0..3 {
        set_visible_alone(&mut world, &actors, 0, &mut acted, true);
        assert_eq!(run(&mut world, creature), n == 0, "show {n}");
    }
}

/// `Actor::SetVisible` (0x007D4220) through `CCCreature::SetEffectsActive` (0x006A0F10): the hide takes off the
/// effects of the creature's equipped items too, after the creature's own.
#[test]
fn set_visible_0x007d4220_a_hide_reaches_the_equipped_items() {
    let (mut world, creature, mut acted) = visible_fixture(true, true, false);
    let item = world.add(ObjectType::Item, "i", "i", 0, Vec3::ZERO.core());
    hold_made_visual(&mut world, item);
    world.holdings_mut(creature).unwrap().equipped.insert(3, item);
    set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, false);
    assert_eq!(taken_off(&mut world), [creature, item]);
}

/// `Actor::SetVisible` (0x007D4220): an actor with no creature mapped (`GetMappedCreature` null, 0x007D4385) only
/// has its model added to or taken from the scene (0x007D43EF, 0x007D4401): no effects either way.
#[test]
fn set_visible_0x007d4220_no_creature_runs_no_effects() {
    for visible in [false, true] {
        let (mut world, creature, mut acted) = visible_fixture(false, true, visible);
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, visible);
        assert!(
            !run(&mut world, creature) && taken_off(&mut world).is_empty(),
            "visible {visible}"
        );
    }
}

/// `Actor::SetVisible` (0x007D4220): a placeable's actor has no mapped creature (`GetMappedCreature` 0x007CDD10
/// answers one for a creature alone): its model leaves the scene and comes back with the placeable's own effects
/// untouched.
#[test]
fn set_visible_0x007d4220_a_placeables_actor_runs_no_effects() {
    let mut world = paragon_core::world::World::default();
    let placeable = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO.core());
    hold_made_visual(&mut world, placeable);
    let mut acted = Acted {
        object: Some(placeable),
        entity: Some(bevy::prelude::World::new().spawn_empty().id()),
        ..Default::default()
    };
    set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, false);
    assert!(acted.out_of_scene, "its model taken from the scene");
    assert!(taken_off(&mut world).is_empty(), "no effects taken off");
    set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, true);
    assert!(!acted.out_of_scene, "its model back in the scene");
    assert!(
        world
            .take_told::<paragon_core::game::effects::visuals::VisualOrder>()
            .is_empty(),
        "none run"
    );
}

/// `Actor::SetVisible` (0x007D4220): an actor with no model (`GetModelHandle` null, the leave at 0x007D4234) does
/// nothing.
#[test]
fn set_visible_0x007d4220_no_model_does_nothing() {
    for visible in [false, true] {
        let (mut world, creature, mut acted) = visible_fixture(true, false, visible);
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, visible);
        assert!(
            !run(&mut world, creature) && taken_off(&mut world).is_empty(),
            "visible {visible}"
        );
        assert_eq!(acted.out_of_scene, visible);
    }
}

/// What a cut's release did to an object's effects through `ActionChangeVisibility::Reset` (0x007D44D0): taken off
/// (`SetEffectsActive(false)`), run (`SetEffectsActive(true)`), or neither.
#[derive(Debug, PartialEq)]
enum ResetEffects {
    TakenOff,
    Run,
    Untouched,
}

/// Fixture for `ActionChangeVisibility::Reset` (0x007D44D0), run by each ChangeVisibility action's destructor
/// (0x007DBAE0) as the cut is let go: one actor with `changes` ChangeVisibility actions, mapped to an object of
/// `kind` whose activity `set` shapes, holding a made visual, its model in the scene or out of it as `out`. Answers
/// what the release did to that object's effects.
fn reset_visibility(
    kind: ObjectType,
    set: impl FnOnce(&mut paragon_core::world::state::activity::Activity),
    out: bool,
    changes: usize,
) -> ResetEffects {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let object = world.add(kind, "c", "c", area, Vec3::ZERO.core());
    set(world.activity_mut(object).unwrap());
    hold_made_visual(&mut world, object);
    let creature = kind == ObjectType::Creature;
    if creature {
        run(&mut world, object);
    }
    let change = action_of(CHANGE_VISIBILITY);
    let cut = cut_of(
        0.0,
        vec![Actor {
            id: 1,
            actions: vec![change; changes],
            ..blank_actor()
        }],
    );
    let mut playing = play_line(cut);
    playing.actors[0].entity = Some(ecs.spawn(Transform::default()).id());
    playing.actors[0].object = Some(object);
    playing.actors[0].out_of_scene = out;
    taken_off(&mut world);
    release_now(&mut ecs, playing, &mut world, None);
    let taken: Vec<u32> = taken_off(&mut world).into_iter().filter(|&o| o == object).collect();
    match (taken.len(), creature && run(&mut world, object)) {
        (1, _) => ResetEffects::TakenOff,
        (0, true) => ResetEffects::Run,
        (0, false) => ResetEffects::Untouched,
        (n, _) => panic!("taken off {n} times"),
    }
}

/// `ActionChangeVisibility::Reset` (0x007D44D0): a mapped creature that is active (`IsActive`, CALL at 0x007D44E7)
/// is set visible (pushed to `SetVisible` 0x007D4220 at 0x007D44EC): one a ChangeVisibility hid is put back in the
/// scene and its effects run again.
#[test]
fn reset_0x007d44d0_an_active_creature_is_shown_again() {
    let effects = reset_visibility(ObjectType::Creature, |o| o.active = true, true, 1);
    assert_eq!(effects, ResetEffects::Run);
}

/// `ActionChangeVisibility::Reset` (0x007D44D0): a mapped creature that is not active is set not visible, so its
/// model in the scene is taken out and the creature's effects are taken off.
#[test]
fn reset_0x007d44d0_an_inactive_creature_is_hidden() {
    let effects = reset_visibility(ObjectType::Creature, |o| o.active = false, false, 1);
    assert_eq!(effects, ResetEffects::TakenOff);
}

/// `ActionChangeVisibility::Reset` (0x007D44D0): the value is `IsActive` (0x00699FA0, +0x2C5 set and +0x421 clear),
/// not the active byte alone, so an active creature with a deactivation pending is hidden.
#[test]
fn reset_0x007d44d0_a_deactivation_pending_counts_as_inactive() {
    let effects = reset_visibility(
        ObjectType::Creature,
        |o| {
            o.active = true;
            o.deactivating = true;
        },
        false,
        1,
    );
    assert_eq!(effects, ResetEffects::TakenOff);
}

/// `ActionChangeVisibility::Reset` (0x007D44D0): with no creature mapped (`GetMappedCreature` 0x007CDD10 through
/// `GetCreatureById` 0x005D58C0, which answers none for an object that is no creature) the actor is set visible
/// (`PUSH 0x1` at 0x007D44F7), whatever the object's own activity: an inactive placeable in the scene is not
/// hidden.
#[test]
fn reset_0x007d44d0_no_mapped_creature_is_shown() {
    let effects = reset_visibility(ObjectType::Placeable, |o| o.active = false, false, 1);
    assert_eq!(effects, ResetEffects::Untouched, "shown, as it already was");
}

/// `ActionChangeVisibility::Reset` (0x007D44D0) runs once for each ChangeVisibility action (each one's destructor,
/// 0x007DBAE0), but `SetVisible` (0x007D4220) leaves a model already as asked alone: two actions take the effects
/// off once. An actor with no ChangeVisibility action has no Reset of it.
#[test]
fn reset_0x007d44d0_once_for_each_action_changes_what_one_does() {
    let inactive = |o: &mut paragon_core::world::state::activity::Activity| o.active = false;
    let two = reset_visibility(ObjectType::Creature, inactive, false, 2);
    assert_eq!(two, ResetEffects::TakenOff);
    let none = reset_visibility(ObjectType::Creature, inactive, false, 0);
    assert_eq!(none, ResetEffects::Untouched);
}
