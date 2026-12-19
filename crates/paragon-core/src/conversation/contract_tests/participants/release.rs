//! An object given back by a scene: the participant's release (`ReleaseParticipant` 0x007F0790: the ambient restore,
//! then `ReleaseLookAtByObjectId` 0x007F2D50), and what the release does (`Conversation::ReleaseLookAt` 0x007F2800,
//! with `SendAmbientContinue` 0x007F26F0): the level of detail, the placement, the ambient behaviour or the pause, the
//! movement controller, the timer, the replay.

use super::*;
use crate::ai::ai_slice::run_pass;
use crate::conversation::participants::{let_go, release_effects};
use crate::conversation::scene_objects::{AMBIENT_ENABLED, release_look_at, send_ambient_continue};
use crate::scripting::event_types::ambient_continue::KIND as AMBIENT_CONTINUE;
use crate::world::placement::{Placed, SafeProbe};

/// Fixture: one frame of the world's clock, in milliseconds.
const FRAME_MS: f32 = 16.0;
/// Fixture: the frames a creature is held for.
const HELD_FRAMES: usize = 5;

/// A participant's release as the conversation makes it: listed, bound, its cut's pattern given, then released.
fn release_bound(w: &mut World, watch: &mut Watch, bound: &[(u32, i32)]) -> Vec<(u32, ReleaseShown)> {
    let mut list = Participants::default();
    for &(id, pattern) in bound {
        assert!(list.bind_participant(id));
        list.set_ambient(id, pattern);
    }
    release_effects(w, watch, &list.release_all(false))
}

/// When the conversation releases a creature whose pattern is above 0, it shall immediately, before ReleaseLookAt, set
/// its ambient ENABLED bit, the others kept, and its AMBIENT_ANIM_PATTERN to the pattern. [ReleaseParticipant
/// 0x007F0790: the creature cast at 0x007F07CD, JZ 0x007F07D1; 0x007F07D3..0x007F0833; 0x007F0839]
#[test]
fn a_release_restores_the_ambient_pattern_the_cut_gave() {
    // (case, the class (none for no object), AMBIENT_SYSTEM_STATE before, the record's pattern, the two as
    // ReleaseLookAt finds them)
    type Row = (
        &'static str,
        Option<ObjectType>,
        Option<i32>,
        i32,
        (Option<i32>, Option<i32>),
    );
    let cases: [Row; 7] = [
        (
            "a pattern, no state yet",
            Some(ObjectType::Creature),
            None,
            3,
            (Some(1), Some(3)),
        ),
        (
            "a pattern, other bits kept",
            Some(ObjectType::Creature),
            Some(4),
            2,
            (Some(5), Some(2)),
        ),
        (
            "a pattern, another bit",
            Some(ObjectType::Creature),
            Some(2),
            4,
            (Some(3), Some(4)),
        ),
        (
            "none given (-1)",
            Some(ObjectType::Creature),
            Some(2),
            -1,
            (Some(2), None),
        ),
        (
            "a pattern of 0",
            Some(ObjectType::Creature),
            Some(2),
            0,
            (Some(2), None),
        ),
        ("a placeable", Some(ObjectType::Placeable), None, 3, (None, None)),
        ("no such object", None, None, 3, (None, None)),
    ];
    for (case, kind, state, pattern, seen) in cases {
        let (mut w, o) = world_with(kind.unwrap_or(ObjectType::Creature), "o", Vec3::ZERO);
        let o = if kind.is_some() { o } else { o + 1000 };
        if let Some(s) = state {
            set_ambient_state(&mut w, o, s);
        }
        let mut watch = Watch::default();
        release_bound(&mut w, &mut watch, &[(o, pattern)]);
        assert_eq!(watch.released, [(o, seen.0, seen.1)], "{case}");
    }
}

