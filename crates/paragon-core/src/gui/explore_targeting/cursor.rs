use super::ability::{AimShape, valid_target};
use crate::{math::Vec3, world::World};

/// What the cursor's pick answered, as the aim's cursor reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointed {
    Nothing,
    Object(u32),
    Ground { walkable: bool },
}

/// `GameModeExplore::AimRecordValid` (0x0070F030): the pick's record (+0xD0) is good for the aim. Ground the cursor may
/// walk to (record type 1 with +0x18 set) is good when `target_type` has the ground bit; an object (type 2) when
/// [`valid_target`] takes it; anything else, or no record, is not. A portrait's creature (`portrait`) stands for the
/// cursor object, not the record, so it is never the record's object.
pub fn aim_record_valid(w: &World, target_type: i32, pointed: Pointed, portrait: Option<u32>) -> bool {
    match pointed {
        Pointed::Ground { walkable: true } => target_type & crate::game::combat::ability::TARGET_GROUND != 0,
        Pointed::Object(id) if portrait != Some(id) => valid_target(w, id, target_type),
        _ => false,
    }
}

/// The cursor's name while aiming (0x0070F600, 0x0070F7F0-0x007100E6), the pointer not over the interface: the shape's
/// own where the record is good ([`aim_record_valid`]; a cone's the creature's when there is a cursor object),
/// `target_creatureLock` where only the cursor object is, else the shape's `_invalid`; `_pressed` put on while the
/// select button is held (input 0x4A `Pre_PerformAbility`, button 0xC at 0x006E6773).
pub fn aim_cursor_name(
    w: &World,
    shape: AimShape,
    target_type: i32,
    pointed: Pointed,
    portrait: Option<u32>,
    pressed: bool,
) -> String {
    let record = aim_record_valid(w, target_type, pointed, portrait);
    let object = match pointed {
        Pointed::Object(id) => Some(id),
        _ => None,
    };
    let base = if record {
        match shape {
            AimShape::Creature => "target_creature",
            AimShape::Circle => "target_circle",
            AimShape::Cone if object.is_some() => "target_creature",
            AimShape::Cone => "target_cone",
        }
    } else if object.is_some_and(|id| valid_target(w, id, target_type)) {
        "target_creatureLock"
    } else {
        match shape {
            AimShape::Creature => "target_creature_invalid",
            AimShape::Circle => "target_circle_invalid",
            AimShape::Cone => "target_cone_invalid",
        }
    };
    if pressed {
        format!("{base}_pressed")
    } else {
        base.to_owned()
    }
}

/// The aim's judgement of what is under the cursor, as `MarkAimedArea` (0x00710BD7 to 0x00710C1F) makes it: the cursor
/// object (+0xCC) taken by `AimObjectValid` (0x0070F090, [`valid_target`]), else the pick's record by
/// [`aim_record_valid`] (0x0070F030), both with the aim's target type (`GetAimTargetType` 0x0070ABE0).
pub fn aim_good(w: &World, target_type: i32, cursor: Option<u32>, pointed: Pointed, portrait: Option<u32>) -> bool {
    cursor.is_some_and(|id| valid_target(w, id, target_type)) || aim_record_valid(w, target_type, pointed, portrait)
}

/// What the aim's click picks ([`perform_ability_on_target_under_cursor_message`]): an object, which the ability is
/// used on (its point the zero vector) or the script's event is delivered with (its position, +0x120); or a point on
/// nothing, target -1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CursorPick {
    Object(u32),
    Point(Vec3),
}

