use super::*;
use crate::gui::portrait::TAG_PAPERDOLL;

/// Render poses a figure by anim_base 678 for gender 2 and 677 for any other (0x007F48D3-0x007F48E1).
#[test]
fn the_expression_clip_follows_the_gender() {
    assert_eq!(expression_clip(GENDER_FEMALE), EXPRESSION_CLIP_FEMALE);
    assert_eq!(EXPRESSION_CLIP_FEMALE, 678);
    assert_eq!(expression_clip(1), EXPRESSION_CLIP_MALE);
    assert_eq!(EXPRESSION_CLIP_MALE, 677);
    assert_eq!(expression_clip(0), EXPRESSION_CLIP_MALE);
    assert_eq!(expression_clip(3), EXPRESSION_CLIP_MALE);
}

/// Setup (0x007F3E20) names the target the prefix `portrait_` (0x00C11C48, pushed at 0x007F3F30), the creature's
/// tag (+0xB8) and the count in decimal (0x007F3F4F). Its concatenation (FUN_004c35f0 at 0x007F3F36) changes no
/// case: the tag is in the name as it stands. It takes the global count as it was for the name and raises it by one
/// (0x007F3F0F-0x007F3F1F): the first renderer takes 0, each later one the next number, whatever the tag, the same
/// creature's too. It hands the target's name over as the creature's Portrait token (slot +0x54 with +0xD4C at
/// 0x007F3FD5): the token is the name itself, so the movie's `img://<token>` asks for the target.
#[test]
fn setup_names_the_target_by_the_prefix_the_tag_and_the_count() {
    assert_eq!(PORTRAIT_NAME_PREFIX, "portrait_");
    let mut counter = 12;
    assert_eq!(
        setup(&mut counter, "gen00fl_alistair", 1, 1).name,
        "portrait_gen00fl_alistair12"
    );
    let mut counter = 0;
    assert_eq!(setup(&mut counter, "player", 1, 1).name, "portrait_player0");
    let mut counter = 0;
    assert_eq!(
        setup(&mut counter, "", 1, 1).name,
        "portrait_0",
        "an empty tag adds nothing"
    );
    let mut counter = 3;
    assert_eq!(setup(&mut counter, "Gen00FL_Dog", 1, 1).name, "portrait_Gen00FL_Dog3");

    let mut counter = 0;
    assert_eq!(setup(&mut counter, "a", 1, 1).name, "portrait_a0");
    assert_eq!(counter, 1);
    assert_eq!(setup(&mut counter, "b", 1, 1).name, "portrait_b1");
    assert_eq!(setup(&mut counter, "a", 1, 1).name, "portrait_a2");
    assert_eq!(counter, 3);

    let mut counter = 7;
    let made = setup(&mut counter, TAG_PAPERDOLL, 1, 1);
    assert_eq!(made.name, format!("{PORTRAIT_NAME_PREFIX}{TAG_PAPERDOLL}7"));
    assert!(!made.name.contains('.'), "a bare name, no extension");
}

/// Setup gives the clone the creature's appearance type as it stands (+0x58, 0x007F3FE3) and its gender
/// (0x007F3FE7), as they are (`SetAppearanceType` 0x00A63D10 at 0x007F3FF4), and neither enters the name.
#[test]
fn setup_gives_the_clone_the_creatures_type_and_gender() {
    let mut counter = 0;
    let made = setup(&mut counter, "x", 57, GENDER_FEMALE);
    assert_eq!((made.appearance, made.gender), (57, GENDER_FEMALE));
    assert_eq!(made.name, "portrait_x0");
    let made = setup(&mut counter, "x", 15, 1);
    assert_eq!((made.appearance, made.gender), (15, 1));
}

