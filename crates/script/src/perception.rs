//! Perception (dev/plan.md, workstream 3; S5): what each creature perceives, kept in its
//! perception list (combat.rs's `CreatureData::perceived`), and the events that tell its script,
//! EVENT_TYPE_PERCEPTION_APPEAR and _DISAPPEAR. As the engine's update `0x006B89B0` does it,
//! read in the exe by lib-agent-2 (DAOLib's `dev/COMBAT.md`, "Perception"); what is inferred is
//! marked.

use crate::combat::hostile_to;
use crate::events::{EventData, Queued};
use crate::world::{ObjectType, World};

/// script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`.
pub const APPEAR: i32 = 25;
pub const DISAPPEAR: i32 = 26;

/// A creature's perception range where the host gives it none: ranges.gda's (m2da 134)
/// PrimaryRange for class 9, which 2,266 of 2,486 templates have. The engine's range is that
/// column at the row of the template's PerceptionClass, set when the creature loads and changed by
/// no script (read by lib-agent-2); the host sets `CreatureData::perception_range` from it.
pub const DEFAULT_RANGE: f32 = 30.0;

/// The hero's where the host gives it none: class 12, the player's.
pub const HERO_RANGE: f32 = 35.0;

/// script.ldf's `GM_EXPLORE` and `GM_COMBAT`: the game modes perception runs in (read: not in
/// conversation, cutscenes, menus or loading).
const GM_EXPLORE: i32 = 0;
const GM_COMBAT: i32 = 1;

/// How far one already perceived stays perceived, whatever the perception range, with no line of
/// sight tested (read: `0x006A8D60` with its second argument 1).
pub const KEEP_RANGE: f32 = 60.0;

/// The eyes' height above a creature's position, for the line of sight (read).
pub const EYE_HEIGHT: f32 = 1.8;

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// On the ground alone, x and y: the distance `0x0067A000` measures for staying perceived (its z
/// term multiplied as 0: DAOLib dev/COMBAT.md, corrected by lib-agent-2), so the 60 m is
/// horizontal.
fn ground_distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..2).map(|i| (a[i] - b[i]).powi(2)).sum()
}

fn stealthed(world: &World, id: u32) -> bool {
    world
        .get(id)
        .is_some_and(|o| o.state.get("stealth").copied().unwrap_or(0) != 0)
}

/// Queues a perception event to `perceiver` about `other`, at once (the engine's
/// `AddEventDeltaTime` with no delay). Object 0 is `other`, int 0 whether it is hostile.
///
/// As the engine's, the event has `other` in its target field and is delivered to the perceiver
/// (`World::queue_to`). The creator, the perceiver, is inferred.
fn send(world: &mut World, kind: i32, perceiver: u32, other: u32, ints: Vec<i32>) {
    let mut event = EventData::new(kind);
    event.creator = perceiver;
    event.target = other;
    event.objects = vec![other];
    event.ints = ints;
    let at = world.now;
    world.queue_to(
        perceiver,
        Queued {
            at,
            event,
            script: None,
        },
    );
}

/// An object's group (`GetGroupId`): 0 where none is given.
pub(crate) fn group(world: &World, id: u32) -> i32 {
    world.get(id).and_then(|o| o.state.get("group")).copied().unwrap_or(0)
}

/// Queues `other` on `perceiver`'s pending list, once.
fn put_pending(world: &mut World, perceiver: u32, other: u32) {
    if let Some(c) = world.get_mut(perceiver).map(|o| &mut o.creature)
        && !c.pending.contains(&other)
    {
        c.pending.push(other);
    }
}

