use super::*;

/// `set_model_parts_3_and_4_flag`, the cases of 0x007B2D80: the walk from slot 3 while below 5 hides the main
/// hand's weapon (3) and the off hand's (4); only slots 3 and 4 are walked (`GetWeapon` 0x00A66B40 gives none
/// outside them), so weapons elsewhere stay; and (0x007B2DBC) a slot with no weapon is passed over and the walk
/// goes on, so an off hand alone is still hidden, and no weapons at all hides nothing.
#[test]
fn set_model_parts_3_and_4_flag_hides_the_weapons_of_slots_3_and_4_alone() {
    assert_eq!(set_model_parts_3_and_4_flag([3, 4]), vec![0, 1]);
    assert_eq!(set_model_parts_3_and_4_flag([4, 3]), vec![0, 1]);
    assert!(HIDDEN_SLOTS.contains(&3) && HIDDEN_SLOTS.contains(&4));
    assert_eq!(set_model_parts_3_and_4_flag([0, 1, 2, 5, 6, -1]), Vec::<usize>::new());
    assert_eq!(set_model_parts_3_and_4_flag([2, 3, 5]), vec![1]);
    assert_eq!(set_model_parts_3_and_4_flag([5, 4]), vec![1]);
    assert_eq!(set_model_parts_3_and_4_flag([4]), vec![0]);
    assert_eq!(set_model_parts_3_and_4_flag([3]), vec![0]);
    assert_eq!(set_model_parts_3_and_4_flag([]), Vec::<usize>::new());
}

/// Fixture: the waypoint `char_chargen`'s orientation vector, its turn of 30 degrees applied to +y.
const WAYPOINT: Vec3 = Vec3::new(-0.5, 0.866, 0.0);

pub(super) fn doll() -> Paperdoll {
    let mut doll = Paperdoll::new(|| 0);
    doll.opened(Some((mark(), WAYPOINT)));
    doll
}

pub(super) fn mark() -> Vec3 {
    Vec3::new(1.0, 2.0, 0.5)
}

pub(super) fn near(a: Vec3, b: Vec3, slack: f32) -> bool {
    a.distance(b) < slack
}

#[test]
fn the_waypoints_facing_taken_as_degrees_leaves_the_figure_facing_the_camera() {
    // char_chargen's turn of 30 degrees faces (-0.5, 0.866, 0): FromYawPitchRoll(-0.5, 0.866, 0) in degrees.
    let turn = first_turn(WAYPOINT);
    assert!((turn.yaw() + 0.5).abs() < 1e-3);
    assert!(turn.y_axis().angle_between_unit_degrees(Vec3::Y) < 1.1);
}

/// `HandleMessage_RotatePaperdollLeftMessage` 0x007B2310 turns by +angle, `Right` 0x007B23A0 by -angle, about the
/// vertical.
#[test]
fn the_left_button_is_the_positive_turn() {
    let mut stage = doll();
    let first = stage.orientation;
    // The turn since the first one, read with the first taken off (the first is pitched a little, so the bearing of
    // the whole does not add up to the thousandth).
    let turned = |stage: &Paperdoll| (first.conjugate() * stage.orientation).yaw();
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    assert!((turned(&stage) - TURN_SPEED).abs() < 1e-3, "a second's turn");
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
    assert!((turned(&stage) + TURN_SPEED).abs() < 1e-3, "and two back");
}

/// `SetOrientation` (0x007B22A0) copies the four floats it is given (0x007B22A4 to 0x007B22C4) and does nothing
/// else to them: a turn that is not of unit length is kept as it is, not normalized. The turn stored (+0x120) is
/// what the model is handed (0x007B22EE), so the figure reads it as it stands.
#[test]
fn set_orientation_0x007b22a0_stores_the_turn_as_given() {
    let mut stage = doll();
    let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    stage.set_orientation(given);
    assert_eq!(stage.orientation, given, "not normalized");
}

