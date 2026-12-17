//! The input's contract (the area's page, part 5), each property asked at the area's boundary: what the gate lets
//! through, what a key sends, what a polled input answers, what the keys are after a start, a remap or a save, and what
//! the explore mode's pointer picks, shows and orders. Each test names its property's number and the exe's addresses.
//! Exact: every property here is an integer, a choice or an order; none is a continuous value.

use super::bindings::{
    ActionKeys, Answer, Bindings, Devices, Event, Mapper, NO_CURSOR_POINT, Pressed, RawInput, Record, Remapping,
    Report, WHEEL_DELTA, held_cursor_point, modifier_change_events,
};
use super::clicks::ClickTimes;
use super::contexts::{ExploreCursor, explore_update_input_context};
use super::modes::{InputModes, Slot};
use super::pick::{Hit, Met, Picked, Verdict, pick};
use super::tables::{Action, Group, NumberedInput, Trigger};
use super::word::{InputWord, Modifiers, mouse};
use crate::gui::GameMode;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// F1 and F2's scancodes (`DIK_F1`, `DIK_F2`).
const F1: u16 = 0x3B;
const F2: u16 = 0x3C;

/// What is held, as a test's devices have it.
struct Held {
    keys: Vec<u16>,
    buttons: Vec<u16>,
}

impl Pressed for Held {
    fn key_down(&self, scancode: u16) -> bool {
        self.keys.contains(&scancode)
    }
    fn button_down(&self, code: u16) -> bool {
        self.buttons.contains(&code)
    }
}

fn devices(held: &Held, modifiers: Modifiers) -> Devices<'_, Held> {
    Devices {
        pressed: held,
        modifiers,
        motion: (0, 0),
        cursor: (320, 200),
    }
}

/// The keys a start with no `KeyBindings.ini` and no keymap rows makes.
fn default_keys() -> ActionKeys {
    ActionKeys::load(Vec::<(String, String)>::new(), None)
}

/// A gate with one group on that lets every text through (`MapInputs`, allow-all, 0x0088E690).
fn open_gate() -> InputModes {
    let mut modes = InputModes::default();
    modes.push(Group::MapInputs);
    modes
}

fn release(word: InputWord) -> Event {
    Event {
        word,
        trigger: Trigger::Release,
    }
}

// Property 1: the gate.

/// Property 1 (`AllowsInput` 0x0088EDE0, `AllowsText` 0x0088F430, `BarsText` 0x0088F220): a text passes exactly when no
/// group on bars it and one allows it, whatever the order the groups went on; with no group on nothing passes.
#[test]
fn the_gate_passes_what_no_group_on_bars_and_one_allows() {
    let gate = |order: [&str; 2]| {
        let mut modes = InputModes::default();
        let allows = modes.create("Allows");
        let bars = modes.create("Bars");
        modes.allow_text(allows, "Text");
        modes.bar_text(bars, "Text");
        assert!(!modes.allows_text("Text"), "no group on");
        modes.push(modes.named(order[0]).unwrap());
        let first = modes.allows_text("Text");
        modes.push(modes.named(order[1]).unwrap());
        (first, modes.allows_text("Text"))
    };
    assert_eq!(gate(["Allows", "Bars"]), (true, false));
    assert_eq!(gate(["Bars", "Allows"]), (false, false));
}

/// Property 1 (`BarsInput` 0x0088EC40, `BarsText` 0x0088F220): a group with its flag set bars every text it does not
/// allow, though another group on allows it.
#[test]
fn a_group_barring_by_default_bars_what_another_allows() {
    let mut modes = InputModes::default();
    let a = modes.create("A");
    let b = modes.create("B");
    modes.allow_text(a, "X");
    modes.allow_text(b, "Y");
    modes.push(a);
    modes.push(b);
    assert!(modes.allows_text("Y"));
    modes.block_game_messages_by_default(a);
    assert!(modes.allows_text("X"));
    assert!(!modes.allows_text("Y"));
}

/// Property 1 (`Activate` 0x00890CA0, `Push` 0x00890D40): a group is in a slot or among the overlays, never both; the
/// second request is dropped.
#[test]
fn a_group_is_in_a_slot_or_the_overlays_never_both() {
    let mut modes = InputModes::default();
    modes.push(Group::Console);
    modes.activate(Slot::Interface, Group::Console);
    assert_eq!(modes.slot(Slot::Interface), None);
    modes.pop(Group::Console);
    modes.activate(Slot::Interface, Group::Console);
    modes.push(Group::Console);
    assert!(!modes.is_pushed(Group::Console));
    assert_eq!(modes.slot(Slot::Interface), Some(Group::Console.into()));
}

