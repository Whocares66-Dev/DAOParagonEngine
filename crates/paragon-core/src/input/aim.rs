//! The aim: an ability, or a script's request, waiting for the player to point at its target (`CursorTarget`, the
//! static `g_abilityTargeting` 0x00C35F60 the explore and combat modes share; #340).
//!
//! What happens, in order:
//!
//! 1. **It begins** where the player's order to use an ability found no target (`BeginTargeting` 0x0070BA30, from
//!    `PerformAbilityMessage` 0x00711B50), or where a script asked for one (`BeginScriptTargeting` 0x0070BB70, from
//!    `RequestTarget` 0x00664840). Either replaces the aim that was up (`ResetAbilityTargeting` 0x0070AB60 first). The
//!    ability's aim keeps the ability, its item, its `TargetType` and its caster, and takes its shape and size from its
//!    row; a script's keeps the request and has no ability and no caster.
//! 2. **While it lasts** the explore mode judges what is under the cursor against its target type (the cursor's group,
//!    its name, the mark on the ground: explore.rs and core's `gui::explore_targeting`), and its update ends it when
//!    the caster is no longer the controlled creature or can no longer use the ability (`CheckTargeting` 0x00711E80).
//! 3. **It ends** on a use (`UseAbility` 0x00711680), a cancel (`CancelAbilityTargetingMessage` 0x00711AC0: Escape, or
//!    the act button's release), the checks above, or the explore mode left for any mode but explore or combat
//!    (`GameModeExplore::Leave` 0x00711480). Every end sets the interface's cursor to "standard" (`EndTargeting`
//!    0x007113F0), which the host takes before the mode's own cursor ([`CursorTarget::take_ended_cursor`]).

use crate::gui::explore_targeting::{AimShape, ScriptTarget, ability_target_shape};
use crate::scripting::value::OBJECT_INVALID;

/// The worksheets the aim's numbers are read from (m2da_base): abi_base, vfx_persistent and ranges.gda.
const ABILITIES: i32 = 1;
const PERSISTENT: i32 = 96;
const RANGES: i32 = 134;

/// The size and length an aim takes where its row gives 0 (`UpdateAim` 0x00710F80: a radius or length of 0 is taken as
/// 10, the mark's model drawn at scale 1).
const DEFAULT_AIM_SIZE: f32 = 10.0;

/// An ability, or a script's request, waiting for its target (`g_abilityTargeting` while its targeting attribute is
/// set).
#[derive(Clone, Debug, PartialEq)]
pub struct Aim {
    /// The ability (+0x40); 0 for a script's request.
    pub ability: i32,
    /// The item it is used from (+0x48), `OBJECT_INVALID` for none.
    pub item: u32,
    /// Its `TargetType` (+0x4C), or the script's mask (+0x54): what a pick is judged by (`GetAimTargetType`
    /// 0x0070ABE0).
    pub target_type: i32,
    /// Who uses it (+0x50), `OBJECT_INVALID` for a script's request.
    pub caster: u32,
    pub shape: AimShape,
    /// A circle's radius or a cone's angle in degrees (0x00C35F78), and a cone's length (0x00C35F7C).
    pub size: f32,
    pub length: f32,
    /// The mark's model scale (`UpdateAim`'s local_58: the radius or length over 10).
    pub scale: f32,
    /// The ability's reach (its `Range`'s `PrimaryRange`); 0 for a script's request, which is never out of reach.
    pub reach: f32,
    /// Counts the aims begun, so a new one makes its mark anew (0x00C35E74, set by each `PerformAbility`).
    pub generation: u32,
    /// A script's request for a target in place of an ability: the pick is delivered to the script as an event.
    pub script: Option<ScriptTarget>,
}

/// The aim the world keeps (`CursorTarget`): the one up, if any, and the cursor its last end set.
#[derive(Clone, Debug, Default)]
pub struct CursorTarget {
    aim: Option<Aim>,
    generation: u32,
    /// The cursor an end set (`EndTargeting` 0x00711455), not yet given to the interface.
    ended_cursor: Option<&'static str>,
}