/// The rotate handlers (0x007B2310, 0x007B23A0) multiply their turn onto the orientation stored at +0x120 and hand
/// the product back to `SetOrientation`: the next turn builds on the turn as given, not on a normalized copy.
#[test]
fn set_orientation_0x007b22a0_the_next_turn_builds_on_the_turn_stored() {
    let mut stage = doll();
    let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    stage.set_orientation(given);
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    assert_eq!(
        stage.orientation,
        given * Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0),
        "the button's turn is multiplied onto the turn stored"
    );
}

/// Fixture: the turn of a frame of 1000 ms, 1000 x 25 x the double at 0x00AE7118 (the float 0.001 widened), rounded
/// to a float: one step above 25.
const SECOND_TURN: f32 = 25.000_002;

/// While a turn button is held, the paper doll shall turn by the frame's milliseconds times its speed (+0x11C)
/// times the double at 0x00AE7118, the float 0.001 widened, on the x87 stack, rounded to a float once: a second's
/// frame turns 25.000002, not the 25 the double nearest 0.001 would give. [RotatePaperdollLeft 0x007B2310:
/// 0x007B2327, 0x007B233A, 0x007B2340]
#[test]
fn rotate_paperdoll_left_0x007b2310_turns_the_time_times_the_speed_rounded_once() {
    assert_eq!(button_turn(1000.0), SECOND_TURN);
    assert_eq!(button_turn(-1000.0), -SECOND_TURN, "Right's FCHS first (0x007B23B7)");
    assert_eq!(button_turn(0.0), 0.0);
}

/// 0x007B2310 builds `FromYawPitchRoll(angle, 0, 0)`: from no turn at all, the figure is turned by the angle about
/// the vertical and by nothing else, the positive way.
#[test]
fn rotate_paperdoll_left_0x007b2310_is_a_positive_yaw_alone() {
    let mut stage = doll();
    stage.set_orientation(Quat::IDENTITY);
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    assert_eq!(stage.orientation, Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0));
    assert!((stage.orientation.yaw() - TURN_SPEED).abs() < 1e-3);
}

/// 0x007B2310 calls `Multiply(out, stored, turn)` (0x007B235B..0x007B2362): the turn comes after the one stored, so
/// with a pitched figure the product is stored * turn, not turn * stored.
#[test]
fn rotate_paperdoll_left_0x007b2310_multiplies_the_turn_after_the_one_stored() {
    let mut stage = doll();
    let stored = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
    stage.set_orientation(stored);
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    let turn = Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0);
    assert_eq!(stage.orientation, stored * turn);
    assert_ne!(stage.orientation, turn * stored, "the order matters with a pitch");
}

/// 0x007B2310 copies the product into +0x120..+0x12C as it comes (0x007B2367..0x007B2380) and hands it to
/// `SetOrientation` (0x007B2383): a stored turn not of unit length gives a product not normalized, and the next
/// frame's turn is multiplied onto that product.
#[test]
fn rotate_paperdoll_left_0x007b2310_stores_the_product_unnormalized_for_the_next_turn() {
    let mut stage = doll();
    let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    stage.set_orientation(given);
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    let turn = Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0);
    let once = given * turn;
    assert_eq!(stage.orientation, once);
    let o = stage.orientation;
    let length_squared = o.x * o.x + o.y * o.y + o.z * o.z + o.w * o.w;
    assert!(
        (length_squared - 2.0).abs() < 1e-4,
        "the length is kept, not made one: {o:?}"
    );
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    assert_eq!(
        stage.orientation,
        once * turn,
        "the second turn builds on the product stored"
    );
}

/// 0x007B23A0 negates the frame's time (`FCHS` at 0x007B23B7), then multiplies by the speed (+0x11C) and the double
/// 0.001 and rounds to a float once (0x007B23D2): a second's frame turns exactly the speed the other way.
#[test]
fn rotate_paperdoll_right_0x007b23a0_turns_the_negated_time_times_the_speed_rounded_once() {
    let mut stage = doll();
    stage.set_orientation(Quat::IDENTITY);
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
    assert_eq!(stage.orientation, Quat::from_yaw_pitch_roll(-SECOND_TURN, 0.0, 0.0));
}