/// Setup's viewport and target are 0x92 a side (0x007F3E91, 0x007F3E96, 0x007F3F8A, 0x007F3F8F): 146 pixels square.
/// Setup clears the target to four zeros (0x007F4165-0x007F4189): black, with no alpha. Setup loads the rig from
/// `el_lr_new_day2` (0x007F404A) and the probe from `el_lp_outside_day` (0x007F40AF).
#[test]
fn the_portrait_is_146_pixels_square_cleared_to_transparent_black_and_lit_by_the_day_rig() {
    assert_eq!(PORTRAIT_SIZE, 146);
    assert_eq!(PORTRAIT_CLEAR_COLOR, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(PORTRAIT_LIGHT_RIG, "el_lr_new_day2");
    assert_eq!(PORTRAIT_LIGHT_PROBE, "el_lp_outside_day");
}

/// RefreshClone (0x007F4440) poses the clone where its appearance type (+0x58) is its original one (+0x5A,
/// 0x007F45F0) and it is a humanoid (0x007F45FF): a creature in its own shape and humanoid is given the expression
/// clip.
#[test]
fn refresh_clone_poses_a_humanoid_in_its_own_shape() {
    assert_eq!(clip_of(1, 1, true, 1), Some(EXPRESSION_CLIP_MALE));
    assert_eq!(clip_of(15, 15, true, GENDER_FEMALE), Some(EXPRESSION_CLIP_FEMALE));
}

/// RefreshClone (0x007F4440): a creature whose type is not its original one (a shapechanged mage) is given no clip
/// (`JNZ 0x007F469D` at 0x007F45F3), even a humanoid one, either way round.
#[test]
fn refresh_clone_does_not_pose_a_changed_shape() {
    assert_eq!(clip_of(2, 1, true, 1), None);
    assert_eq!(clip_of(1, 2, true, GENDER_FEMALE), None);
}

/// RefreshClone (0x007F4440): a creature that is no humanoid is given no clip (`JZ 0x007F469D` at 0x007F4606), even
/// in its own shape.
#[test]
fn refresh_clone_does_not_pose_a_creature_that_is_no_humanoid() {
    assert_eq!(clip_of(3, 3, false, 1), None);
    assert_eq!(clip_of(3, 3, false, GENDER_FEMALE), None);
}

/// RefreshClone (0x007F4440): the clip is 0x2A6 for gender 2 and 0x2A5 for any other (0x007F4612-0x007F4623), the
/// gender read of the creature.
#[test]
fn refresh_clone_takes_the_female_clip_for_gender_2_alone() {
    assert_eq!(EXPRESSION_CLIP_FEMALE, 0x2A6);
    assert_eq!(EXPRESSION_CLIP_MALE, 0x2A5);
    assert_eq!(clip_of(1, 1, true, GENDER_FEMALE), Some(EXPRESSION_CLIP_FEMALE));
    for gender in [0, 1, 3] {
        assert_eq!(
            clip_of(1, 1, true, gender),
            Some(EXPRESSION_CLIP_MALE),
            "gender {gender}"
        );
    }
}

/// `refresh_clone` of a creature that wears nothing: the clip it is held in.
fn clip_of(appearance: i32, original: i32, humanoid: bool, gender: i32) -> Option<i32> {
    refresh_clone(Vec::<i32>::new(), |slot| *slot, appearance, original, humanoid, gender).clip
}

/// `refresh_clone` of a humanoid in its own shape wearing an item in each of `slots`: the slots it still wears.
fn wears_of(slots: &[i32]) -> Vec<i32> {
    refresh_clone(slots.to_vec(), |slot| *slot, 1, 1, true, 1).wears
}

/// RefreshClone (0x007F4440) empties appearance slots 5, 3 and 4 of the copy (0x007F44B2-0x007F4514): the
/// inventory's main hand (0), off hand (1), ranged ammunition (2) and head (5) are the items drawn there
/// (`CAppearance::SlotOfInventorySlot` 0x007480D0), so the clone wears none of them.
#[test]
fn refresh_clone_takes_off_the_weapons_and_the_helmet() {
    assert_eq!(CLONE_BARE_SLOTS, [5, 3, 4]);
    assert_eq!(wears_of(&[0, 1, 2, 5]), Vec::<i32>::new());
    for slot in [0, 1, 2, 5] {
        assert_eq!(wears_of(&[slot]), Vec::<i32>::new(), "inventory slot {slot}");
    }
}

/// RefreshClone (0x007F4440) empties slots 5, 3 and 4 alone: the chest (4), the boots (6), the gloves (7) and the
/// cloak (8) stay on the clone in the order given, and so does an item of an inventory slot drawn in no appearance
/// slot (3, 9), which the three writes do not touch.
#[test]
fn refresh_clone_keeps_every_other_item_in_its_order() {
    assert_eq!(wears_of(&[8, 0, 4, 5, 7, 1, 6, 2]), [8, 4, 7, 6]);
    assert_eq!(wears_of(&[3, 5, 9]), [3, 9]);
}

/// RefreshClone (0x007F4440): the slots are emptied (0x007F44B2-0x007F4514) whatever the pose test at 0x007F45F0
/// then finds. A creature that wears nothing gives a clone that wears nothing and its clip all the same; a changed
/// shape and a creature that is no humanoid lose their weapons and helmet as any other.
#[test]
fn refresh_clone_dresses_and_poses_apart() {
    let bare = refresh_clone(Vec::<i32>::new(), |slot| *slot, 1, 1, true, GENDER_FEMALE);
    assert_eq!(bare.wears, Vec::<i32>::new());
    assert_eq!(bare.clip, Some(EXPRESSION_CLIP_FEMALE));
    let changed = refresh_clone(vec![0, 4, 5], |slot| *slot, 2, 1, true, 1);
    assert_eq!(changed.wears, [4]);
    assert_eq!(changed.clip, None);
    let beast = refresh_clone(vec![0, 4, 5], |slot| *slot, 3, 3, false, 1);
    assert_eq!(beast.wears, [4]);
    assert_eq!(beast.clip, None);
}