// Property 2: a key's messages.

/// Property 2 (`InputMapper::Dispatch` 0x0087D690, `CollectMessages` 0x0087C950): the right button's release sends its
/// exact entries (the primary action, keyed without modifiers) then those keyed whatever is held, in registration
/// order.
#[test]
fn a_keys_messages_are_its_exact_entries_then_its_any_modifier_entries() {
    let mapper = Mapper::build(&default_keys());
    let texts: Vec<_> = mapper
        .collect_messages(release(InputWord::mouse(mouse::RIGHT)), &open_gate())
        .collect();
    assert_eq!(
        texts,
        [
            "PerformPrimaryActionOnTargetUnderCursorMessage",
            "GUICursorRightButtonUpMessage",
            "CancelAbilityTargetingMessage",
            "MoveCharacterToLocationMessage",
        ]
    );
    // With Shift held the exact entries are the secondary action's; the any-modifier ones are the same.
    let shifted: Vec<_> = mapper
        .collect_messages(
            release(InputWord::mouse(mouse::RIGHT).with(Modifiers::SHIFT)),
            &open_gate(),
        )
        .collect();
    assert_eq!(shifted[0], "PerformSecondaryActionOnTargetUnderCursorMessage");
    assert_eq!(&shifted[1..], &texts[1..]);
}

/// Property 2 (0x0087C950): a barred text is dropped, not kept, and the walk goes on to the next; the cursor over bare
/// ground lets the move through and not the primary action.
#[test]
fn a_barred_text_is_dropped_and_the_walk_goes_on() {
    let mapper = Mapper::build(&default_keys());
    let mut modes = InputModes::default();
    modes.activate(Slot::Cursor, Group::CursorOverStaticGeometry);
    let texts: Vec<_> = mapper
        .collect_messages(release(InputWord::mouse(mouse::RIGHT)), &modes)
        .collect();
    assert_eq!(texts, ["MoveCharacterToLocationMessage"]);
}

/// Property 2 (0x0087D690): every event of a frame is gated against the groups as the dispatch began, before any
/// message is handled; a later group change is the next frame's.
#[test]
fn a_frames_events_are_all_gated_before_any_message_is_handled() {
    let mut keys = default_keys();
    let mapper = Mapper::build(&keys);
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    let press = |code| Event {
        word: InputWord::key(code),
        trigger: Trigger::Press,
    };
    let frame = [press(F1), press(F2)];
    let dispatched = mapper.dispatch(&frame, &modes, &mut Remapping::default(), &mut keys);
    assert_eq!(
        dispatched.messages,
        ["SelectPartyMemberIndexMessage 0 0", "SelectPartyMemberIndexMessage 1 0"]
    );
    assert!(!dispatched.remapped);
}

// Property 3: a polled input.

/// Property 3 (`IsDown` 0x00892340, `IsKeyDownWithModifiers` 0x0087E080): a key bound with modifiers is down only while
/// exactly those are held; bound under all eight (`BindWithModifierVariants` 0x00892850) it is down whatever is held.
#[test]
fn a_key_bound_with_modifiers_is_down_only_under_exactly_those() {
    let input = NumberedInput::MoveCharacterForward;
    let mut exact = Bindings::default();
    exact.add_binding(input, InputWord::key(F1).with(Modifiers::SHIFT));
    let held = Held {
        keys: vec![F1],
        buttons: Vec::new(),
    };
    let down = |b: &Bindings, m| b.read(&devices(&held, m), |_| true).down.contains(&input);
    assert!(down(&exact, Modifiers::SHIFT));
    assert!(
        !down(&exact, Modifiers::SHIFT | Modifiers::CTRL),
        "Shift+F1 is not down under Ctrl+Shift+F1"
    );
    let mut any = Bindings::default();
    for word in super::bindings::bind_with_modifier_variants(InputWord::key(F1), true) {
        any.add_binding(input, word);
    }
    assert!(down(&any, Modifiers::SHIFT | Modifiers::CTRL));
    assert!(down(&any, Modifiers::NONE));
}