/// 0x007B23A0 builds `FromYawPitchRoll(-angle, 0, 0)`: a negative yaw alone, the inverse of Left's for the same
/// frame, so Left then Right brings the figure back.
#[test]
fn rotate_paperdoll_right_0x007b23a0_is_a_negative_yaw_alone_undoing_left() {
    let mut stage = doll();
    stage.set_orientation(Quat::IDENTITY);
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 16.0));
    assert!((stage.orientation.yaw() + button_turn(16.0)).abs() < 1e-4);
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 16.0));
    let back = stage.orientation;
    for (a, b) in [(back.x, 0.0), (back.y, 0.0), (back.z, 0.0), (back.w, 1.0)] {
        assert!((a - b).abs() < 1e-6, "Left undoes Right: {back:?}");
    }
}

/// 0x007B23A0 calls `Multiply(out, stored, turn)` (0x007B23ED..0x007B23F4): the turn comes after the one stored.
#[test]
fn rotate_paperdoll_right_0x007b23a0_multiplies_the_turn_after_the_one_stored() {
    let mut stage = doll();
    let stored = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
    stage.set_orientation(stored);
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
    let turn = Quat::from_yaw_pitch_roll(-SECOND_TURN, 0.0, 0.0);
    assert_eq!(stage.orientation, stored * turn);
    assert_ne!(stage.orientation, turn * stored, "the order matters with a pitch");
}

/// 0x007B23A0 copies the product into +0x120 and hands it to `SetOrientation` (0x007B2415) as it is: a stored turn
/// not of unit length gives a product not normalized.
#[test]
fn rotate_paperdoll_right_0x007b23a0_stores_the_product_unnormalized() {
    let mut stage = doll();
    let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    stage.set_orientation(given);
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
    assert_eq!(
        stage.orientation,
        given * Quat::from_yaw_pitch_roll(-SECOND_TURN, 0.0, 0.0)
    );
}

/// 0x007B23A0 returns 1 (`MOV AL, 0x1` at 0x007B241B) and 0x007B2310 returns 1 (`MOV AL, 0x1` at 0x007B2389): the
/// messages are handled, even with no time passed.
#[test]
fn the_rotate_messages_are_handled() {
    let mut stage = doll();
    assert!(stage.message("Paperdoll.RotatePaperdollRight", 0.0));
    assert!(stage.message("Paperdoll.RotatePaperdollLeft", 16.0));
}

/// `SetOrientation` writes only +0x120..+0x12C; with no creature (the jump at 0x007B22CE) it stops there. The
/// paperdoll's place, preset, camera and twitch are left as they were.
#[test]
fn set_orientation_0x007b22a0_changes_nothing_but_the_turn() {
    let mut stage = doll();
    let (position, preset, recamera, twitch_in) = (stage.position, stage.preset, stage.recamera, stage.twitch_in);
    let given = Quat::from_xyzw(0.0, 0.0, 0.5, 0.5);
    stage.set_orientation(given);
    assert_eq!(stage.orientation, given);
    assert_eq!(stage.position, position);
    assert_eq!(stage.preset, preset);
    assert_eq!(stage.recamera, recamera);
    assert_eq!(stage.twitch_in, twitch_in);
}

/// 0x007B2430 turns the figure by the negation of the drag's first number, whatever the preset.
#[test]
fn a_drag_turns_the_figure_by_the_negation_of_its_first_number() {
    let mut stage = doll();
    let first = stage.orientation;
    assert!(stage.message("Paperdoll.RotatePaperdollCamera ignored -60 ignored 0 45", 0.0));
    assert!(((first.conjugate() * stage.orientation).yaw() - 60.0).abs() < 1e-3);
}

/// `HandleMessage_UpdatePortraitMessage` 0x007BC6C0: `MOV AL,1` at 0x007BC792 on every path, and the render asked
/// for (0x007BC74C) is the studio's to answer.
#[test]
fn an_update_portrait_message_is_always_handled() {
    let mut stage = doll();
    assert!(!stage.reportrait);
    assert!(stage.message("Paperdoll.UpdatePortrait", 0.0));
    assert!(stage.reportrait, "the portrait is asked for");
    assert!(
        stage.message("Paperdoll.UpdatePortrait", 0.0),
        "again, with one already asked for"
    );
    assert!(stage.reportrait);
}