impl CursorTarget {
    /// `IsInTargetingMode` (0x0070B4E0): an ability or a script's request waits for its target.
    pub fn is_in_targeting_mode(&self) -> bool {
        self.aim.is_some()
    }

    /// The aim up.
    pub fn aim(&self) -> Option<&Aim> {
        self.aim.as_ref()
    }

    /// `GetAimTargetType` (0x0070ABE0): the aimed ability's TargetType or the script request's mask; 0 with no aim
    /// (`ResetAbilityTargeting` 0x0070AB60 clears both).
    pub fn aim_target_type(&self) -> i32 {
        self.aim.as_ref().map_or(0, |aim| aim.target_type)
    }

    /// `BeginTargeting` (0x0070BA30) and the shape and area the order then sets (0x00711E0D, `UpdateAim`'s numbers),
    /// the ability's row read through `cell(worksheet, row, column)`. With the option at `ClientOptions` +0x614 set it
    /// shows "Target Required" and begins nothing (0x0070BA69, `Interface::refuses_targeting`), the aim up staying as
    /// it was.
    ///
    /// The shape is a circle where `AOE_Idx` is above 0 (its radius `vfx_persistent`'s `Radius`), else `AOE_Type`'s (a
    /// circle of `AOE_Param1`, a cone of angle `AOE_Param1` and length `AOE_Param2`, a creature); a size of 0 is taken
    /// as [`DEFAULT_AIM_SIZE`]. The reach is the ability's `Range` row's `PrimaryRange`.
    pub fn begin_targeting(
        &mut self,
        interface: &mut crate::gui::Interface,
        cell: &dyn Fn(i32, i32, &str) -> Option<f32>,
        ability: i32,
        caster: u32,
        item: u32,
        target_type: i32,
    ) {
        if interface.refuses_targeting() {
            return;
        }
        let int = |column: &str| cell(ABILITIES, ability, column).map_or(0, |n| n as i32);
        let float = |column: &str| cell(ABILITIES, ability, column).unwrap_or(0.0);
        let idx = int("AOE_Idx");
        let shape = ability_target_shape(idx, int("AOE_Type"));
        let (size, length) = match shape {
            AimShape::Circle if idx > 0 => (cell(PERSISTENT, idx, "Radius").unwrap_or(0.0), 0.0),
            AimShape::Circle => (float("AOE_Param1"), 0.0),
            AimShape::Cone => (float("AOE_Param1"), float("AOE_Param2")),
            AimShape::Creature => (DEFAULT_AIM_SIZE, DEFAULT_AIM_SIZE),
        };
        let scale = match shape {
            AimShape::Cone => length / DEFAULT_AIM_SIZE,
            AimShape::Circle => size / DEFAULT_AIM_SIZE,
            AimShape::Creature => 1.0,
        };
        let reach = cell(RANGES, int("Range"), "PrimaryRange").unwrap_or(0.0);
        self.begin(Aim {
            ability,
            item,
            target_type,
            caster,
            reach,
            script: None,
            ..sized(shape, size, length, scale)
        });
    }

    /// `BeginScriptTargeting` (0x0070BB70): the aim of a script's `RequestTarget`, judged by the script's own
    /// target-type mask. Its shape, size and length are the request's ([`ScriptTarget::begin_script_targeting`]); a
    /// size of 0 is taken as [`DEFAULT_AIM_SIZE`] as an ability's is. No caster (the reset leaves +0x50 at -1) and no
    /// reach (with no ability the reach is not computed, 0x0071105B, 0x007110E9). The item (+0x48), which neither the
    /// reset nor this writes, is read only by `UseAbility`, which a script's pick does not reach: none here.
    pub fn begin_script_targeting(&mut self, request: ScriptTarget) {
        let (shape, size, length) = request.begin_script_targeting();
        self.begin(Aim {
            ability: 0,
            item: OBJECT_INVALID,
            target_type: request.target_type,
            caster: OBJECT_INVALID,
            reach: 0.0,
            script: Some(request),
            ..sized(shape, size, length, size / DEFAULT_AIM_SIZE)
        });
    }