/// When the conversation releases several participants, the conversation shall immediately release each whole, in this
/// order: its restore, then its ReleaseLookAt, record after record in list order. [ReleaseAllParticipants 0x007F0870:
/// ReleaseParticipant 0x007F0790 at 0x007F0911]
#[test]
fn several_participants_are_released_each_whole_in_list_order() {
    let (mut w, a) = world_with(ObjectType::Creature, "a", Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    let mut watch = Watch::default();
    release_bound(&mut w, &mut watch, &[(b, 3), (a, 2)]);
    assert_eq!(watch.released, [(b, Some(1), Some(3)), (a, Some(1), Some(2))]);
}

/// When a creature is released, the conversation shall immediately drop its cut's worn set, so that it wears its
/// equipped items again and the other weapon set's stay in their set. [ReleaseLookAt 0x007F2800:
/// RebuildAppearanceFromEquipment 0x006C1BF0 at 0x007F2881: ClearSlots 0x00748240, SetSlotFromItem 0x00748DA0,
/// 0x006C1C31, 0x006C1CE8..0x006C1CF1, 0x006C1DB6]
#[test]
fn a_release_drops_the_cuts_worn_set() {
    let (mut w, c) = world_with(ObjectType::Creature, "c", Vec3::ZERO);
    let helmet = w.add(ObjectType::Item, "h", "h", w.module(), Vec3::ZERO);
    let bow = w.add(ObjectType::Item, "b", "b", w.module(), Vec3::ZERO);
    let o = w.holdings_mut(c).unwrap();
    o.equipped.insert(5, helmet);
    o.weapon_sets.insert((1, 0), bow);
    let release = Released {
        id: c,
        froze: false,
        ambient: -1,
    };
    // (case, the worn set the cut left, none for a creature never bound)
    for (case, worn) in [
        ("the head off", Some(0x37)),
        ("the main hand off", Some(0xFE)),
        ("a second release", None),
        ("no saved look", None),
    ] {
        if let Some(worn) = worn {
            w.creature_data_mut(c).cut_worn = Some(worn);
        }
        let before = w.object_records(c).unwrap();
        let_go(&mut w, &release);
        assert_eq!(w.creature_data(c).cut_worn, None, "{case}");
        if worn.is_none() {
            assert_eq!(w.object_records(c).unwrap(), before, "{case}: nothing changes");
        }
        let held = w.holdings(c).unwrap();
        assert_eq!(
            held.equipped.values().copied().collect::<Vec<_>>(),
            [helmet],
            "{case}: worn again"
        );
        assert_eq!(
            held.weapon_sets.get(&(1, 0)),
            Some(&bow),
            "{case}: the other set's stays"
        );
    }
}

/// When a creature is released, ReleaseLookAt shall immediately deliver AMBIENT_CONTINUE (1026) to it if its ambient
/// ENABLED bit is set and it is not in the party pool, else make its pause current. [ReleaseLookAt 0x007F2800: test al,
/// 1 at 0x007F298A; 0x007F29E0..0x007F2A10; SendAmbientContinue 0x007F26F0]
#[test]
fn a_release_hands_an_ambient_creature_back_and_pauses_the_rest() {
    // (case, the hero (a pool member) or a creature outside the party, its ambient state, whether it is paused)
    let cases = [
        ("ambient, outside the party", false, AMBIENT_ENABLED, false),
        ("ambient, in the pool", true, AMBIENT_ENABLED, true),
        ("not ambient", false, 0x02, true),
    ];
    for (case, pooled, state, paused) in cases {
        let (mut w, npc) = world_with(ObjectType::Creature, "npc", Vec3::ZERO);
        let o = if pooled { w.hero() } else { npc };
        set_ambient_state(&mut w, o, state);
        let shown = let_go_of(&mut w, o).unwrap();
        assert_eq!(
            shown,
            ReleaseShown {
                pause: paused,
                replay: None
            },
            "{case}"
        );
        let mut told = Vec::new();
        while let Some((to, q)) = w.next_given_to() {
            told.push((to, q.event.kind));
        }
        let want = if paused {
            Vec::new()
        } else {
            vec![(o, AMBIENT_CONTINUE)]
        };
        assert_eq!(told, want, "{case}");
    }
}

/// When the conversation lets a participant go, the conversation shall immediately make its whole release, its
/// AMBIENT_CONTINUE delivered and its animation handed to the host, before the call returns. [ReleaseParticipant
/// 0x007F0790 -> ReleaseLookAtByObjectId 0x007F2D50 at 0x007F0839 -> ReleaseLookAt 0x007F2800 at 0x007F2D75]
#[test]
fn a_released_participant_is_released_inside_the_call() {
    let (mut w, c) = world_with(ObjectType::Creature, "c", Vec3::ZERO);
    w.creature_data_mut(c).cut_worn = Some(1);
    set_ambient_state(&mut w, c, AMBIENT_ENABLED);
    let shown = release_bound(&mut w, &mut Watch::default(), &[(c, -1)]);
    assert_eq!(shown.len(), 1);
    assert!(!shown[0].1.pause, "handed to its ambient behaviour");
    assert!(
        w.take_raised_now().iter().any(|(_, e)| e.kind == AMBIENT_CONTINUE),
        "delivered inside the release"
    );
    assert_eq!(
        w.told::<crate::conversation::scene_objects::ReleasePlay>().len(),
        1,
        "its animation handed to the host"
    );
    assert_eq!(w.creature_data(c).cut_worn, None);
}

/// When AMBIENT_CONTINUE is sent to a creature, the conversation shall immediately deliver one event 1026 to it, from
/// it, with it as object 0, its handler run before the call returns. [SendAmbientContinue 0x007F26F0: JZ at 0x007F271C,
/// 0x007F2765, 0x007F2773, 0x007F2780, 0x007F2791; AIMaster::DeliverNow 0x0064AD80 at 0x007F27A4]
#[test]
fn ambient_continue_is_delivered_to_the_creature_inside_the_call() {
    use crate::game::commands::{CommandData, SUCCESSFUL, WAIT};
    use crate::scripting::commands::names::{GET_COMMAND_TYPE, GET_CURRENT_COMMAND, INT_TO_STRING, PRINT_STRING};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    /// The creature's script: PrintString(IntToString(GetCommandType(GetCurrentCommand(OBJECT_SELF))), 0).
    struct Handler(Arc<Script>);
    impl crate::scripting::events::Scripts for Handler {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "npc_events").then(|| self.0.clone())
        }
    }
    let action = |command, args| Op::Action { command, args };
    let mut scripts = Handler(Arc::new(Script::assemble(
        "npc_events",
        vec![
            Op::Const(Value::Int(0)),
            Op::SelfObject,
            action(GET_CURRENT_COMMAND, 1),
            action(GET_COMMAND_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ],
    )));

    let mut w = World::default();
    let before = w.queue_len();
    send_ambient_continue(&mut crate::scripting::delivery::functions(&mut w).game, OBJECT_INVALID);
    assert_eq!(w.queue_len(), before, "no creature: no event");

    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    send_ambient_continue(&mut crate::scripting::delivery::functions(&mut w).game, c);
    let (to, q) = w.next_given_to().expect("the event, delivered at once");
    assert_eq!(
        (to, q.event.kind, q.event.creator, q.event.target),
        (c, AMBIENT_CONTINUE, c, c)
    );
    assert_eq!(q.event.data.objects(), [c]);
    assert!(w.next_given_to().is_none(), "one event");

    let area = w.place(w.hero()).unwrap().area;
    let c = w.add(ObjectType::Creature, "d", "", area, Vec3::ZERO);
    w.activity_mut(c).unwrap().active = true;
    // A finished command remains current until the next StepCommands. The ambient handler
    // must see it, and the script following the release must see the null command.
    w.add_command(
        c,
        CommandData {
            kind: WAIT,
            ..Default::default()
        },
    );
    assert!(w.start_next(c, &crate::game::NoTables).is_some());
    w.complete(&crate::game::NoTables, c, SUCCESSFUL);
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.insert_frozen(c);
    w.conversation_state_mut().ending = true;
    w.script_state_mut(c).unwrap().script = "npc_events".into();
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    send_ambient_continue(&mut f.game, c);
    assert_eq!(f.game.printed(), &[WAIT.to_string()]);
    crate::scripting::delivery::deliver_named(
        &mut f.game,
        c,
        crate::scripting::events::EventData::new(1),
        "npc_events",
    )
    .unwrap();
    assert_eq!(
        f.game.printed(),
        &[WAIT.to_string(), CommandData::default().kind.to_string()]
    );
    assert!(!w.has_queued(AMBIENT_CONTINUE), "nothing waits for the dispatcher");
}