/// `GameModeExplore::HandleMessage_PerformAbilityOnTargetUnderCursorMessage` (0x007116C0): what the aim's click picks,
/// which the host then uses (`UseAbility` 0x00711680) or delivers (`DeliverTargetEvent` 0x0070D8D0, then
/// `EndTargeting`).
///
/// - A portrait's creature (`GUITargetedPlayer` 0x00C35FF0) that `GetObjectById` finds decides alone: picked where
///   [`valid_target`] (0x0070D550) takes it for `target_type` (`GetAimTargetType` 0x0070ABE0), else nothing
///   (0x00711703).
/// - Else the cursor object (+0xCC) where `AimObjectValid` (0x0070F090, [`valid_target`]) takes it. The exe goes on to
///   the point after (0x00711800), but the use's or the delivery's end has reset the aim (`ResetAbilityTargeting`
///   0x0070AB60 zeroes the ability +0x40, the request +0x54 and the shape +0x14), so the point is used for nothing.
/// - Else the pick's point (+0xD0), none with nothing under the cursor (0x00711802). A cone's (`shape` 2, 0x00711808)
///   is brought back to `reach` (abi_base `Range`'s ranges.gda `PrimaryRange`, 0x00711841 and 0x00711860) from the
///   caster where its ground distance (`Distance2D` 0x0067A000) is above it (`FCOM`, `TEST AH,5` / `JP` at 0x00711898:
///   not on equal nor on a NaN): the caster's position plus the 3D way to the point made unit (`Vector3::Normalized`
///   0x00451A30) and scaled (`Vector3::Scale3` 0x008D8B00) to the reach (0x0071189D to 0x007118DA). A caster
///   `GetObjectById` does not find: the point as picked (0x00711878). A script's request is never a cone
///   (`BeginScriptTargeting` 0x0070BB70 makes a circle or leaves the creature's shape), so its point is always as
///   picked.
///
/// Left: the handled answer (`MOV AL, 1` at 0x00711745, 0x00711909 and 0x00711937 on every path), which only stops the
/// message being passed on, the host's click being its one binding; the zero vector pushed as an object's point
/// (0x00711713, 0x007117A9), which the host gives as no point and the command reads as zero; the table reads and the
/// second `UseAbility` test after a cursor object's use (0x00711829 to 0x007118EA), which find the aim reset; the
/// `GetObjectById` null at 0x007117E6, which `AimObjectValid` has already refused (0x0070F0A3); the aligned frame and
/// saved registers, the compiler's.
pub fn perform_ability_on_target_under_cursor_message(
    w: &World,
    target_type: i32,
    shape: AimShape,
    caster: u32,
    reach: f32,
    portrait: Option<u32>,
    cursor: Option<u32>,
    point: Option<Vec3>,
) -> Option<CursorPick> {
    if let Some(id) = portrait.filter(|id| w.get(*id).is_some()) {
        return valid_target(w, id, target_type).then_some(CursorPick::Object(id));
    }
    if let Some(id) = cursor.filter(|id| valid_target(w, *id, target_type)) {
        return Some(CursorPick::Object(id));
    }
    let point = point?;
    let from = (shape == AimShape::Cone)
        .then(|| w.place(caster).map(|o| o.position))
        .flatten();
    Some(CursorPick::Point(match from {
        Some(from) if crate::game::combat::perception::distance_2d(point, from) > reach => {
            from + (point - from).normalized() * reach
        }
        _ => point,
    }))
}

/// `GameModeExplore::HandleMessage_PerformAbilityOnPlayerMessage` (0x00711940): the party member `id` (a portrait's)
/// the aim picks, which the host then uses (`UseAbility` 0x00711680, the zero vector its point) or delivers with its
/// position (`DeliverTargetEvent` 0x0070D8D0, then `EndTargeting`). `target_type` is the aim's (`GetAimTargetType`
/// 0x0070ABE0), none with no aim up: the reset aim has neither ability (+0x40) nor request (+0x54), so nothing is done
/// (0x00711981, 0x007119C6). Picked where `ValidTarget` (0x0070D550, [`valid_target`]) takes it, which an id that finds
/// no object it does not (0x00711977: `ValidTarget` refuses a null at 0x0070D555).
///
/// Left: the handled answer (`MOV AL, 1` at 0x007119B4 and 0x007119EB on every path), which only stops the message
/// being passed on, the host's message loop giving it its one branch; the zero vector pushed as the member's point
/// (0x00711983), which the host gives as no point and the command reads as zero; the id read back from the object (+4,
/// 0x00711999 and 0x007119D2), the one `GetObjectById` found it by (0x0071195B); the aligned frame and saved registers,
/// the compiler's.
pub fn perform_ability_on_player_message(w: &World, target_type: Option<i32>, id: u32) -> Option<u32> {
    target_type.filter(|t| valid_target(w, id, *t)).map(|_| id)
}

#[cfg(test)]
#[path = "cursor_tests.rs"]
mod tests;