/// Property 3 (0x00892340, `AxisPair` 0x00892670): an input the gate bars at the moment of asking is not down and its
/// axis pair is 0; the cursor's point is (-1, -1) while the camera holds it or it is outside the window (0x00414970).
#[test]
fn a_barred_input_is_up_and_its_pair_zero() {
    let mut b = Bindings::default();
    b.add_binding_pair(
        NumberedInput::CursorPosition,
        InputWord(0x3000_0000),
        InputWord(0x3000_0001),
    );
    b.add_binding(NumberedInput::MoveCharacterForward, InputWord::key(F1));
    let held = Held {
        keys: vec![F1],
        buttons: Vec::new(),
    };
    let open = b.read(&devices(&held, Modifiers::NONE), |_| true);
    assert!(open.down.contains(&NumberedInput::MoveCharacterForward));
    assert!(open.pairs.contains(&(NumberedInput::CursorPosition, (320, 200))));
    let barred = b.read(&devices(&held, Modifiers::NONE), |_| false);
    assert!(barred.down.is_empty() && barred.pairs.is_empty());
    assert_eq!(held_cursor_point(true, Some((5, 6))), NO_CURSOR_POINT);
    assert_eq!(held_cursor_point(false, None), NO_CURSOR_POINT);
    assert_eq!(held_cursor_point(false, Some((5, 6))), (5, 6));
    assert_eq!(
        devices(&held, Modifiers::NONE).state(InputWord(0x3000_0000)),
        Some(Answer::Int(320))
    );
}

// Property 4: events from the devices.

/// Property 4 (`EmitKeyReleases` 0x0087F210, `EmitKeyPresses` 0x0087F2A0): a change of modifiers releases each held key
/// under the old and then presses it under the new.
#[test]
fn a_change_of_modifiers_releases_under_the_old_and_presses_under_the_new() {
    let held = [InputWord::key(F1), InputWord::key(F2)];
    let events = modifier_change_events(&held, Modifiers::NONE, Modifiers::SHIFT);
    let shifted = |code| InputWord::key(code).with(Modifiers::SHIFT);
    assert_eq!(
        events,
        [
            release(InputWord::key(F1)),
            release(InputWord::key(F2)),
            Event {
                word: shifted(F1),
                trigger: Trigger::Press
            },
            Event {
                word: shifted(F2),
                trigger: Trigger::Press
            },
        ]
    );
}

/// Fixture: the left Shift key's scancode (`DIK_LSHIFT`).
const LEFT_SHIFT: u16 = 0x2A;

/// Fixture: a frame's time in milliseconds, past the double click's reach of a button never pressed.
const FRAME_MS: u32 = 1_000;

/// An event of `word` with the modifiers `held`.
fn event(word: InputWord, held: Modifiers, trigger: Trigger) -> Event {
    Event {
        word: word.with(held),
        trigger,
    }
}

/// Property 4 (`Poll` 0x008804F0: `PollKeyboard` 0x0087FCF0, then `ReadMouse` 0x0087FF40): a frame's events are the
/// keyboard's records in the order they came, a modifier key's record releasing and pressing the held keys where it
/// falls, then the mouse's buttons and wheel in the order they came, whatever order the devices' records came in
/// between them.
#[test]
fn a_frames_keys_are_sent_in_the_order_they_moved_then_the_mouses() {
    let records = [
        Record::Button {
            code: mouse::LEFT,
            down: true,
        },
        Record::Key { code: F1, down: true },
        Record::Key {
            code: LEFT_SHIFT,
            down: true,
        },
        Record::Key { code: F2, down: true },
        Record::Wheel(WHEEL_DELTA),
        Record::Button {
            code: mouse::LEFT,
            down: false,
        },
    ];
    let events = RawInput::default().poll(&records, false, (false, false), FRAME_MS);
    let (key, left) = (InputWord::key, InputWord::mouse(mouse::LEFT));
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    assert_eq!(
        events,
        [
            event(key(F1), none, Trigger::Press),
            event(key(F1), none, Trigger::Release),
            event(key(F1), shift, Trigger::Press),
            event(key(F2), shift, Trigger::Press),
            event(left, shift, Trigger::Press),
            event(InputWord::mouse(mouse::WHEEL_UP), none, Trigger::Scroll),
            event(left, shift, Trigger::Release),
        ]
    );
}

/// Property 4 (`ReadMouse` 0x0087FF40, 0x0087F330, 0x0087F5E0): a button held across a change of modifiers is released
/// under the old and pressed under the new after the keyboard's events, once for the frame.
#[test]
fn a_button_held_across_a_change_of_modifiers_is_pressed_again_after_the_keys() {
    let mut raw = RawInput::default();
    raw.refresh_device_states([F1], [mouse::LEFT]);
    let records = [Record::Key {
        code: LEFT_SHIFT,
        down: true,
    }];
    let events = raw.poll(&records, false, (false, false), FRAME_MS);
    let left = InputWord::mouse(mouse::LEFT);
    assert_eq!(
        events,
        [
            event(InputWord::key(F1), Modifiers::NONE, Trigger::Release),
            event(InputWord::key(F1), Modifiers::SHIFT, Trigger::Press),
            event(left, Modifiers::NONE, Trigger::Release),
            event(left, Modifiers::SHIFT, Trigger::Press),
        ]
    );
}