/// A world whose pass has run twice, with an active creature of AI level 1 in the hero's area that has then been held
/// (its update returning at its head, 0x006BE51C) for [`HELD_FRAMES`] frames and is held no more.
fn held_creature() -> (World, u32) {
    let mut w = World::default();
    w.slice_mut().set_clock(|| 0);
    let area = w.place(w.hero()).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let o = w.activity_mut(c).unwrap();
    o.active = true;
    o.ai_level.level = 1;
    for _ in 0..2 {
        run_pass(&mut w, FRAME_MS, false, &mut |_, _| {});
    }
    w.insert_frozen(c);
    for _ in 0..HELD_FRAMES {
        run_pass(&mut w, FRAME_MS, false, &mut |_, _| {});
    }
    w.clear_frozen();
    (w, c)
}

/// When AMBIENT_CONTINUE is sent to an active creature no dialogue holds, the conversation shall immediately have it
/// updated with all the time it was held, perceiving only outside a conversation's deletion. [SendAmbientContinue
/// 0x007F26F0: slot 0x15C at 0x007F27B3; CCCreature::Update 0x006BE4B0: 0x006BE4D9, 0x006BE51C, 0x006BE58D;
/// ~Conversation 0x007F0F50: 0x007F0F80]
#[test]
fn ambient_continue_updates_the_creature_with_the_time_it_was_held() {
    type Setup = fn(&mut World, u32);
    let held = FRAME_MS * HELD_FRAMES as f32;
    let cases: [(&str, Setup, bool); 5] = [
        ("active, no participant", |_, _| {}, true),
        (
            "outside the level walk",
            |w, c| w.activity_mut(c).unwrap().ai_level.level = -1,
            true,
        ),
        ("inactive", |w, c| w.activity_mut(c).unwrap().active = false, false),
        (
            "a dialogue's participant",
            |w, c| {
                w.ask_and_take(GameMode::Explore, true);
                w.ask_and_take(GameMode::Dialog, true);
                w.insert_frozen(c);
            },
            false,
        ),
        (
            "its conversation deleted",
            |w, c| {
                w.ask_and_take(GameMode::Explore, true);
                w.ask_and_take(GameMode::Dialog, true);
                w.insert_frozen(c);
                w.conversation_state_mut().ending = true;
            },
            true,
        ),
    ];
    for (case, setup, runs) in cases {
        let (mut w, c) = held_creature();
        setup(&mut w, c);
        w.creature_data_mut(c).timers.approach = crate::game::approach::Approach::new(1.0);
        send_ambient_continue(&mut crate::scripting::delivery::functions(&mut w).game, c);
        let expected = if runs { 1000 - held as i32 } else { 1000 };
        assert_eq!(w.creature_data(c).timers.approach.countdown_ms, expected, "{case}");
    }
    let (mut w, c) = held_creature();
    send_ambient_continue(&mut crate::scripting::delivery::functions(&mut w).game, c);
    run_pass(&mut w, FRAME_MS, false, &mut |_, _| {});
    assert_eq!(
        w.update_ms(c, FRAME_MS),
        FRAME_MS,
        "the pass's next update counts from the call"
    );
}

