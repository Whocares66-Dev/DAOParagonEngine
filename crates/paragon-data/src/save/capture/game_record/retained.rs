//! Preserve the stored values of records that still represent the same state.

use crate::save::savecommand;
use paragon_formats::save::{DataArrays, Save, SavedArea, SavedCommand, SavedCreature, SavedPlaceable, SavedSubaction};

fn keep_by_id<T>(items: &mut [T], before: &[T], id: fn(&T) -> Option<u32>, mut apply: impl FnMut(&mut T, &T)) {
    for item in items {
        let Some(item_id) = id(item) else { continue };
        if let Some(b) = before.iter().find(|b| id(b) == Some(item_id)) {
            apply(item, b);
        }
    }
}

/// An object that has not moved keeps the pose the file stored. The script world holds a facing in degrees and a
/// position as `f32`, from which the quaternion and the vector are made again, a few units in the last place off the
/// file's: within [`POSE_EPSILON`] the stored bits are written back, so a save with no play gives back what it read
/// (#373).
const POSE_EPSILON: f32 = 1e-4;

/// `value` given back the file's `before` where it is within [`POSE_EPSILON`] of it.
fn keep_near<const N: usize>(value: &mut [f32; N], before: [f32; N]) {
    if near(value, &before) {
        *value = before;
    }
}

fn keep_opt_near<const N: usize>(value: &mut Option<[f32; N]>, before: Option<[f32; N]>) {
    if let (Some(v), Some(b)) = (value.as_mut(), before) {
        keep_near(v, b);
    }
}

fn near<const N: usize>(a: &[f32; N], b: &[f32; N]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON)
}

fn keep_pose(
    position: &mut Option<[f32; 3]>,
    orientation: &mut Option<[f32; 4]>,
    before: (Option<[f32; 3]>, Option<[f32; 4]>),
) {
    keep_opt_near(position, before.0);
    // The quaternion is the exe's own rule (`Place::saved_rotation`, `CCObject::SaveToStruct` 0x00697EE0), its tilt and
    // a placeable's roll included: only its rounding is put back.
    keep_opt_near(orientation, before.1);
}

/// The vectors of a command's data (a move's target, a turn's direction) are made again from the script world's place
/// and facing, a unit in the last place off the file's: within [`POSE_EPSILON`] the stored ones stay.
fn keep_vectors(data: &mut DataArrays, before: &DataArrays) {
    if data.vectors.len() == before.vectors.len() && data.vectors.iter().zip(&before.vectors).all(|(a, b)| near(a, b)) {
        data.vectors.copy_from_slice(&before.vectors);
    }
}

/// A creature's, placeable's or trigger's commands: the vectors of those that are the file's still.
fn command_values(
    (current, queue, subs): (
        &mut Option<SavedCommand>,
        &mut [SavedCommand],
        &mut Option<Vec<SavedSubaction>>,
    ),
    (b_current, b_queue, b_subs): (&Option<SavedCommand>, &[SavedCommand], &Option<Vec<SavedSubaction>>),
) {
    // A command the world still holds as the file's restores to is written as the file has it: the data arrays of a
    // command are re-made in one shape per kind (`saved_from_command`), which a file's of another shape (a
    // play-animation of 6 ints, a floats array of 4) does not have. It is the file's when both translate to the same
    // command.
    let keep = |c: &mut SavedCommand, b: &SavedCommand| {
        if c.kind == b.kind {
            keep_vectors(&mut c.data, &b.data);
            if *c == savecommand::saved_from_command(&savecommand::command_from_saved(b)) {
                c.clone_from(b);
            }
        }
    };
    for (c, b) in current.iter_mut().zip(b_current).chain(queue.iter_mut().zip(b_queue)) {
        keep(c, b);
    }
    if let (Some(c), Some(b)) = (subs, b_subs) {
        for (c, b) in c.iter_mut().zip(b) {
            if c.kind == b.kind {
                keep_vectors(&mut c.data, &b.data);
                if c == b {
                    c.clone_from(b);
                }
            }
        }
    }
}

/// A creature's pose and commands, those that are the file's still as the file has them.
fn keep_creature(c: &mut SavedCreature, b: &SavedCreature) {
    keep_pose(&mut c.position, &mut c.orientation, (b.position, b.orientation));
    command_values(
        (&mut c.current_command, &mut c.commands, &mut c.current_subactions),
        (&b.current_command, &b.commands, &b.current_subactions),
    );
}

fn keep_placeable(p: &mut SavedPlaceable, b: &SavedPlaceable) {
    keep_pose(&mut p.position, &mut p.orientation, (b.position, b.orientation));
    command_values(
        (&mut p.current_command, &mut p.commands, &mut p.current_subactions),
        (&b.current_command, &b.commands, &b.current_subactions),
    );
}

pub(super) fn keep_game_records(save: &mut Save, base: &Save) {
    if let (Some(h), Some(bh)) = (&mut save.hero, &base.hero) {
        keep_party_creature(h, bh);
    }
    if let (Some(p), Some(bp)) = (&mut save.party, &base.party) {
        keep_by_id(&mut p.pool, &bp.pool, |c| c.id, keep_party_creature);
    }
    let entry = &mut save.campaign;
    let before = &base.campaign;
    if entry.entry_area.eq_ignore_ascii_case(&before.entry_area) {
        keep_near(&mut entry.entry_position, before.entry_position);
        keep_near(&mut entry.entry_orientation, before.entry_orientation);
    }
}

fn keep_party_creature(c: &mut SavedCreature, b: &SavedCreature) {
    keep_creature(c, b);
    // An imported creature's module history stands as the file had it.
    c.module_names.clone_from(&b.module_names);
    c.module_overrides.clone_from(&b.module_overrides);
    c.minimized_skill_headers.clone_from(&b.minimized_skill_headers);
    c.minimized_talent_headers.clone_from(&b.minimized_talent_headers);
    // The loaded portrait camera rides along into `.das` re-saves (`ApplySavedPortraitSettings` 0x006ADA50).
    if b.portrait.is_some() {
        c.portrait = b.portrait;
    }
}

pub(super) fn keep_area_poses(a: &mut SavedArea, b: &SavedArea) {
    keep_by_id(&mut a.creatures, &b.creatures, |c| c.id, keep_creature);
    keep_by_id(&mut a.placeables, &b.placeables, |p| p.id, keep_placeable);
    keep_by_id(
        &mut a.stores,
        &b.stores,
        |s| s.id,
        |s, b| keep_opt_near(&mut s.position, b.position),
    );
    keep_by_id(
        &mut a.waypoints,
        &b.waypoints,
        |w| w.id,
        |w, b| keep_pose(&mut w.position, &mut w.orientation, (b.position, b.orientation)),
    );
}