/// Two groups' hostility changed (SetGroupHostility, 0x0064C060 and 0x006B8470: DAOLib
/// dev/script_commands/reaction.md): each creature in the controlled creature's area of one
/// group queues those it perceives of the other, to announce them again at its next update.
/// Creatures in other areas are not told.
pub(crate) fn group_hostility_changed(world: &mut World, a: i32, b: i32) {
    let area = world.get(crate::party::controlled(world)).map(|o| o.area);
    let Some(area) = area else { return };
    let mut queued = Vec::new();
    for id in world.ids() {
        let Some(o) = world
            .get(id)
            .filter(|o| o.kind == ObjectType::Creature && o.area == area)
        else {
            continue;
        };
        let other = match group(world, id) {
            g if g == a => b,
            g if g == b => a,
            _ => continue,
        };
        queued.extend(
            o.creature
                .perceived
                .iter()
                .filter(|&&p| group(world, p) == other)
                .map(|&p| (id, p)),
        );
    }
    for (perceiver, other) in queued {
        put_pending(world, perceiver, other);
    }
}

/// A creature's group changed from `old` (SetGroupId, 0x006B8250: reaction.md): it queues each
/// creature it perceives whose groups' hostility to `old` and to the new group differ, and each
/// creature in its area that perceives it and to whose group the two differ queues it. By the
/// groups' matrix alone, overrides not consulted.
pub(crate) fn group_changed(world: &mut World, creature: u32, old: i32) {
    let Some(me) = world.get(creature) else { return };
    let (area, new) = (me.area, group(world, creature));
    let differs = |g: i32| world.hostile(g, old) != world.hostile(g, new);
    let mine: Vec<u32> = me
        .creature
        .perceived
        .iter()
        .copied()
        .filter(|&p| differs(group(world, p)))
        .collect();
    let theirs: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world.get(id).is_some_and(|o| {
                o.kind == ObjectType::Creature
                    && o.area == area
                    && o.creature.perceived.contains(&creature)
                    && differs(group(world, id))
            })
        })
        .collect();
    for p in mine {
        put_pending(world, creature, p);
    }
    for id in theirs {
        put_pending(world, id, creature);
    }
}

/// Puts `other` in `perceiver`'s list, remembering the hostility announced, and raises APPEAR
/// (`0x006B3240`): the list changes before the event is queued, so its handler sees it. Nothing
/// for one already perceived.
pub(crate) fn appear(world: &mut World, perceiver: u32, other: u32) {
    let hostile = hostile_to(world, perceiver, other);
    let stealth = stealthed(world, other);
    let Some(c) = world.get_mut(perceiver).map(|o| &mut o.creature) else {
        return;
    };
    if c.perceived.contains(&other) {
        return;
    }
    c.perceived.push(other);
    c.announced.insert(other, hostile);
    send(
        world,
        APPEAR,
        perceiver,
        other,
        vec![hostile.into(), stealth.into(), 0, 0],
    );
}

/// One perception update for every creature in the world, active and alive, in the order of their
/// ids. The engine updates each in its own `CCCreature::Update`, every frame while the game mode
/// is explore or combat, never in another (read): the host calls this each frame, and it does
/// nothing in another mode.
///
/// `sight` answers whether the first creature sees the second: the level's line of sight, eye to
/// eye ([`EYE_HEIGHT`] above each position) with the rooms connected. It is asked only of hostile
/// newcomers, as the engine asks it. Every newcomer is taken as in view of the perceiver's room
/// (see [`perceive_with`]).
pub fn perceive(world: &mut World, sight: &dyn Fn(&World, u32, u32) -> bool) {
    perceive_with(world, &|_, _, _| true, sight);
}