    /// The aim put up in place of any other (`ResetAbilityTargeting` 0x0070AB60, then the attribute set), a new one.
    fn begin(&mut self, aim: Aim) {
        self.generation = self.generation.wrapping_add(1);
        self.aim = Some(Aim {
            generation: self.generation,
            ..aim
        });
    }

    /// `EndTargeting` (0x007113F0): no aim up, and the "standard" cursor set for the interface, whether or not an aim
    /// was.
    pub fn end(&mut self) {
        self.ended_cursor = Some(crate::gui::explore_targeting::end_targeting(&mut self.aim));
    }

    /// `CancelAbilityTargetingMessage` (0x00711AC0): the aim ended; the interface sound it plays, as `sound_gui`'s row
    /// and column.
    pub fn cancel(&mut self) -> (i32, &'static str) {
        let cancelled = crate::gui::explore_targeting::handle_message_cancel_ability_targeting_message(&mut self.aim);
        self.ended_cursor = Some(cancelled.cursor);
        cancelled.sound
    }

    /// The cursor an end set since the last call (0x00711455), taken.
    pub fn take_ended_cursor(&mut self) -> Option<&'static str> {
        self.ended_cursor.take()
    }

    /// The aim taken out for a rule that ends it while it runs on the world (`UseAbility`, `CheckTargeting`), to be
    /// given back with [`Self::put_back`].
    pub(crate) fn take(&mut self) -> Option<Aim> {
        self.aim.take()
    }

    /// The aim as the rule left it, and the cursor its end set, if it ended the aim.
    pub(crate) fn put_back(&mut self, aim: Option<Aim>, ended_cursor: Option<&'static str>) {
        self.aim = aim;
        if ended_cursor.is_some() {
            self.ended_cursor = ended_cursor;
        }
    }
}

/// An aim of `shape`, its size, length and the mark's scale; where the scale is 0, the size and length
/// [`DEFAULT_AIM_SIZE`] and the scale 1 (`UpdateAim` 0x00710F80).
fn sized(shape: AimShape, size: f32, length: f32, scale: f32) -> Aim {
    let (size, length, scale) = if scale == 0.0 {
        (DEFAULT_AIM_SIZE, DEFAULT_AIM_SIZE, 1.0)
    } else {
        (size, length, scale)
    };
    Aim {
        ability: 0,
        item: OBJECT_INVALID,
        target_type: 0,
        caster: OBJECT_INVALID,
        shape,
        size,
        length,
        scale,
        reach: 0.0,
        generation: 0,
        script: None,
    }
}

/// `GameModeExplore::CheckTargeting` (0x00711E80, at the head of the explore mode's update): an ability's aim ends
/// where the controlled creature is not its caster or the caster can no longer use it (core's
/// [`crate::gui::explore_targeting::check_targeting`], `CanUseAbility` asked with the install's tables `f` carries); a
/// script's request is left alone.
pub fn check_targeting(f: &mut crate::scripting::commands::Functions<'_>) {
    let mut aim = f.game.world.input_mut().aim.take();
    let ended = crate::gui::explore_targeting::check_targeting(f, &mut aim, |aim: &Aim| (aim.caster, aim.ability));
    f.game.world.input_mut().aim.put_back(aim, ended);
}

impl crate::input::InputState {
    /// A script's `RequestTarget` (`Interface::request_target`, 0x00664840) begun as the aim (`BeginScriptTargeting`
    /// 0x0070BB70): the request taken from the interface.
    pub fn begin_requested_targeting(&mut self, interface: &mut crate::gui::Interface) {
        if let Some(request) = interface.target_request.take() {
            self.aim.begin_script_targeting(request);
        }
    }
}