/// Property 4 (`ReadMouse` 0x0087FF40: 0x0088028F, 0x0088029E, 0x008802B4): a button pressed within 200 ms of its last
/// press is a double click in place of a press, and the next press is a press again; the double click sends its own
/// entries (the left button's: `CenterOnObjectUnderCursorMessage`), not the press's.
#[test]
fn a_quick_second_press_is_a_double_click_with_its_own_messages() {
    let mut clicks = ClickTimes::default();
    let at = 1_000;
    assert_eq!(clicks.press(mouse::LEFT, at), Trigger::Press);
    assert_eq!(clicks.press(mouse::LEFT, at + 150), Trigger::DoubleClick);
    assert_eq!(clicks.press(mouse::LEFT, at + 300), Trigger::Press);
    let mapper = Mapper::build(&default_keys());
    let double = Event {
        word: InputWord::mouse(mouse::LEFT),
        trigger: Trigger::DoubleClick,
    };
    let texts: Vec<_> = mapper.collect_messages(double, &open_gate()).collect();
    assert!(texts.contains(&"CenterOnObjectUnderCursorMessage"));
    assert!(!texts.contains(&"GUICursorLeftButtonDownMessage"));
}

// Property 5: setting a key.

/// Property 5 (`SetKey` 0x00894CC0, `TakeKey` 0x00893BA0, `GroupedInputs::SetKey` 0x00893A40): a key set on an action
/// is taken from the action that held it, whose slot is emptied and named in the report, and every message the action
/// maps follows its key at once.
#[test]
fn a_key_set_on_an_action_is_taken_from_its_holder() {
    let mut keys = default_keys();
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
    let report = keys.set_key(Action::SelectPartyMember2, 0, InputWord::key(F1));
    assert_eq!(report, Some(Report::Cleared(Action::SelectPartyMember1)));
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
    let mapper = Mapper::build(&keys);
    let press = Event {
        word: InputWord::key(F1),
        trigger: Trigger::Press,
    };
    let texts: Vec<_> = mapper.collect_messages(press, &open_gate()).collect();
    assert_eq!(texts, ["SelectPartyMemberIndexMessage 1 0"]);
}

/// Property 5 (`IsKeyValid` 0x00893840, `IsKeyValidForBinding` 0x00891100): a key the action's mappings cannot take (an
/// axis for a numbered input's binding) is refused with nothing changed.
#[test]
fn a_key_the_action_cannot_take_is_refused_with_nothing_changed() {
    let mut keys = default_keys();
    let before = keys.get(Action::RunCharacterForward, 0);
    assert_eq!(
        keys.set_key(Action::RunCharacterForward, 0, InputWord(0x3000_0000)),
        None
    );
    assert_eq!(keys.get(Action::RunCharacterForward, 0), before);
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
}

// Property 6: the remap.

/// Property 6 (`EnableKeyRemappingMessage` 0x008947F0, `HandleRawInput` 0x00894ED0, 0x0087D690): while a key is waited
/// for no key sends a message; the left and right buttons and the system keys are passed over; the first other key
/// becomes the action's, and the remap ends.
#[test]
fn while_remapping_no_key_sends_a_message_and_the_first_good_key_is_taken() {
    let mut keys = default_keys();
    let mapper = Mapper::build(&keys);
    let mut remapping = Remapping::default();
    remapping.enable(Action::SelectPartyMember2, 0);
    let press = |word| Event {
        word,
        trigger: Trigger::Press,
    };
    let refused = [press(InputWord::mouse(mouse::LEFT)), press(InputWord::key(0xDB))];
    let d = mapper.dispatch(&refused, &open_gate(), &mut remapping, &mut keys);
    assert!(d.messages.is_empty() && !d.remapped && remapping.is_on());
    let d = mapper.dispatch(&[press(InputWord::key(F1))], &open_gate(), &mut remapping, &mut keys);
    assert!(d.messages.is_empty());
    assert!(d.remapped && !remapping.is_on());
    assert_eq!(keys.get(Action::SelectPartyMember2, 0), InputWord::key(F1));
}

// Property 7: the keys at a start and in the ini.

/// Property 7 (`ResetKeys` 0x006EA9F0, `SetPerformActionKeys` 0x006E2FD0): with no ini the keys are the code's
/// defaults, the primary action on the right button and the secondary on Shift with it.
#[test]
fn a_start_without_an_ini_has_the_defaults_and_the_perform_keys() {
    let keys = default_keys();
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
    assert_eq!(
        keys.get(Action::PerformPrimaryAction, 0),
        InputWord::mouse(mouse::RIGHT)
    );
    assert_eq!(
        keys.get(Action::PerformSecondaryAction, 0),
        InputWord::mouse(mouse::RIGHT).with(Modifiers::SHIFT)
    );
}

