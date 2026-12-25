//! Movement tree names and speeds loaded from an appearance row.

use crate::scripting::strings::string_left;
use crate::tables::apr_base;
use crate::world::game::Data;

/// What a female's tree is named past its stem where the install has it (the wide strings at 0x00B0F400, `_fem.anb`,
/// and 0x00B59AD4, `_fem`).
const FEMALE_TREE_SUFFIX: &str = "_fem";
/// A blend tree's extension, the four UTF-16 units `LoadAppearance` cuts off each name (`resize(length - 4)` of the
/// `std::wstring`, 0x00A6B3D7 and 0x00A6B3EC).
const TREE_EXTENSION: &str = ".anb";
/// The gender whose trees are the `_fem` ones (`CMP byte ptr [ESP + 0x60], 0x2` at 0x00A6B403).
const FEMALE: i32 = 2;

/// The value `LoadAppearance` gives each of the seven speeds before it reads them (`FLD1` at 0x00A6B4C6, copied to
/// +0x20..+0x38 by the `MOVSD.REP` at 0x00A6B4FB), which a cell the table lacks leaves: the game speeds' own (their
/// other reader, `GetSpeed` 0x00A63120, keeps [`GET_SPEED_PRESET`](super::super::GET_SPEED_PRESET)), as apr_base's
/// `game_walk_speed` says.
const LOADED_SPEED_PRESET: f32 = 1.0;

/// What `MovementAnimController::LoadAppearance` (0x00A6B2B0) keeps of an appearance's apr_base row: its two movement
/// trees and its seven speeds.
#[derive(Clone, Debug, PartialEq)]
pub struct AppearanceMovement {
    /// The exploring movement tree (+0x140): the `MovementTree` cell less its extension, with `_fem` for a female whose
    /// install has that tree. Empty where the row has none.
    pub movement_tree: String,
    /// The combat movement tree (+0x15C), the `CombatMoveTree` cell the same way: the one `SetCombat` (0x00A6BE40)
    /// swaps in and the strafe leaves are of.
    pub combat_move_tree: String,
    /// The speed the walk cycle covers at its own rate (+0x20, `Anim_WalkSpeed`; `ComputePlayRate` 0x00A6AA70 out of
    /// combat, 0x00A6AAA2).
    pub anim_walk_speed: f32,
    /// The speed the run cycle covers (+0x24, `Anim_RunSpeed`; 0x00A6AAA9).
    pub anim_run_speed: f32,
    /// The speed the strafe leaves cover (+0x28, `Anim_CbtStrFSpeed`; `ComputePlayRate` in combat with the strafe byte
    /// +0x6F set, 0x00A6AA7F).
    pub anim_strafe_speed: f32,
    /// The speed the combat move covers (+0x2C, `Anim_CbtSpeed`; in combat with the strafe byte clear, 0x00A6AA84).
    pub anim_combat_speed: f32,
    /// The walk speed (+0x30, `Game_WalkSpeed`).
    pub walk_speed: f32,
    /// The run speed (+0x34, `Game_RunSpeed`; [`is_run_speed`](super::super::is_run_speed)).
    pub run_speed: f32,
    /// The combat speed (+0x38, `Game_CbtSpeed`).
    pub combat_speed: f32,
}

impl AppearanceMovement {
    /// The exploring movement tree's file (the name with the extension `LoadAppearance` cut off), none where the row
    /// has no such tree.
    pub fn movement_tree_file(&self) -> Option<String> {
        tree_file(&self.movement_tree)
    }

    /// The combat movement tree's file (the name with the extension `LoadAppearance` cut off), none where the row has
    /// no such tree.
    pub fn combat_move_tree_file(&self) -> Option<String> {
        tree_file(&self.combat_move_tree)
    }
}

fn tree_file(stem: &str) -> Option<String> {
    (!stem.is_empty()).then(|| format!("{stem}{TREE_EXTENSION}"))
}