/// `GameModeExplore::UseAbility` (0x00711680): the order given on `target` or at `point` (`Orders::UseAbility`
/// 0x007F6690), then the aim ended whatever the order did (core's
/// [`crate::gui::explore_actions::game_mode_explore_use_ability`]).
pub fn use_ability(
    f: &mut crate::scripting::commands::Functions<'_>,
    ability: i32,
    caster: u32,
    item: u32,
    target: u32,
    point: Option<crate::math::Vec3>,
) -> crate::gui::explore_actions::AbilityOrder {
    let mut aim = f.game.world.input_mut().aim.take();
    let (order, cursor) =
        crate::gui::explore_actions::game_mode_explore_use_ability(f, &mut aim, ability, caster, item, target, point);
    f.game.world.input_mut().aim.put_back(aim, Some(cursor));
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TargetType's ground bit (0x0070F030 tests it at 0x0070F051).
    const TARGET_GROUND: i32 = 0x20;
    /// Fixture: an ability row.
    const ABILITY: i32 = 7;
    /// Fixture: an aim's size.
    const SIZE: f32 = 10.0;
    /// Fixture: the caster, the item and the ability's TargetType given to BeginTargeting.
    const CASTER: u32 = 11;
    const ITEM: u32 = 12;
    const TARGET_TYPE: i32 = 4;
    /// Fixture: a script's request object ids and its event number.
    const CALLER: u32 = 21;
    const RECEIVER: u32 = 22;
    const EVENT: i32 = 1001;

    /// Tables with no cell at all.
    fn no_cells(_: i32, _: i32, _: &str) -> Option<f32> {
        None
    }

    /// A script's RequestTarget of radius `size`, with its own ids, event and string.
    fn request_of(size: f32) -> ScriptTarget {
        ScriptTarget {
            target_type: TARGET_GROUND,
            event: EVENT,
            caller: CALLER,
            receiver: RECEIVER,
            text: "tag".to_string(),
            size,
        }
    }

    /// An ability's aim begun with `TARGET_TYPE`.
    fn ability_aim(targeting: &mut CursorTarget) {
        let mut interface = crate::gui::Interface::default();
        targeting.begin_targeting(&mut interface, &no_cells, ABILITY, CASTER, ITEM, TARGET_TYPE);
    }

    /// A cone 35 degrees wide and 10 long along +x: ahead inside, beside and behind not, a large disc at its edge met
    /// (what the aim's mark takes in, 0x004EB3B0).
    #[test]
    fn a_cone_takes_what_is_between_its_edges_or_meets_them() {
        let in_cone = |q: [f32; 3], r: f32| {
            crate::world::objects::shapes::in_cone_2d(
                crate::math::Vec3::from_array(q),
                r,
                crate::math::Vec3::ZERO,
                crate::math::Vec3::from_array([1.0, 0.0, 0.0]),
                35.0,
                10.0,
            )
        };
        assert!(in_cone([5.0, 0.5, 0.0], 0.0));
        assert!(!in_cone([5.0, 3.0, 0.0], 0.0));
        assert!(!in_cone([-5.0, 0.0, 0.0], 0.0));
        assert!(!in_cone([11.0, 0.0, 0.0], 0.0));
        assert!(in_cone([5.0, 3.0, 0.0], 1.5));
    }

    /// `ResetAbilityTargeting` (0x0070AB60, from `EndTargeting` 0x007113F0) leaves no aim up: no ability's, no caster,
    /// no script's request, and `GetAimTargetType` (0x0070ABE0) answers 0; an aim begun after carries only its own.
    #[test]
    fn an_end_leaves_nothing_of_the_aim_for_the_next() {
        let mut targeting = CursorTarget::default();
        ability_aim(&mut targeting);
        assert!(targeting.is_in_targeting_mode());
        targeting.end();
        assert!(!targeting.is_in_targeting_mode());
        assert_eq!(targeting.aim_target_type(), 0);
        targeting.begin_script_targeting(request_of(0.0));
        let aim = targeting.aim().unwrap();
        assert_eq!(
            (aim.ability, aim.caster, aim.target_type),
            (0, OBJECT_INVALID, TARGET_GROUND)
        );
        targeting.end();
        ability_aim(&mut targeting);
        let aim = targeting.aim().unwrap();
        assert!(aim.script.is_none());
        assert_eq!((aim.ability, aim.target_type), (ABILITY, TARGET_TYPE));
    }

    /// `BeginScriptTargeting` (0x0070BB70) resets first (0x0070BBA0) and `BeginTargeting` (0x0070BA30) too
    /// (0x0070BAC6): either replaces the other's aim wholly, a new aim (a new mark), and `GetAimTargetType` answers the
    /// new one's.
    #[test]
    fn a_new_aim_replaces_the_one_up_wholly() {
        let mut targeting = CursorTarget::default();
        ability_aim(&mut targeting);
        let before = targeting.aim().unwrap().generation;
        targeting.begin_script_targeting(request_of(SIZE));
        let aim = targeting.aim().unwrap();
        assert_eq!((aim.ability, aim.target_type), (0, TARGET_GROUND));
        assert!(aim.script.is_some());
        assert_ne!(aim.generation, before);
        assert_eq!(targeting.aim_target_type(), TARGET_GROUND);
        let before = targeting.aim().unwrap().generation;
        ability_aim(&mut targeting);
        let aim = targeting.aim().unwrap();
        assert!(aim.script.is_none());
        assert_ne!(aim.generation, before);
        assert_eq!(targeting.aim_target_type(), TARGET_TYPE);
    }

    /// 0x0070BB70 keeps the request whole (the mask +0x54, the event +0x5C, the caller +0x60, the receiver +0x64, the
    /// string +0x68) and writes neither the ability (+0x40) nor the caster (+0x50): whoever asked, the aim has neither.
    #[test]
    fn a_scripts_aim_keeps_the_request_and_has_no_ability_or_caster() {
        let mut targeting = CursorTarget::default();
        targeting.begin_script_targeting(request_of(SIZE));
        let aim = targeting.aim().unwrap();
        assert_eq!(aim.script.as_ref(), Some(&request_of(SIZE)));
        assert_eq!(aim.target_type, TARGET_GROUND);
        assert_eq!((aim.ability, aim.caster), (0, OBJECT_INVALID));
    }

    /// 0x0070BB70: the size is the request's radius (0x0070BBEF) and the length 0 (0x0070BBF7); a circle where the
    /// radius does not compare equal to 0, a NaN among them (the JNP at 0x0070BC04); a radius of 0 keeps the creature's
    /// shape.
    #[test]
    fn a_scripts_aim_is_a_circle_of_its_radius_unless_the_radius_is_0() {
        let aim_of = |size: f32| {
            let mut targeting = CursorTarget::default();
            targeting.begin_script_targeting(request_of(size));
            targeting.aim().cloned().unwrap()
        };
        let six = aim_of(6.0);
        assert_eq!((six.shape, six.size, six.length), (AimShape::Circle, 6.0, 0.0));
        assert_eq!(aim_of(f32::NAN).shape, AimShape::Circle);
        assert_eq!(aim_of(0.0).shape, AimShape::Creature);
    }

    /// `EndTargeting` (0x00711427-0x00711455): each end sets the interface's cursor to "standard", even with no aim up,
    /// handed over once; a new aim's reset (0x0070AB60) sets none.
    #[test]
    fn every_end_sets_the_standard_cursor_once() {
        let mut targeting = CursorTarget::default();
        let standard = Some(crate::input::cursor::STANDARD);
        assert_eq!(targeting.take_ended_cursor(), None);
        targeting.begin_script_targeting(request_of(SIZE));
        ability_aim(&mut targeting);
        assert_eq!(targeting.take_ended_cursor(), None, "a reset is no end");
        targeting.end();
        assert_eq!(targeting.take_ended_cursor(), standard);
        assert_eq!(targeting.take_ended_cursor(), None);
        targeting.end();
        assert_eq!(
            targeting.take_ended_cursor(),
            standard,
            "no aim up: the cursor is still set"
        );
    }

    /// `BeginTargeting` (0x0070BA30, the JZ at 0x0070BA69 not taken): with `ClientOptions` +0x614 set it shows "Target
    /// Required" and returns before the reset (0x0070BAC6), so the aim up stays; with it clear nothing is shown and the
    /// aim keeps the ability, its TargetType, the caster and the item as given (0x0070BAE2-0x0070BB1C).
    #[test]
    fn the_target_required_option_refuses_the_aim_and_keeps_the_one_up() {
        let mut refusing = crate::gui::Interface {
            target_required: true,
            ..Default::default()
        };
        let mut targeting = CursorTarget::default();
        targeting.begin_script_targeting(request_of(SIZE));
        targeting.begin_targeting(&mut refusing, &no_cells, ABILITY, CASTER, ITEM, TARGET_TYPE);
        assert!(targeting.aim().unwrap().script.is_some(), "the earlier aim stays");
        assert_eq!(refusing.floaties.len(), 1, "\"Target Required\" shown");
        let mut interface = crate::gui::Interface::default();
        targeting.begin_targeting(&mut interface, &no_cells, ABILITY, CASTER, ITEM, TARGET_TYPE);
        let aim = targeting.aim().unwrap();
        assert_eq!(
            (aim.ability, aim.caster, aim.item, aim.target_type),
            (ABILITY, CASTER, ITEM, TARGET_TYPE)
        );
        assert!(interface.floaties.is_empty());
    }

    /// `UpdateAim` (0x00710F80): an ability's circle is its `vfx_persistent` radius where `AOE_Idx` is above 0, a cone
    /// its `AOE_Param1` and `AOE_Param2`, the mark's scale the radius or length over 10; a row of zeroes is taken as
    /// 10, scale 1; the reach is its range's `PrimaryRange`.
    #[test]
    fn an_abilitys_aim_is_sized_from_its_row() {
        let begun = |cells: &dyn Fn(i32, i32, &str) -> Option<f32>| {
            let mut targeting = CursorTarget::default();
            targeting.begin_targeting(
                &mut crate::gui::Interface::default(),
                cells,
                ABILITY,
                CASTER,
                ITEM,
                TARGET_TYPE,
            );
            targeting.aim().cloned().unwrap()
        };
        let circle = begun(&|sheet, row, column| match (sheet, row, column) {
            (ABILITIES, ABILITY, "AOE_Idx") => Some(3.0),
            (PERSISTENT, 3, "Radius") => Some(5.0),
            (ABILITIES, ABILITY, "Range") => Some(2.0),
            (RANGES, 2, "PrimaryRange") => Some(30.0),
            _ => None,
        });
        assert_eq!(
            (circle.shape, circle.size, circle.scale, circle.reach),
            (AimShape::Circle, 5.0, 0.5, 30.0)
        );
        let cone = begun(&|sheet, _, column| match (sheet, column) {
            (ABILITIES, "AOE_Type") => Some(2.0),
            (ABILITIES, "AOE_Param1") => Some(35.0),
            (ABILITIES, "AOE_Param2") => Some(8.0),
            _ => None,
        });
        assert_eq!(
            (cone.shape, cone.size, cone.length, cone.scale),
            (AimShape::Cone, 35.0, 8.0, 0.8)
        );
        let empty = begun(&|sheet, _, column| (sheet == ABILITIES && column == "AOE_Type").then_some(1.0));
        assert_eq!((empty.size, empty.length, empty.scale), (10.0, 10.0, 1.0));
    }
}