/// Property 7 (`LoadFromConfig` 0x00895580, `SaveToConfig` 0x00895980): an ini's key is taken from any other action and
/// set, `(UNASSIGNED)` reading as none; a save writes exactly the keys the ini lacked and those set since.
#[test]
fn an_ini_is_read_over_the_defaults_and_a_save_writes_what_it_lacked() {
    let ini = "[Key Bindings]\nSelectPartyMember2_0=Keyboard::Button_F1\nSelectPartyMember3_0=(UNASSIGNED)\n";
    let mut keys = ActionKeys::load(Vec::<(String, String)>::new(), Some(ini));
    assert_eq!(keys.get(Action::SelectPartyMember2, 0), InputWord::key(F1));
    assert_eq!(
        keys.get(Action::SelectPartyMember1, 0),
        InputWord::NONE,
        "taken from its holder"
    );
    assert_eq!(keys.get(Action::SelectPartyMember3, 0), InputWord::NONE);
    let saved = keys.save_to_config(ini);
    assert!(
        saved.contains("SelectPartyMember2_1="),
        "a slot the ini lacked is written"
    );
    let value = |label| super::tables::ini_value(&saved, super::tables::INI_SECTION, label).map(str::to_owned);
    assert_eq!(
        value("SelectPartyMember2_0").as_deref(),
        Some("Keyboard::Button_F1"),
        "a slot it had is kept"
    );
    let again = keys.save_to_config(&saved);
    assert_eq!(again, saved, "nothing set since: nothing written");
}

// Property 8: the pick.

fn ground(distance: f32, walkable: bool) -> Hit {
    Hit {
        distance,
        met: Met::Ground {
            walkable,
            at: [distance, 0.0, 0.0],
        },
        selection: false,
    }
}

fn object(distance: f32, id: u32, selection: bool) -> Hit {
    Hit {
        distance,
        met: Met::Object(id),
        selection,
    }
}

/// Property 8 (`PickUnderCursor` 0x0070EAA0): of the ray's hits nearest first, an object met on its exact shape; else
/// the first living creature met on its coarse selection shape, the one picked last keeping the pick among several;
/// else the ground.
#[test]
fn the_pick_takes_an_exact_shape_then_a_selection_shape_then_the_ground() {
    let take = |_| Verdict::Take;
    let alive = |_| true;
    let mut last = None;
    let exact = [object(1.0, 7, true), object(2.0, 8, false), ground(3.0, true)];
    assert_eq!(pick(&exact, true, &mut last, |_| false, take, alive), Picked::Object(8));
    let coarse = [object(1.0, 7, true), object(2.0, 9, true), ground(3.0, true)];
    let mut last = None;
    assert_eq!(
        pick(&coarse, true, &mut last, |_| false, take, alive),
        Picked::Object(7)
    );
    let mut last = Some(9);
    assert_eq!(
        pick(&coarse, true, &mut last, |_| false, take, alive),
        Picked::Object(9)
    );
    let mut last = None;
    let bare = [ground(1.0, true)];
    assert_eq!(
        pick(&bare, true, &mut last, |_| false, take, alive),
        Picked::Ground {
            walkable: true,
            at: [1.0, 0.0, 0.0]
        }
    );
}

/// Property 8 (0x0070EAA0): a never-seen room's ground stops the walk; an object passed over lets the ray on to what is
/// behind, and one whose verdict stops the walk leaves nothing picked, ground included.
#[test]
fn a_hidden_rooms_ground_and_a_blocking_object_stop_the_walk() {
    let alive = |_| true;
    let mut last = None;
    let hidden = [ground(1.0, true), ground(2.0, true)];
    assert_eq!(
        pick(&hidden, true, &mut last, |_| true, |_| Verdict::Take, alive),
        Picked::Nothing
    );
    let behind = [object(1.0, 5, false), ground(2.0, true)];
    let skipped = pick(&behind, true, &mut last, |_| false, |_| Verdict::Skip, alive);
    assert!(matches!(skipped, Picked::Ground { .. }));
    assert_eq!(
        pick(&behind, true, &mut last, |_| false, |_| Verdict::Stop, alive),
        Picked::Nothing
    );
}