/// When a released creature has CREATURE_SPAWN_DEAD set, ReleaseLookAt shall immediately replay animation row 1 and let
/// go of its sync pair; without it, it shall replay nothing. [ReleaseLookAt 0x007F2800: ReplayEffectAnimation
/// 0x006964D0 at 0x007F2B22, PUSH 0x1 at 0x00696566; CCCreature::Play 0x006AA7E0: 0x006AA83B]
#[test]
fn a_spawn_dead_creature_is_replayed_and_lets_go_of_its_pair() {
    use crate::animation::sync_align::{ATTACKER_ATTACH_EVENT, HOOK_ID, on_attach_point_event};
    for (case, spawn_dead, replay) in [("spawn-dead", true, Some(1)), ("not spawn-dead", false, None)] {
        let (mut w, npc) = world_with(ObjectType::Creature, "npc", Vec3::ZERO);
        let partner = w.add(ObjectType::Creature, "partner", "partner", w.module(), Vec3::ZERO);
        w.model_state_mut(partner).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
        w.model_state_mut(npc).unwrap().posed.root_node = Some((Vec3::ZERO, crate::math::Quat::IDENTITY));
        w.sync_bind(npc, partner);
        on_attach_point_event(&mut w, npc, ATTACKER_ATTACH_EVENT, "3");
        assert!(w.sync_rate_runs(npc), "fixture: paired");
        if spawn_dead {
            let ints = &mut w.script_state_mut(npc).unwrap().locals.ints;
            ints.insert(crate::game::effects::death::SPAWN_DEAD.into(), -1);
        }
        assert_eq!(let_go_of(&mut w, npc).unwrap().replay, replay, "{case}");
        assert_eq!(w.sync_rate_runs(npc), !spawn_dead, "{case}: the pair");
    }
}

