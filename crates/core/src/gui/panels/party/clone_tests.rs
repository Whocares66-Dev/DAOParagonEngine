use super::*;

/// Fixture: the inventory slots of a creature in full kit, in the order it wears them: main hand, off hand, chest,
/// head, boots, gloves, cloak.
const KIT: [i32; 7] = [0, 1, 4, 5, 6, 7, 8];
/// Fixture: the inventory's head slot, which the appearance draws in [`STAGE_CLONE_BARE_SLOT`].
const HEAD: i32 = 5;
/// Fixture: a visual effects row the table marks for the paperdoll, and one it does not.
const SHOWN_ROW: i64 = 1087;
const UNSHOWN_ROW: i64 = 3006;
/// Fixture: an appearance that is not the fire crust's.
const PLAIN_APPEARANCE: i32 = 1;

fn clone_of(worn: &[i32], held: Option<&[i64]>, appearance: i32) -> StageClone<i32> {
    create_stage_clone(worn.to_vec(), |slot| *slot, held, |row| row == SHOWN_ROW, appearance)
}

/// `CreateStageClone` (0x007662A0) empties appearance slot 5 of the clone's copy of the appearance (0x007663B4,
/// 0x007663C4): the item of the inventory's head slot is not on the clone.
#[test]
fn create_stage_clone_takes_the_helmet_off() {
    assert_eq!(
        crate::animation::character::slot_of_inventory_slot(HEAD),
        STAGE_CLONE_BARE_SLOT
    );
    let clone = clone_of(&KIT, None, PLAIN_APPEARANCE);
    assert!(!clone.wears.contains(&HEAD));
    assert!(clone_of(&[HEAD], None, PLAIN_APPEARANCE).wears.is_empty());
}

/// Only slot 5 is written between the copy (0x0076638E) and the load (0x007663EC): the weapons, the chest, the
/// boots, the gloves and the cloak stay, in the source's order, and a bare-headed source's clone wears all it
/// wears.
#[test]
fn create_stage_clone_keeps_every_other_item_in_order() {
    assert_eq!(clone_of(&KIT, None, PLAIN_APPEARANCE).wears, vec![0, 1, 4, 6, 7, 8]);
    assert_eq!(clone_of(&[8, 0, 4], None, PLAIN_APPEARANCE).wears, vec![8, 0, 4]);
}

/// A source with a model has `CopyEquipmentToPaperCreature` (0x007B8950) run on the clone (0x007664E0): the clone
/// is given the source's effects the table marks for the paperdoll, in the source's order.
#[test]
fn create_stage_clone_gives_the_sources_paperdoll_effects() {
    let held = [UNSHOWN_ROW, SHOWN_ROW, UNSHOWN_ROW, SHOWN_ROW];
    let clone = clone_of(&KIT, Some(&held), PLAIN_APPEARANCE);
    assert_eq!(clone.effects, vec![SHOWN_ROW, SHOWN_ROW]);
    assert!(clone_of(&KIT, Some(&[]), PLAIN_APPEARANCE).effects.is_empty());
}

/// A source with no model skips the copy (the tests at 0x007664B7 and 0x007664BB): no effects, whatever it holds
/// would have given, and the clone is dressed all the same.
#[test]
fn create_stage_clone_gives_no_effects_of_a_source_with_no_model() {
    let clone = clone_of(&KIT, None, crate::game::effects::paperdoll::FIRE_CRUST_APPEARANCE);
    assert!(clone.effects.is_empty());
    assert_eq!(clone.wears, vec![0, 1, 4, 6, 7, 8]);
}

/// The copy reads the clone's appearance type, the source's (0x0076633E): the fire crust's appearance keeps the
/// source's row 10 unmarked, another appearance does not; what the clone wears has no say.
#[test]
fn create_stage_clone_chooses_the_effects_by_the_appearance() {
    let held = [crate::game::effects::paperdoll::FIRE_CRUST_ROW, SHOWN_ROW];
    assert_eq!(
        clone_of(
            &KIT,
            Some(&held),
            crate::game::effects::paperdoll::FIRE_CRUST_APPEARANCE
        )
        .effects,
        vec![crate::game::effects::paperdoll::FIRE_CRUST_ROW, SHOWN_ROW]
    );
    assert_eq!(clone_of(&KIT, Some(&held), PLAIN_APPEARANCE).effects, vec![SHOWN_ROW]);
    assert_eq!(clone_of(&[], Some(&held), PLAIN_APPEARANCE).effects, vec![SHOWN_ROW]);
}

/// The mode's look target goes in look-at slot 2 (`PUSH 0x2` at 0x0076646B, `SetLookAtTarget` at 0x00766478) and no
/// other slot is given anything; with no target every slot is empty.
#[test]
fn stage_clone_look_slots_puts_the_target_in_slot_two_alone() {
    let camera = Vec3::new(1.0, 8.0, 2.5);
    assert_eq!(STAGE_CLONE_LOOK_SLOT, 2);
    assert_eq!(stage_clone_look_slots(Some(camera)), [None, None, Some(camera), None]);
    assert_eq!(stage_clone_look_slots(None), [None; 4]);
}

/// The clone's look-at update (`LookAt::Update` 0x006CAD80, from `PartyPickerEntry::Update` 0x00765880) tries the
/// slots `CreateStageClone` left: the camera in slot 2 is aimed at while it is in front of the clone and within the
/// player-select distance, and not from behind or from further.
#[test]
fn a_stage_clones_look_slots_aim_it_at_a_camera_in_front_and_near() {
    use crate::animation::look_at::{Globals, pick};
    let limits = Globals::shipped().slot_limits();
    let eye = Vec3::new(0.0, 0.0, 1.6);
    let forward = Vec3::new(0.0, 1.0, 0.0);
    let camera = Vec3::new(-0.5, 7.75, 2.5);
    assert_eq!(
        pick(eye, forward, stage_clone_look_slots(Some(camera)), limits),
        Some(camera)
    );
    let behind = Vec3::new(-0.5, -7.75, 2.5);
    assert_eq!(pick(eye, forward, stage_clone_look_slots(Some(behind)), limits), None);
    let far = Vec3::new(0.0, 30.0, 1.6);
    assert_eq!(pick(eye, forward, stage_clone_look_slots(Some(far)), limits), None);
    assert_eq!(pick(eye, forward, stage_clone_look_slots(None), limits), None);
}