/// `GUIPaperdoll::RegisterTokens` (0x007BD030) registers the SetCameraPresetMessage factory (0x007BBD40 at
/// 0x007BD269), so the movie's `Paperdoll.SetCameraPreset <n>` is taken and its handler (0x007B49B0) puts the
/// camera in preset n: the head's, then the body's again.
#[test]
fn register_tokens_0x007bd030_set_camera_preset_is_taken() {
    let mut stage = doll();
    assert_eq!(stage.preset, 0);
    assert!(stage.message("Paperdoll.SetCameraPreset 1", 0.0));
    assert_eq!(stage.preset, 1);
    assert!(stage.message("Paperdoll.SetCameraPreset 0", 0.0));
    assert_eq!(stage.preset, 0);
    assert!(!stage.message("Paperdoll.SetCameraPresetNot 1", 0.0));
}

/// The constructor 0x007BFE10: +0x120 is `FromYawPitchRoll(30, 0, 0)` (the float at 0x00ADEBCC, 0x007BFFA0);
/// +0x130..+0x138 zeroed (0x007BFFA5..0x007BFFBA); the camera-mode attribute +0x144 starts at 0, the whole body
/// (0x007BFFD1); +0x164 is -10 (0x00B217E8, 0x007BFFEF).
#[test]
fn gui_paperdoll_0x007bfe10_starts_turned_thirty_degrees_at_the_origin_in_the_whole_body_pitched_down() {
    let doll = Paperdoll::new(|| 0);
    assert_eq!(doll.orientation, Quat::from_yaw_pitch_roll(CONSTRUCTED_YAW, 0.0, 0.0));
    assert_eq!(CONSTRUCTED_YAW, 30.0);
    assert_eq!(doll.position, Vec3::ZERO);
    assert_eq!(doll.preset, 0);
    assert_eq!(doll.camera.pitch, PITCH);
}

/// The constructor 0x007BFE10: +0x1C4 = 1 and no blend (0x007C0065..0x007C0071): the first `UpdateCamera` puts the
/// camera at its target at once.
#[test]
fn gui_paperdoll_0x007bfe10_first_camera_call_puts_the_camera_at_once() {
    let mut doll = Paperdoll::new(|| 0);
    assert!(doll.recamera);
    assert!(!doll.camera.blending());
    assert!(doll.update_camera(None));
    assert_eq!(doll.camera.view().0, target_of(Vec3::ZERO, 0, None).unwrap().place);
    assert!(!doll.camera.blending());
}

/// The constructor 0x007BFE10 draws `rand` once (0x007C007B) for the first wait, `% 0x28` + 10 seconds.
#[test]
fn gui_paperdoll_0x007bfe10_draws_its_first_wait_once() {
    let mut draws = 0;
    let doll = Paperdoll::new(|| {
        draws += 1;
        85
    });
    assert_eq!(draws, 1);
    assert_eq!(doll.twitch_in, (85 % TWITCH_WAIT_SPAN) as f32 + TWITCH_WAIT_LEAST);
}