/// As [`perceive`], with the rooms' part of the engine's area query (0x00685B50, lib-agent-2's
/// reading): `view` answers whether the second creature stands in a room the first's room sees
/// (the first's .rml EnvRoomVisibilityList, and its own room); a perceiver in no room sees no one.
/// It is asked of every newcomer, hostile or not. `sight`, asked of a hostile one only, is then
/// the rest: in another room, the rooms connected through open or unregistered doors (the
/// EnvRoomConnectivityList walk, 0x00687EC0, a door blocking while [`blocks_sight`]), and always
/// the eye-to-eye ray (0x0067C530, z + 1.8, closed doors and collision placeables blocking,
/// creatures not).
pub fn perceive_with(
    world: &mut World,
    view: &dyn Fn(&World, u32, u32) -> bool,
    sight: &dyn Fn(&World, u32, u32) -> bool,
) {
    if ![GM_EXPLORE, GM_COMBAT].contains(&world.interface.game_mode) {
        return;
    }
    // The candidates: every creature active and alive (the engine's area query, by sphere, is
    // narrowed by area and distance in `update`).
    let mut candidates: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .is_some_and(|o| o.kind == ObjectType::Creature && o.active && !world.creature_dead(id))
        })
        .collect();
    candidates.sort_unstable();
    for &id in &candidates {
        update(world, id, &candidates, view, sight);
    }
}

/// Whether a door (a placeable) blocks sight now (0x0074BCC0, lib-agent-2's reading): active, and
/// its state controller's row for its current state has BlockVis. None of the data tables, or a
/// placeable with no controller, blocks nothing.
pub fn blocks_sight(world: &World, data: &dyn crate::game::Data, door: u32) -> bool {
    let Some(o) = world.get(door) else { return false };
    let state = o.state.get(crate::objects::PLACEABLE_STATE).copied().unwrap_or(0);
    o.active && data.placeable_state(o.appearance, state).is_some_and(|r| r[6] != 0)
}