/// Property 8 (`GameModeExplore::Update` 0x00712F90, 0x0071302D to 0x007130A6): the pick is made at most 15 times a
/// second, and every frame while aiming.
#[test]
fn the_pick_is_made_at_most_fifteen_times_a_second_and_every_frame_while_aiming() {
    let mut countdown = super::cursor::PickCountdown::default();
    let frame = 1.0 / 60.0;
    let picks = (0..60)
        .filter(|_| countdown.explore_update(frame, false, (10, 10)))
        .count();
    assert!(picks <= 15, "{picks} picks in a second");
    assert!((0..10).all(|_| countdown.explore_update(frame, true, (10, 10))));
}

// Property 9: the cursor's group.

/// A world with a controlled hero, a party member, a hostile and a friend, all living, and a placeable.
fn cast() -> (World, u32, u32, u32, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).map_or(0, |o| o.area);
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    w.party_state_mut().selection.put(&[hero]);
    let at = crate::math::Vec3::ZERO;
    let member = w.add(ObjectType::Creature, "member", "member", area, at);
    crate::game::party::membership::set_follower_state(&mut w, member, 1);
    let friend = w.add(ObjectType::Creature, "friend", "friend", area, at);
    let foe = w.add(ObjectType::Creature, "foe", "foe", area, at);
    let foe_side = &mut w.standing_mut(foe).unwrap().allegiance;
    foe_side.group = 1;
    foe_side.set_reaction_override(1);
    // The cached IsHostile byte (+0x4E8) the click's kind and `ValidTarget` read, as the group's refresh writes it.
    w.creature_data_mut(foe).hostility.is_hostile = true;
    for living in [hero, member, friend, foe] {
        crate::test_support::set_health(&mut w, living, 10.0);
    }
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, at);
    (w, hero, member, friend, foe, placeable)
}

/// Property 9 (`UpdateInputContext` 0x00710120): the first that applies of look mode, drag select, over the interface,
/// the aim's valid or invalid target, bare ground or nothing, a party member, a usable object, a hostile or a friendly
/// creature.
#[test]
fn the_cursors_group_is_the_first_that_applies() {
    let (w, _, member, friend, foe, placeable) = cast();
    let group = |c: ExploreCursor| explore_update_input_context(&w, &c).group;
    let over = |id| ExploreCursor {
        object: Some(id),
        ..Default::default()
    };
    let all = ExploreCursor {
        look: true,
        dragging: true,
        over_gui: true,
        object: Some(foe),
        aim: Some((true, 0)),
        walkable_ground: true,
    };
    assert_eq!(group(all), Group::CursorLookMode);
    assert_eq!(group(ExploreCursor { look: false, ..all }), Group::DragSelectMode);
    let gui = ExploreCursor {
        over_gui: true,
        ..Default::default()
    };
    assert_eq!(group(gui), Group::CursorOverGUI);
    assert_eq!(
        group(ExploreCursor {
            aim: Some((true, 0)),
            ..Default::default()
        }),
        Group::TargetingModeOverValidTarget
    );
    assert_eq!(
        group(ExploreCursor {
            aim: Some((false, 0)),
            ..Default::default()
        }),
        Group::TargetingModeOverInvalidTarget
    );
    assert_eq!(
        group(ExploreCursor {
            walkable_ground: true,
            ..Default::default()
        }),
        Group::CursorOverStaticGeometry
    );
    assert_eq!(group(ExploreCursor::default()), Group::CursorOverNull);
    assert_eq!(group(over(member)), Group::CursorOverPartyMember);
    assert_eq!(group(over(placeable)), Group::CursorOverUsableObject);
    assert_eq!(group(over(foe)), Group::CursorOverHostileNPC);
    assert_eq!(group(over(friend)), Group::CursorOverFriendlyNPC);
}

/// Property 9 (`GameMode::UpdateInputContext` 0x00694730): in every other mode the cursor's slot is only given or
/// relieved of `CursorOverGUI`, so the group the explore mode left stays on.
#[test]
fn outside_explore_the_cursors_slot_keeps_what_explore_left() {
    let mut w = World::default();
    w.update_cursor_input_context(&ExploreCursor {
        walkable_ground: true,
        ..Default::default()
    });
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
    let over_gui = |over_gui| ExploreCursor {
        over_gui,
        ..Default::default()
    };
    w.update_cursor_input_context(&over_gui(true));
    assert_eq!(w.input().modes.slot(Slot::Cursor), Some(Group::CursorOverGUI.into()));
    w.update_cursor_input_context(&over_gui(false));
    assert_eq!(w.input().modes.slot(Slot::Cursor), None);
    let mut w = World::default();
    w.update_cursor_input_context(&ExploreCursor {
        walkable_ground: true,
        ..Default::default()
    });
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
    w.update_cursor_input_context(&over_gui(false));
    assert_eq!(
        w.input().modes.slot(Slot::Cursor),
        Some(Group::CursorOverStaticGeometry.into())
    );
}