/// `MovementAnimController::LoadAppearance` (0x00A6B2B0): the movement trees and speeds of the apr_base row
/// `appearance` for a creature of `gender`, through apr_base's declarations.
/// - The trees: `MovementTree` into +0x140, then, only where that was found, `CombatMoveTree` into +0x15C (0x00A6B3A3
///   skips the second read). Each name that is not empty loses its last four UTF-16 units, the extension
///   (0x00A6B3D7, 0x00A6B3EC, [`string_left`]), whether or not both were found; a name shorter than that, on which
///   the exe's `resize` throws, is kept whole as `ECString::Left` (0x004C30F0) keeps it. Where both were found and the gender is 2, each takes `_fem` where
///   the install has `<name>_fem.anb` (`ECResMan::ResMan::HasResource` 0x004C5E40, `has_resource`), one tree apart from
///   the other.
/// - The speeds: all seven start at 1 (`FLD1` at 0x00A6B4C6, copied to +0x20..+0x38 by the `MOVSD.REP` at 0x00A6B4FB)
///   and each is then read from its column (`CRules::GetFloat` 0x00A2CC80); a cell the table lacks leaves the 1.
///   Nothing is tested of the value read: a zero or a negative cell is kept.
///
/// Left to the caller, or not Paragon's:
/// - The head's test (0x00A6B2DE): the row already loaded does nothing. This reads the same row to the same answer, so
///   a caller that loads again loses nothing but the combat byte's clear (+0x6C, 0x00A6B502), which Paragon's figure
///   starts with (its exploring stance).
/// - The lean and incline controllers (+0x14, +0x18) deleted and, where the row is in the table (`CRules::FindRow`
///   0x00A2CD40), made anew (`LeanController` 0x00A6DE80, `InclineController` 0x00A6DD60): the walker's lean is the
///   controller's own field, reset where a figure is built again.
/// - The movement tree's own weight sent to 0 at 4 a second (slot +0x88 of the model's animation at +0x10, with the
///   current tree's name +0x178; `ActivateTree` 0x00A69CC0 is the same slot with weight 1): Paragon keeps no weight of
///   the tree itself, only its leaves' (`movement_controller::MovementController::weights`).
/// - A row loaded over another whose tree column is not found keeps the earlier row's name, cut by four units
///   again: here a column not found is an empty name, the first load's.
pub fn load_appearance(
    tables: &dyn Data,
    appearance: i32,
    gender: i32,
    has_resource: &dyn Fn(&str) -> bool,
) -> AppearanceMovement {
    let movement = apr_base::movement_tree(tables, appearance);
    let combat = movement
        .as_ref()
        .and_then(|_| apr_base::combat_move_tree(tables, appearance));
    let both = combat.is_some();
    let named = |cell: Option<String>| {
        let cell = cell.unwrap_or_default();
        let mut name = string_left(&cell, cell.encode_utf16().count() as i32 - TREE_EXTENSION.len() as i32);
        let stem_end = name.len();
        if both && gender == FEMALE {
            name.push_str(FEMALE_TREE_SUFFIX);
            let female_end = name.len();
            name.push_str(TREE_EXTENSION);
            let end = if has_resource(&name) { female_end } else { stem_end };
            name.truncate(end);
        }
        name
    };
    let game_speed = |speed: Option<f32>| speed.unwrap_or(LOADED_SPEED_PRESET);
    AppearanceMovement {
        movement_tree: named(movement),
        combat_move_tree: named(combat),
        anim_walk_speed: apr_base::anim_walk_speed(tables, appearance),
        anim_run_speed: apr_base::anim_run_speed(tables, appearance),
        anim_strafe_speed: apr_base::anim_cbt_str_f_speed(tables, appearance),
        anim_combat_speed: apr_base::anim_cbt_speed(tables, appearance),
        walk_speed: game_speed(apr_base::game_walk_speed(tables, appearance)),
        run_speed: game_speed(apr_base::game_run_speed(tables, appearance)),
        combat_speed: game_speed(apr_base::game_cbt_speed(tables, appearance)),
    }
}