/// A participant with no cut snapshot reapplies its ambient row before an effect replaces it (0x007F2800).
#[test]
fn ambient_release_keeps_the_row_from_before_the_replay() {
    use crate::animation::playing::PlayingRows;
    use crate::conversation::scene_objects::ReleasePlay;
    let (mut w, npc) = world_with(ObjectType::Creature, "npc", Vec3::ZERO);
    let mut rows = PlayingRows::default();
    rows.play(652, None);
    w.insert_part(npc, rows);
    set_ambient_state(&mut w, npc, AMBIENT_ENABLED);
    w.script_state_mut(npc)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::effects::death::SPAWN_DEAD.into(), -1);
    let shown = let_go_of(&mut w, npc).unwrap();
    assert!(!shown.pause);
    assert_eq!(shown.replay, Some(1));
    assert_eq!(w.told::<ReleasePlay>()[0].current, Some(652));
    let rows = w.playing_rows(npc).unwrap();
    assert_eq!((rows.previous(), rows.current(), rows.plays()), (652, 1, 4));
}

/// A host whose ground rises with x (z = x / 2) west of x = 10 and has none from there, and whose `GetSafeLocation`
/// answers `safe` (none: no spot; a spot it finds is on that ground), noting the radius it was asked with; nothing
/// overlaps.
struct Ground {
    safe: Option<Vec3>,
    radius: std::cell::Cell<Option<f32>>,
}

impl Ground {
    fn answering(safe: Option<Vec3>) -> Self {
        Self {
            safe,
            radius: std::cell::Cell::new(None),
        }
    }
}

impl crate::world::game::Data for Ground {
    fn ground_height(&self, _: &World, at: Vec3) -> Option<f32> {
        (at.x < 10.0).then_some(at.x / 2.0)
    }
    fn capsule_overlaps(&self, _: &World, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(false)
    }
    fn controllers_overlap(&self, _: Placed, _: Placed) -> Option<bool> {
        Some(false)
    }
    fn get_safe_location(
        &self,
        _: &World,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        _: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        // CConversation's release asks reachable 1, snap 1, from radius 0; the snap's own search (reachable 0) finds
        // nothing here.
        if !ask.reachable {
            return None;
        }
        assert!(ask.snap && ask.min_radius == 0.0, "{ask:?}");
        self.radius.set(Some(ask.max_radius));
        Some(crate::test_support::found_or_nothing(self.safe))
    }
}

/// Who is released in a placement case.
#[derive(Clone, Copy)]
enum Who {
    /// The hero (a pool member) at that place.
    Pooled(Vec3),
    /// A creature outside the party at that place, in the controlled creature's area, or in none of its own.
    Stranger(Vec3, bool),
}