// Property 10: what a click orders.

/// The host's answer to "has this creature a conversation".
struct Talkers(Vec<u32>);

impl crate::gui::explore_actions::ActionHost for Talkers {
    fn data(&self) -> &dyn crate::world::game::Data {
        &crate::game::NO_TABLES
    }
    fn has_conversation(&self, creature: u32) -> bool {
        self.0.contains(&creature)
    }
}

/// Property 10 (`GetPrimaryActionKind` 0x0070CAD0): a hostile creature is attacked, a creature with a conversation
/// talked to, a party member talked to outside combat, the controlled creature and anything else left alone.
#[test]
fn the_primary_action_attacks_a_hostile_and_talks_to_a_conversation() {
    use crate::gui::explore_actions::{KIND_ATTACK, KIND_NONE, KIND_TALK, get_primary_action_kind};
    let (w, hero, member, friend, foe, _) = cast();
    let host = Talkers(vec![friend]);
    assert_eq!(get_primary_action_kind(&w, &host, foe), KIND_ATTACK);
    assert_eq!(get_primary_action_kind(&w, &host, friend), KIND_TALK);
    assert_eq!(get_primary_action_kind(&w, &host, member), KIND_TALK);
    assert_eq!(get_primary_action_kind(&w, &host, hero), KIND_NONE);
    assert_eq!(get_primary_action_kind(&w, &Talkers(Vec::new()), friend), KIND_NONE);
}

/// Property 10 (`MoveCharacterToLocationMessage` 0x0070C9A0, `PreMoveCharacterToLocationMessage` 0x0070AAF0,
/// `UpdateInputContext` 0x00710120): the controlled creature walks only if the press was seen first and the ground can
/// be walked to; without the press only the click sound; look mode, a drag or an aim forget the press.
#[test]
fn a_move_click_walks_only_after_its_press_and_a_look_forgets_the_press() {
    use super::explore::MoveClick;
    let (mut w, ..) = cast();
    let at = [3.0, 4.0, 0.0];
    assert_eq!(w.move_character_to_location(Some((at, true))), MoveClick::Click);
    w.pre_move_character_to_location();
    assert_eq!(w.move_character_to_location(Some((at, true))), MoveClick::Walk(at));
    for forgets in [
        ExploreCursor {
            look: true,
            ..Default::default()
        },
        ExploreCursor {
            dragging: true,
            ..Default::default()
        },
        ExploreCursor {
            aim: Some((true, 0)),
            walkable_ground: true,
            ..Default::default()
        },
    ] {
        w.pre_move_character_to_location();
        w.update_cursor_input_context(&forgets);
        assert_eq!(
            w.move_character_to_location(Some((at, true))),
            MoveClick::Click,
            "{forgets:?}"
        );
    }
}

// Property 11: the drag box.

/// Property 11 (`UpdateDragSelect` 0x00712450, `RebuildDragSelection` 0x007121E0): the hold becomes a box once the
/// cursor has moved 4 pixels in x; on release the selection becomes the living members inside it, and a box with none
/// leaves it.
#[test]
fn a_drag_selects_the_living_members_inside_and_an_empty_box_none() {
    use crate::gui::explore_drag_select::DragSelect;
    let (mut w, hero, a, b) = crate::game::party::tests_support::party_of_three();
    for m in [hero, a, b] {
        crate::test_support::set_health(&mut w, m, 10.0);
    }
    let points = [(hero, [500, 500]), (a, [110, 60]), (b, [120, 70])];
    let seen = |m: u32| points.iter().find(|(id, _)| *id == m).map(|(_, p)| *p);
    let mut drag = DragSelect::default();
    drag.update_drag_select(&mut w, true, [100, 50], false, seen);
    drag.update_drag_select(&mut w, true, [103, 50], false, seen);
    assert!(!drag.dragging(), "three pixels is a click");
    drag.update_drag_select(&mut w, true, [130, 80], false, seen);
    assert!(drag.dragging());
    drag.update_drag_select(&mut w, true, [130, 80], false, seen);
    drag.update_drag_select(&mut w, false, [130, 80], false, seen);
    assert_eq!(w.party_state().selection.ids(), [a, b]);
    let mut empty = DragSelect::default();
    for (held, at) in [
        (true, [900, 900]),
        (true, [950, 950]),
        (true, [950, 950]),
        (false, [950, 950]),
    ] {
        empty.update_drag_select(&mut w, held, at, false, seen);
    }
    assert_eq!(
        w.party_state().selection.ids(),
        [a, b],
        "an empty box keeps the selection"
    );
}