/// The constructor 0x007BFE10 stores the buttons' speed at +0x11C (0x00AE7528, 0x007BFF7D): a new paperdoll's left
/// button turns it [`TURN_SPEED`] degrees a second from the constructor's turn.
#[test]
fn gui_paperdoll_0x007bfe10_turns_by_the_buttons_speed() {
    let mut doll = Paperdoll::new(|| 0);
    let start = doll.orientation;
    assert!(doll.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    assert!(((start.conjugate() * doll.orientation).yaw() - TURN_SPEED).abs() < 1e-3);
}

/// The screens' `OnShow` (0x007354D0, 0x00731280, 0x0073C1D0) each make a paperdoll anew: a turned figure and a
/// spent wait do not carry over to the next screen's.
#[test]
fn gui_paperdoll_0x007bfe10_a_new_paperdoll_keeps_nothing_of_the_last() {
    let mut doll = Paperdoll::new(|| 0);
    assert!(doll.message("Paperdoll.RotatePaperdollLeft", 1000.0));
    doll.twitch_in = -1.0;
    doll.preset = HEAD_PRESET;
    doll = Paperdoll::new(|| 5);
    assert_eq!(doll.orientation, Quat::from_yaw_pitch_roll(CONSTRUCTED_YAW, 0.0, 0.0));
    assert_eq!(doll.twitch_in, 5.0 + TWITCH_WAIT_LEAST);
    assert_eq!(doll.preset, 0);
}

/// Setup 0x007BB9D6..0x007BBA2D: the figure takes the char_chargen waypoint's place (+0x120 into +0x130).
#[test]
fn setup_0x007bb890_puts_the_figure_at_the_waypoints_place() {
    let mut stage = doll();
    let at = Vec3::new(4.0, -3.0, 1.5);
    stage.opened(Some((at, WAYPOINT)));
    assert_eq!(stage.position, at);
}

/// Setup 0x007BB9D6: the first turn is `FromYawPitchRoll` of the waypoint's orientation vector taken as degrees.
#[test]
fn setup_0x007bb890_turns_the_figure_by_the_waypoints_vector_as_degrees() {
    let mut stage = doll();
    stage.set_orientation(Quat::from_xyzw(0.0, 0.0, 1.0, 1.0));
    let facing = Vec3::new(0.0, 1.0, 0.0);
    stage.opened(Some((mark(), facing)));
    assert_eq!(stage.orientation, Quat::from_yaw_pitch_roll(0.0, 1.0, 0.0));
}

/// Setup 0x007BB969: with no char_chargen waypoint the search ends and the place and turn stay as they were.
#[test]
fn setup_0x007bb890_with_no_waypoint_keeps_the_place_and_turn() {
    let mut stage = doll();
    let turn = Quat::from_xyzw(0.0, 0.0, 0.5, 0.5);
    stage.set_orientation(turn);
    let position = stage.position;
    stage.opened(None);
    assert_eq!(stage.position, position);
    assert_eq!(stage.orientation, turn);
}

/// Setup 0x007BBC49: `UpdateCamera(0)`: the camera call is due in the whole body's preset whatever was held.
#[test]
fn setup_0x007bb890_calls_update_camera_for_the_whole_body() {
    let mut stage = doll();
    stage.preset = HEAD_PRESET;
    stage.recamera = false;
    stage.opened(None);
    assert_eq!(stage.preset, 0);
    assert!(stage.recamera);
    assert!(stage.update_camera(None), "the body's preset needs no head");
    assert_eq!(stage.camera.view().0, target_of(stage.position, 0, None).unwrap().place);
}

/// The constructor 0x007BFE10 draws the first wait as `Update` draws each later one: `rand() % 0x28` + 10 seconds
/// (0x007C007B..0x007C00AE).
#[test]
fn the_first_twitch_waits_a_drawn_number_of_seconds_past_ten() {
    assert_eq!(Paperdoll::new(|| 43).twitch_in, 3.0 + 10.0, "43 % 40, and ten more");
    assert_eq!(Paperdoll::new(|| 39).twitch_in, 49.0);
}

/// Only a shown screen with a paperdoll calls `Update`: creation's (0x007343C0 from 0x007193C0 and 0x00718033), the
/// inventory's (scene 8, 0x0071800C) and the character record's (scene 0, 0x0071805A). The start menu, the game
/// with no screen up and the book's other pages have no paperdoll to update.
#[test]
fn update_0x007b4bb0_runs_only_while_a_screen_with_a_paperdoll_is_up() {
    let tree = |front_end, screen| {
        let mut t = Tree {
            front_end,
            ..Tree::default()
        };
        t.full_screens.show_only(screen);
        t
    };
    assert!(update_runs(&tree(1, Screen::None)), "character creation");
    assert!(update_runs(&tree(2, Screen::Inventory)));
    assert!(update_runs(&tree(2, Screen::CharacterRecord)));
    assert!(!update_runs(&tree(0, Screen::None)), "the start menu");
    assert!(!update_runs(&tree(2, Screen::None)), "the game with no screen up");
    assert!(!update_runs(&tree(2, Screen::Journal)), "a page with no paperdoll");
    assert!(!update_runs(&tree(3, Screen::None)), "a new game's opening");
}

/// 0x007B4BC9: the wait (+0x1CC) loses `dt` in any camera mode but 1, where the FSUB is jumped over. 0x007B4BDF:
/// `FLDZ; FCOMP wait; TEST AH, 1; JNZ` skips only where 0 is below the wait, so a wait of exactly 0 fires, in the
/// head's mode too (the test is of the wait alone), and any wait above 0 does not.
#[test]
fn update_0x007b4bb0_runs_the_wait_down_except_in_the_head_mode_and_fires_at_zero() {
    let mut stage = doll();
    stage.twitch_in = 8.0;
    assert_eq!(stage.twitch(0.5, || panic!("no draw")), None);
    assert_eq!(stage.twitch_in, 7.5);
    stage.preset = 1;
    assert_eq!(stage.twitch(0.5, || panic!("no draw")), None);
    assert_eq!(stage.twitch_in, 7.5);

    let mut stage = doll();
    stage.twitch_in = 0.5;
    assert!(stage.twitch(0.5, || 0).is_some(), "0.5 - 0.5 is 0: it fires");
    stage.twitch_in = 0.5;
    assert_eq!(stage.twitch(0.25, || panic!("no draw")), None, "0.25 left");
    stage.preset = 1;
    stage.twitch_in = 0.0;
    assert!(
        stage.twitch(1.0, || 0).is_some(),
        "a spent wait fires in the head's mode"
    );
}

/// 0x007B4BEC..0x007B4C00 then 0x007B4C37..0x007B4C57: the first draw is the row, `rand() % 5 + 0x280`, the second
/// the wait's gain, `rand() % 0x28 + 10`.
#[test]
fn update_0x007b4bb0_draws_the_row_first_and_the_wait_second() {
    let mut stage = doll();
    stage.twitch_in = 0.0;
    let mut draws = [9u32, 85].into_iter();
    let row = stage.twitch(0.0, || draws.next().expect("two draws"));
    assert_eq!(row, Some(0x280 + 4), "9 % 5");
    assert_eq!(stage.twitch_in, 5.0 + 10.0, "85 % 40, and ten more");
    assert_eq!(draws.next(), None, "both draws taken");
    // The rows are 0x280 to 0x284, the gains 10 to 49 seconds.
    for draw in 0..80u32 {
        stage.twitch_in = 0.0;
        let row = stage.twitch(0.0, || draw).unwrap();
        assert!((0x280..=0x284).contains(&row));
        assert!((10.0..=49.0).contains(&stage.twitch_in));
    }
}

/// 0x007B4C5D: the gain is added to the wait as it stands (`FADD [ESI + 0x1CC]`), so what the wait overshot below 0
/// comes off the next one. With the first draw 7 and the second 43 a wait of 1 run down by 1.25 draws the row
/// `0x280 + 7 % 5` and leaves `-0.25 + 43 % 40 + 10`.
#[test]
fn update_0x007b4bb0_adds_the_gain_to_what_is_left_of_the_wait() {
    let mut stage = doll();
    stage.twitch_in = 1.0;
    assert!(stage.twitch(3.0, || 0).is_some());
    assert_eq!(stage.twitch_in, -2.0 + 10.0);

    let mut stage = doll();
    stage.twitch_in = 1.0;
    let mut draws = [7u32, 43].into_iter();
    assert_eq!(
        stage.twitch(1.25, || draws.next().expect("two draws")),
        Some(0x280 + 2),
        "7 % 5"
    );
    assert_eq!(stage.twitch_in, -0.25 + 3.0 + 10.0, "43 % 40, and ten more");
}

/// 0x007B4C0D: with no creature only the play is jumped over; the row's draw is already taken and the wait's
/// follows (0x007B4C37). The rule takes no creature: both draws happen on every twitch and the row is answered for
/// whoever has a figure to play it.
#[test]
fn update_0x007b4bb0_takes_both_draws_whether_or_not_there_is_a_creature() {
    let mut stage = Paperdoll::new(|| 0);
    stage.twitch_in = 0.0;
    let mut taken = 0;
    let row = stage.twitch(0.0, || {
        taken += 1;
        3
    });
    assert_eq!(taken, 2);
    assert_eq!(row, Some(0x280 + 3));
    assert_eq!(stage.twitch_in, 3.0 + 10.0);
}