/// When a creature is released with a controlled creature's area, ReleaseLookAt shall immediately put a pool member at
/// a safe spot within 20.0, and another in an area on the ground under it; then the physics controller made again snaps
/// an active creature in an area to the ground where it stands, the one left where no safe spot was found and the one
/// released with no controlled creature's area among them. [ReleaseLookAt 0x007F2800: 0x007F2893, 0x00AE72FC,
/// 0x007F28E5, 0x007F2907, SetPosition at 0x007F2948, CreatePhysicsController at 0x007F2B00; SnapToGround 0x006A5DE0:
/// 0x006A5E1F, 0x006A5E4C, 0x006A5E5D, 0x006A5E77..0x006A5E9B]
#[test]
fn a_released_creature_is_placed_again() {
    // (case, who, a controlled creature's area, the safe spot, where it stands after, the safe radius asked)
    type Row = (&'static str, Who, bool, Option<Vec3>, Vec3, Option<f32>);

    let at = Vec3::new(4.0, 3.0, 9.0);
    let cases: [Row; 9] = [
        (
            "a pool member, a safe spot",
            Who::Pooled(at),
            true,
            Some(Vec3::new(7.0, 8.0, 3.5)),
            Vec3::new(7.0, 8.0, 3.5),
            Some(20.0),
        ),
        (
            "a pool member, no safe spot: the controller's snap",
            Who::Pooled(at),
            true,
            None,
            Vec3::new(4.0, 3.0, 2.0),
            Some(20.0),
        ),
        (
            "no controlled area: the controller's snap",
            Who::Stranger(at, true),
            false,
            None,
            Vec3::new(4.0, 3.0, 2.0),
            None,
        ),
        ("no area of its own", Who::Stranger(at, false), true, None, at, None),
        (
            "on the ground under it",
            Who::Stranger(at, true),
            true,
            None,
            Vec3::new(4.0, 3.0, 2.0),
            None,
        ),
        (
            "below the ground",
            Who::Stranger(Vec3::new(6.0, -1.0, -5.0), true),
            true,
            None,
            Vec3::new(6.0, -1.0, 3.0),
            None,
        ),
        (
            "no ground met: its own z",
            Who::Stranger(Vec3::new(12.0, 3.0, 9.0), true),
            true,
            None,
            Vec3::new(12.0, 3.0, 9.0),
            None,
        ),
        (
            "far above the ground",
            Who::Stranger(Vec3::new(4.0, 3.0, 500.0), true),
            true,
            None,
            Vec3::new(4.0, 3.0, 2.0),
            None,
        ),
        (
            "far below the ground",
            Who::Stranger(Vec3::new(4.0, 3.0, -500.0), true),
            true,
            None,
            Vec3::new(4.0, 3.0, 2.0),
            None,
        ),
    ];
    for (case, who, controlled_area, safe, after, radius) in cases {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.party_state_mut().selection.put(&[hero]);
        let o = match who {
            Who::Pooled(p) => {
                w.place_mut(hero).unwrap().position = p;
                hero
            }
            Who::Stranger(p, in_area) => {
                let home = if in_area { area } else { w.module() };
                w.add(ObjectType::Creature, "npc", "npc", home, p)
            }
        };
        if !controlled_area {
            w.put_in_area(hero, OBJECT_INVALID);
        }
        let ground = Ground::answering(safe);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = &ground;
        release_look_at(&mut f.game, o, None).unwrap();
        assert_eq!(w.place(o).unwrap().position, after, "{case}");
        assert_eq!(ground.radius.get(), radius, "{case}: the safe search");
    }
}

/// When a scene lets go a creature it held, the creature shall have its physics controller again, and the controller's
/// making shall put an active creature in an area on the ground where it stands, though the release itself placed it
/// nowhere; an inactive one gets none and stays. [ReleaseLookAt 0x007F2800: +0xAA5 set at 0x007F2A9D,
/// CreatePhysicsController at 0x007F2B00; CreatePhysicsController 0x006B1ED0: SnapToGround(1) at 0x006B21C2;
/// BindObjectForScene 0x007F2460: DestroyPhysicsController at 0x007F25EE]
#[test]
fn a_released_creature_has_its_physics_controller_made_again() {
    let at = Vec3::new(4.0, 3.0, 9.0);
    for (case, active, after) in [
        ("active: the controller's snap", true, Vec3::new(4.0, 3.0, 2.0)),
        ("inactive: no controller", false, at),
    ] {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        // No controlled creature's area: the release's own placing is skipped (0x007F2893).
        let hero = w.hero();
        w.put_in_area(hero, OBJECT_INVALID);
        let o = w.add(ObjectType::Creature, "npc", "npc", area, at);
        w.activity_mut(o).unwrap().active = active;
        w.set_movement_enabled(o, false);
        assert!(
            !crate::world::placement::has_controller(&w, &crate::game::NoTables, o),
            "{case}: held"
        );
        let ground = Ground::answering(None);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = &ground;
        release_look_at(&mut f.game, o, None).unwrap();
        assert_eq!(w.place(o).unwrap().position, after, "{case}");
        assert_eq!(
            crate::world::placement::has_controller(&w, &crate::game::NoTables, o),
            active,
            "{case}: let go"
        );
    }
}

/// When an object is released, ReleaseLookAt shall immediately give it back the model levels its bind kept, first; a
/// placeable has nothing to show handed to the host. [ReleaseLookAt 0x007F2800: RestoreLodState 0x006952C0 at
/// 0x007F2839]
#[test]
fn a_release_gives_back_the_kept_levels_first() {
    let (mut w, door) = world_with(ObjectType::Placeable, "door", Vec3::ZERO);
    let m = w.model_state_mut(door).unwrap();
    m.unavailable_levels = 0b1110;
    m.saved_unavailable_levels = 0b0100;
    assert_eq!(let_go_of(&mut w, door), None);
    assert_eq!(w.model_state(door).unwrap().unavailable_levels, 0b0100);
    assert!(w.told::<crate::conversation::scene_objects::ReleasePlay>().is_empty());
}

/// When an object is released, ReleaseLookAt shall immediately set its timer to the world clock, so that its next
/// update is given one frame and not the time it was held. [ReleaseLookAt 0x007F2800: ObjectTimer::Update at 0x007F2B0B
/// (a creature), 0x007F2B50 (a placeable); CCCreature::Update 0x006BE51C]
#[test]
fn a_release_restarts_the_objects_timer() {
    let pass = |w: &mut World| run_pass(w, FRAME_MS, false, &mut |_, _| {});
    // A creature: one released and one let go without the release, after the same hold.
    let mut w = World::default();
    w.slice_mut().set_clock(|| 0);
    let area = w.place(w.hero()).unwrap().area;
    let [released, held]: [u32; 2] = std::array::from_fn(|i| {
        let id = w.add(ObjectType::Creature, &format!("c{i}"), "", area, Vec3::ZERO);
        let o = w.activity_mut(id).unwrap();
        o.active = true;
        o.ai_level.level = 1;
        id
    });
    pass(&mut w);
    pass(&mut w);
    for id in [released, held] {
        w.insert_frozen(id);
    }
    for _ in 0..HELD_FRAMES {
        pass(&mut w);
    }
    w.clear_frozen();
    let_go_of(&mut w, released);
    pass(&mut w);
    assert_eq!(
        w.update_ms(released, FRAME_MS),
        FRAME_MS,
        "a creature: counted from the release"
    );
    assert_eq!(
        w.update_ms(held, FRAME_MS),
        FRAME_MS * (HELD_FRAMES + 1) as f32,
        "the held time handed back"
    );

    // A placeable: its timer read only after the release.
    let mut w = World::default();
    w.slice_mut().set_clock(|| 0);
    let area = w.place(w.hero()).unwrap().area;
    let [released, kept]: [u32; 2] = std::array::from_fn(|i| {
        let id = w.add(ObjectType::Placeable, &format!("p{i}"), "", area, Vec3::ZERO);
        w.activity_mut(id).unwrap().active = true;
        id
    });
    for id in [released, kept] {
        w.insert_frozen(id);
    }
    pass(&mut w);
    for p in [released, kept] {
        assert_eq!(
            w.slice_mut().object_timer_update(p),
            0.0,
            "fixture: a timer not yet set"
        );
    }
    for _ in 0..3 {
        pass(&mut w);
    }
    assert_eq!(let_go_of(&mut w, released), None);
    pass(&mut w);
    assert_eq!(
        w.slice_mut().object_timer_update(released),
        FRAME_MS,
        "a placeable: counted from the release"
    );
    assert_eq!(w.slice_mut().object_timer_update(kept), 4.0 * FRAME_MS);
}