// Property 12: target keys and ability keys.

/// Property 12 (`StepSortedTarget`, `IsHostileTargetCandidate` 0x0070EF20): the keyboard's target moves to the next or
/// previous candidate in screen-x order, stopping at the ends.
#[test]
fn a_target_key_steps_in_screen_order_and_stops_at_the_ends() {
    use crate::gui::target_cycle::{Candidate, TargetRule, step_sorted_target};
    let candidate = |id, screen_x| Candidate {
        id,
        screen_x,
        is_creature: true,
        has_primary_action: true,
        flag_23c: true,
        selectable: true,
        distance_to_camera: 10.0,
        on_screen: true,
    };
    let all = [candidate(1, 300), candidate(2, 100), candidate(3, 200)];
    let step = |current, by| step_sorted_target(&all, TargetRule::Hostile, current, by);
    assert_eq!(step(None, 1), Some(2));
    assert_eq!(step(Some(2), 1), Some(3));
    assert_eq!(step(Some(1), 1), Some(1), "stops at the last");
    assert_eq!(step(Some(2), -1), Some(2), "stops at the first");
}

/// Property 12 (`PerformAbilityMessage` 0x00711B50): a self ability, or the self key held with the self bit, or a mode
/// already on is used on the caster; else the keyboard's target if valid; else, with no such target and no auto-target,
/// the aim begins.
#[test]
fn an_ability_key_uses_on_the_caster_the_target_or_begins_the_aim() {
    use crate::gui::explore_targeting::{Order, TARGET_HOSTILE, TARGET_SELF, on_caster, order_off_caster};
    assert!(on_caster(TARGET_SELF, false, false));
    assert!(on_caster(TARGET_SELF | TARGET_HOSTILE, true, false));
    assert!(!on_caster(TARGET_SELF | TARGET_HOSTILE, false, false));
    assert!(on_caster(TARGET_HOSTILE, false, true));
    let (w, hero, _, friend, foe, _) = cast();
    assert!(matches!(
        order_off_caster(&w, hero, Some(foe), false, TARGET_HOSTILE),
        Order::Use(id) if id == foe
    ));
    assert!(matches!(
        order_off_caster(&w, hero, Some(friend), false, TARGET_HOSTILE),
        Order::Begin
    ));
    assert!(matches!(
        order_off_caster(&w, hero, None, false, TARGET_HOSTILE),
        Order::Begin
    ));
}

/// Property 12 (`GameModeExplore::Leave` 0x00711480, `CancelAbilityTargetingMessage` 0x00711AC0): the aim ends on a
/// cancel and on leaving for a mode other than explore or combat; a switch between the two keeps it.
#[test]
fn the_aim_ends_on_a_cancel_or_on_leaving_for_another_mode() {
    let request = crate::gui::explore_targeting::ScriptTarget {
        target_type: 0x20,
        event: 1,
        caller: 0,
        receiver: 0,
        text: String::new(),
        size: 2.0,
    };
    let mut w = World::default();
    w.input_mut().aim.begin_script_targeting(request.clone());
    w.enter_mode(GameMode::Combat);
    assert!(w.input().aim.is_in_targeting_mode());
    w.enter_mode(GameMode::Dead);
    assert!(!w.input().aim.is_in_targeting_mode());
    w.input_mut().aim.begin_script_targeting(request);
    let (row, sound) = w.input_mut().aim.cancel();
    assert_eq!((row, sound), (3, "Click"));
    assert!(!w.input().aim.is_in_targeting_mode());
}

/// The filter after a conversation or a cutscene (`GameModeExplore::Enter` 0x0070E820, `Update` 0x00712F90): for two
/// seconds of the explore mode Escape's main menu is barred (`PostCutsceneInputFilter` bars
/// `ToggleFullScreenGUIMessage MainMenu`), then it passes again.
#[test]
fn for_two_seconds_after_a_cutscene_escape_opens_no_menu() {
    let menu = "ToggleFullScreenGUIMessage MainMenu";
    let mut w = World::default();
    assert!(w.input().modes.allows_text(menu));
    w.switch_input_mode(GameMode::Explore, GameMode::Cutscene);
    w.switch_input_mode(GameMode::Cutscene, GameMode::Explore);
    assert!(!w.input().modes.allows_text(menu));
    let second = |w: &mut World| {
        super::explore::game_mode_explore_update(&mut crate::scripting::delivery::functions(w).game, 1.0, false);
    };
    second(&mut w);
    assert!(!w.input().modes.allows_text(menu));
    second(&mut w);
    assert!(w.input().modes.allows_text(menu));
}