/// One creature's update: hostility changes re-announced, the lost let go, the newcomers taken.
fn update(
    world: &mut World,
    perceiver: u32,
    candidates: &[u32],
    view: &dyn Fn(&World, u32, u32) -> bool,
    sight: &dyn Fn(&World, u32, u32) -> bool,
) {
    let Some(me) = world.get(perceiver) else { return };
    // Nothing for a dead creature (read: slot 0x1D0), nor (inferred) for one inactive, nor for one
    // in no area.
    if world.creature_dead(perceiver) || !me.active || world.get(me.area).is_none() {
        return;
    }
    let (area, at) = (me.area, me.position);
    let range = match me.creature.perception_range {
        r if r > 0.0 => r,
        _ if perceiver == world.hero() => HERO_RANGE,
        _ => DEFAULT_RANGE,
    };
    let perceived = me.creature.perceived.clone();

    // Who is lost (`0x006A8D60`): gone, in another area, dead, inactive, 60 m away or more; or a
    // hostile in stealth (read: a flag, inferred stealth; that it ends only a hostile's perception
    // is inferred, since a stealthed friend is perceived again at once).
    let lost = |o: u32| match world.get(o) {
        None => true,
        Some(x) => {
            x.area != area
                || world.creature_dead(o)
                || !x.active
                || ground_distance_squared(at, x.position) >= KEEP_RANGE * KEEP_RANGE
                || (stealthed(world, o) && hostile_to(world, perceiver, o))
        }
    };
    let (gone, kept): (Vec<u32>, Vec<u32>) = perceived.iter().partition(|&&o| lost(o));

    // (1) The pending list (+0xC28), which SetGroupHostility and SetGroupId fill (group_changed,
    // group_hostility_changed; DAOLib dev/script_commands/reaction.md): each one still perceived
    // is announced again, APPEAR with int 2 = 1, its hostility as it is now. A reaction override
    // (SetReactionOverride, ResetReaction) fills nothing, so it is announced by no event.
    let pending = world
        .get_mut(perceiver)
        .map(|p| std::mem::take(&mut p.creature.pending))
        .unwrap_or_default();
    for o in kept.into_iter().filter(|o| pending.contains(o)) {
        let hostile = hostile_to(world, perceiver, o);
        if let Some(p) = world.get_mut(perceiver) {
            p.creature.announced.insert(o, hostile);
        }
        let stealth = stealthed(world, o);
        send(world, APPEAR, perceiver, o, vec![hostile.into(), stealth.into(), 1, 0]);
    }

    // (2) The lost: out of the list, then DISAPPEAR, int 0 hostile (as last announced for one
    // destroyed).
    for o in gone {
        let announced = world.get_mut(perceiver).and_then(|p| {
            p.creature.perceived.retain(|&x| x != o);
            p.creature.announced.remove(&o)
        });
        let hostile = if world.get(o).is_some() {
            hostile_to(world, perceiver, o)
        } else {
            announced.unwrap_or(false)
        };
        send(world, DISAPPEAR, perceiver, o, vec![hostile.into()]);
    }

    // (3) Newcomers: within the perception range (a sphere), not itself nor already perceived; a
    // hostile one only in sight and not in stealth. The party's own range for the party's leader
    // (+0x1E8, not the controlled creature: DAOLib dev/COMBAT.md, corrected), and the stealth
    // detection, are not done.
    for &o in candidates {
        if o == perceiver || world.get(perceiver).is_some_and(|p| p.creature.perceived.contains(&o)) {
            continue;
        }
        let Some(x) = world.get(o) else { continue };
        if x.area != area || distance_squared(at, x.position) > range * range || !view(world, perceiver, o) {
            continue;
        }
        if hostile_to(world, perceiver, o) && (stealthed(world, o) || !sight(world, perceiver, o)) {
            continue;
        }
        appear(world, perceiver, o);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::combat::tests::call;
    use crate::machine::{Op, Script};
    use crate::value::Value::{self, Int as I, Object as O};

    const SEE: &dyn Fn(&World, u32, u32) -> bool = &|_, _, _| true;
    const BLIND: &dyn Fn(&World, u32, u32) -> bool = &|_, _, _| false;

    /// An area, a perceiver at its origin (group 0) and a creature `at` of `group`.
    fn setup(group: i32, at: [f32; 3]) -> (World, u32, u32, u32) {
        let mut w = World::default();
        // The hero has no area; out of the way.
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let me = w.add(ObjectType::Creature, "me", "me", area, [0.0; 3]);
        let other = w.add(ObjectType::Creature, "o", "o", area, at);
        w.get_mut(other).unwrap().state.insert("group", group);
        (w, area, me, other)
    }

    /// The events due, each as (to, kind, object 0, ints); each one's target field the other.
    fn events(w: &mut World) -> Vec<(u32, i32, u32, Vec<i32>)> {
        std::iter::from_fn(|| w.next_due_to())
            .inspect(|(_, q)| assert_eq!(q.event.target, q.event.objects[0]))
            .map(|(to, q)| (to, q.event.kind, q.event.objects[0], q.event.ints))
            .collect()
    }

    fn perceives(w: &World, a: u32, b: u32) -> bool {
        w.get(a).unwrap().creature.perceived.contains(&b)
    }

    #[test]
    fn appear_in_range_hostile_or_not_once() {
        let (mut w, _, me, foe) = setup(1, [10.0, 0.0, 0.0]);
        perceive(&mut w, SEE);
        // Each sees the other: the foe is hostile both ways.
        assert_eq!(
            events(&mut w),
            [(me, APPEAR, foe, vec![1, 0, 0, 0]), (foe, APPEAR, me, vec![1, 0, 0, 0])]
        );
        assert!(perceives(&w, me, foe));
        // No event twice.
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());

        // A friend needs no line of sight; a hostile does.
        let (mut w, _, me, friend) = setup(0, [5.0, 0.0, 5.0]);
        perceive(&mut w, BLIND);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, friend, vec![0, 0, 0, 0]),
                (friend, APPEAR, me, vec![0, 0, 0, 0])
            ]
        );
        let (mut w, _, me, foe) = setup(1, [5.0, 0.0, 0.0]);
        perceive(&mut w, BLIND);
        assert!(events(&mut w).is_empty());
        assert!(!perceives(&w, me, foe));
    }

    #[test]
    fn range_default_and_own() {
        // 35 m: out of the default 30 m (3D), in a range of 40.
        let (mut w, _, me, foe) = setup(1, [0.0, 28.0, 21.0]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        w.get_mut(me).unwrap().creature.perception_range = 40.0;
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(me, APPEAR, foe, vec![1, 0, 0, 0])]);
        // A range of 10 m loses no one already perceived (kept to 60 m).
        w.get_mut(me).unwrap().creature.perception_range = 10.0;
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
    }

    #[test]
    fn the_hero_sees_35_m_and_only_exploring_or_fighting() {
        let (mut w, area, me, foe) = setup(1, [0.0, 0.0, 0.0]);
        let hero = w.hero();
        w.get_mut(me).unwrap().active = false;
        w.get_mut(foe).unwrap().position = [33.0, 0.0, 0.0];
        w.get_mut(hero).unwrap().area = area;
        // In a conversation (GM_DIALOG, 4): nothing.
        w.interface.game_mode = 4;
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        w.interface.game_mode = GM_COMBAT;
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(hero, APPEAR, foe, vec![1, 0, 0, 0])]);
    }

    #[test]
    fn nothing_is_perceived_while_loading_or_in_a_cutscene_and_all_of_it_after() {
        // An area's load (mode 9) and a cutscene (5) perceive nothing (DAOLib dev/COMBAT.md: the
        // update runs only for GameModeExplore and GameModeCombat), so what the party and a hostile
        // already stand in sight of at the end of an opening cutscene (the Tower of Ishal's ogre,
        // #82) is announced when the game goes back to exploring, as the first sighting.
        let (mut w, _, me, foe) = setup(1, [5.0, 0.0, 0.0]);
        for mode in [9, 5] {
            w.interface.game_mode = mode;
            perceive(&mut w, SEE);
            assert!(events(&mut w).is_empty());
            assert!(!perceives(&w, me, foe));
        }
        w.interface.game_mode = GM_EXPLORE;
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w).len(), 2);
        assert!(perceives(&w, me, foe) && perceives(&w, foe, me));
    }

    #[test]
    fn stealthed_hostile_not_added_friend_is() {
        let (mut w, _, me, foe) = setup(1, [5.0, 0.0, 0.0]);
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(foe, APPEAR, me, vec![1, 0, 0, 0])]);
        assert!(!perceives(&w, me, foe));
        let (mut w, _, me, friend) = setup(0, [5.0, 0.0, 0.0]);
        w.get_mut(friend).unwrap().state.insert("stealth", 1);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, friend, vec![0, 1, 0, 0]),
                (friend, APPEAR, me, vec![0, 0, 0, 0])
            ]
        );
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
    }

    #[test]
    fn disappear_past_60_m_on_death_leaving_and_destroyed() {
        let (mut w, area, me, foe) = setup(1, [10.0, 0.0, 0.0]);
        perceive(&mut w, SEE);
        events(&mut w);
        // Out of the perception range but within 60 m on the ground: still perceived, however
        // far above (the distance is x and y alone).
        w.get_mut(foe).unwrap().position = [59.0, 0.0, 30.0];
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        w.get_mut(foe).unwrap().position = [60.0, 0.0, 0.0];
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [(me, DISAPPEAR, foe, vec![1]), (foe, DISAPPEAR, me, vec![1])]
        );
        assert!(!perceives(&w, me, foe));

        // Dead: lost to the living; the dead perceives nothing more.
        w.get_mut(foe).unwrap().position = [10.0, 0.0, 0.0];
        perceive(&mut w, SEE);
        events(&mut w);
        w.set_dead_for_test(foe, true);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(me, DISAPPEAR, foe, vec![1])]);
        assert!(perceives(&w, foe, me));

        // Another area.
        w.set_dead_for_test(foe, false);
        w.get_mut(foe).unwrap().creature.perceived.clear();
        perceive(&mut w, SEE);
        events(&mut w);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
        w.get_mut(foe).unwrap().area = elsewhere;
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [(me, DISAPPEAR, foe, vec![1]), (foe, DISAPPEAR, me, vec![1])]
        );

        // Destroyed: DISAPPEAR with its id, hostile as last announced.
        w.get_mut(foe).unwrap().area = area;
        perceive(&mut w, SEE);
        events(&mut w);
        w.destroy(foe);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(me, DISAPPEAR, foe, vec![1])]);
        assert!(w.get(me).unwrap().creature.perceived.is_empty());
        assert!(w.get(me).unwrap().creature.announced.is_empty());
    }

    #[test]
    fn hostility_change_reannounced() {
        let (mut w, _, me, other) = setup(0, [5.0, 0.0, 0.0]);
        perceive(&mut w, SEE);
        events(&mut w);
        // SetGroupHostility(0, 2, TRUE) and other to group 2.
        call(&mut w, me, 467, &[I(0), I(2), I(1)]);
        call(&mut w, me, 470, &[O(other), I(2)]);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, other, vec![1, 0, 1, 0]),
                (other, APPEAR, me, vec![1, 0, 1, 0])
            ]
        );
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        // A reaction override tells no one (reaction.md: no notification, no APPEAR).
        call(&mut w, me, 471, &[O(other), I(0)]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        // Setting a hostility it already has, or a group's with itself, changes nothing.
        call(&mut w, me, 467, &[I(0), I(2), I(1)]);
        call(&mut w, me, 467, &[I(2), I(2), I(1)]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        assert_eq!(call(&mut w, me, 466, &[I(2), I(2)]), [I(0)]);
    }

    #[test]
    fn group_hostility_tells_the_controlled_creatures_area_alone() {
        let (mut w, area, me, other) = setup(2, [5.0, 0.0, 0.0]);
        // The hero, whom the player controls, stands in another area (inactive: it perceives
        // no one and no one it).
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = elsewhere;
        w.get_mut(hero).unwrap().active = false;
        perceive(&mut w, SEE);
        events(&mut w);
        // bHostile 2 is not 1: not hostile, and no change from not hostile.
        call(&mut w, me, 467, &[I(0), I(2), I(2)]);
        assert_eq!(call(&mut w, me, 466, &[I(0), I(2)]), [I(0)]);
        // Hostile now, but no one in the controlled creature's area is told.
        call(&mut w, me, 467, &[I(0), I(2), I(1)]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        // In the controlled creature's area, both are told.
        w.get_mut(hero).unwrap().area = area;
        call(&mut w, me, 467, &[I(0), I(2), I(0)]);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, other, vec![0, 0, 1, 0]),
                (other, APPEAR, me, vec![0, 0, 1, 0])
            ]
        );
    }

    #[test]
    fn overrides_either_side_between_groups_alone() {
        let (mut w, _, me, other) = setup(1, [5.0, 0.0, 0.0]);
        let hostile = |w: &World| (hostile_to(w, me, other), hostile_to(w, other, me));
        assert_eq!(hostile(&w), (true, true));
        // Either side's override, of 0, beats the matrix; both ways.
        call(&mut w, me, 471, &[O(me), I(0)]);
        assert_eq!(hostile(&w), (false, false));
        // An override of 1 on either side makes them hostile, of 2 does not.
        call(&mut w, me, 471, &[O(other), I(1)]);
        assert_eq!(hostile(&w), (true, true));
        call(&mut w, me, 471, &[O(other), I(2)]);
        assert_eq!(hostile(&w), (false, false));
        // Within one group the matrix (never hostile) whatever the overrides.
        call(&mut w, me, 470, &[O(other), I(0)]);
        call(&mut w, me, 471, &[O(other), I(1)]);
        assert_eq!(hostile(&w), (false, false));
        // A placeable is hostile to no one.
        let door = w.add(ObjectType::Placeable, "d", "d", w.module(), [0.0; 3]);
        w.get_mut(door).unwrap().state.insert("group", 1);
        assert!(!hostile_to(&w, me, door));
    }

    #[test]
    fn trigger_perception_announces() {
        let (mut w, _, me, foe) = setup(1, [40.0, 0.0, 0.0]);
        // Out of the 20 m range, within TriggerPerception's 60.
        assert_eq!(call(&mut w, me, 166, &[O(me), O(foe)]), [I(1)]);
        assert_eq!(events(&mut w), [(me, APPEAR, foe, vec![1, 0, 0, 0])]);
        assert_eq!(call(&mut w, me, 166, &[O(me), O(foe)]), [I(1)]);
        assert!(events(&mut w).is_empty());
        // Kept to 60 m by the update.
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
    }

    /// Scripts by name, from a table.
    struct Table(std::collections::HashMap<String, Arc<Script>>);

    impl crate::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    #[test]
    fn the_list_is_updated_when_the_event_is_handled() {
        let (mut w, _, me, foe) = setup(1, [10.0, 0.0, 0.0]);
        w.get_mut(me).unwrap().script = "seen".into();
        // seen: prints the event's type and IsPerceiving(OBJECT_SELF, GetEventObject(ev, 0)).
        let seen = Script::assemble(
            "seen",
            vec![
                Op::Const(I(0)),
                Op::Action { command: 108, args: 0 },
                Op::Action { command: 111, args: 1 },
                Op::Action { command: 50, args: 1 },
                Op::Action { command: 2, args: 2 },
                Op::Const(I(0)),
                Op::Const(I(0)),
                Op::Action { command: 108, args: 0 },
                Op::Action { command: 117, args: 2 },
                Op::Const(Value::Object(0)),
                Op::Action { command: 170, args: 2 },
                Op::Action { command: 50, args: 1 },
                Op::Action { command: 2, args: 2 },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("seen".to_owned(), Arc::new(seen))].into_iter().collect());
        perceive(&mut w, SEE);
        let done = crate::events::dispatch(&mut w, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["25", "1"]);
        w.get_mut(foe).unwrap().position = [70.0, 0.0, 0.0];
        perceive(&mut w, SEE);
        let done = crate::events::dispatch(&mut w, &mut scripts, None);
        assert_eq!(done.log, ["26", "0"]);
    }

    #[test]
    fn a_newcomer_out_of_the_rooms_view_is_not_perceived_friend_or_foe() {
        // A friend (group 0) in range but in a room the perceiver's room does not see.
        let (mut w, _, me, friend) = setup(0, [10.0, 0.0, 0.0]);
        perceive_with(&mut w, &|_, _, _| false, SEE);
        assert!(events(&mut w).is_empty());
        assert!(!perceives(&w, me, friend));
        perceive_with(&mut w, &|_, _, _| true, BLIND);
        assert!(perceives(&w, me, friend));
    }

    /// A door's rows as statecnt_door has them: closed (0) blocks, open (2) does not.
    struct Door;

    impl crate::game::Data for Door {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
            Some([0, 0, 0, 0, 0, 0, i32::from(state == 0)])
        }
    }

    #[test]
    fn a_door_blocks_sight_while_closed_and_active() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let door = w.add(ObjectType::Placeable, "door", "door", area, [0.0; 3]);
        assert!(blocks_sight(&w, &Door, door));
        w.get_mut(door)
            .unwrap()
            .state
            .insert(crate::objects::PLACEABLE_STATE, 2);
        assert!(!blocks_sight(&w, &Door, door));
        w.get_mut(door)
            .unwrap()
            .state
            .insert(crate::objects::PLACEABLE_STATE, 0);
        w.get_mut(door).unwrap().active = false;
        assert!(!blocks_sight(&w, &Door, door));
    }
}
