//! Who a tag names: a line's speaker, its listener, the objects its switches act on, and a cut's actors.
//!
//! A conversation's lines name their speaker and listener by tag, as the toolset writes them: `OWNER`, `PLAYER`, a party
//! member as `HENCH:<tag>` or by place, or any object's tag. The one resolver (`Conversation::ResolveObjectTag`
//! 0x007F2D80, which the cutscene's `CutscenePlayer::ResolveTag` 0x007CD0A0 calls too) turns a tag into an object, in this
//! order: the owner, the party's leader, a party member, else the nearest object of that tag in the owner's area
//! (`CCObject::FindNearestByTag` 0x006973B0). A speaker no tag finds is the owner (`LineSpeaker` 0x007F0210); a listener no
//! tag finds is the conversation's other party (`LineListener` 0x007F02F0).

use crate::world::World;

/// `CCObject::FindNearestByTag` (0x006973B0) with no distance limit (0.0: the limit flag cleared at 0x00697418): of the
/// objects in `reference`'s area whose tag is `tag` exactly (case and all), active ones (`IsActive`, slot 0x6C of +0x70,
/// 0x00697531) or any with `include_inactive`, the nearest to `reference` in 3D (x, y and z of +0x120), the reference itself
/// not left out. The walk is the area's list (+0x690: `GetFirstObjectId` 0x0067CC00, `GetNextObjectId` 0x0067CC80), in its
/// order ([`crate::world::World::objects_by_x`]: by current x, a later joiner before an equal x); a later one at the same
/// distance replaces the one found (`best < d` skips it, `fcompp; test ah, 1` at 0x00697613), so of two at one place the
/// earlier joiner is found. None for an empty tag (0x0069748C) or a reference with no area ([`World::area`], `CCObject::Area`
/// 0x00695180 answering 0: `JZ` at 0x0069742F to the same `return -1`), its area id naming nothing or no area included.
pub fn find_nearest_by_tag(world: &World, reference: u32, tag: &str, include_inactive: bool) -> Option<u32> {
    let from = world.place(reference)?;
    let area = world.area(reference)?;
    if tag.is_empty() {
        return None;
    }
    // 0x00697564: `operator==(obj+0xB8, FUN_004c3bc0(tag))`; the empty test above (0x0069748C) is on the tag as given.
    let filtered = filter_tag(tag);
    let mut best: Option<(f32, u32)> = None;
    for (o, at) in world
        .objects_by_x(area)
        .into_iter()
        .filter_map(|id| world.get(id).zip(world.place(id)))
    {
        let active = world.activity(o.id).is_some_and(|a| a.is_active());
        if o.tag != filtered || !(active || include_inactive) {
            continue;
        }
        let d = at.position.distance(from.position);
        if best.is_none_or(|(b, _)| b >= d) {
            best = Some((d, o.id));
        }
    }
    best.map(|(_, id)| id)
}

/// The tag that names the party's leader, compared exactly (`operator==` against the string at 0xB24698, 0x007F2DDF).
pub const PLAYER_TAG: &str = "PLAYER";

/// `Conversation::ResolveObjectTag` (0x007F2D80), the one resolver of a line's speaker (0x007F0210, includeInactive 0), its
/// listener (0x007F02F0) and its switches (0x007F0620, includeInactive 1), every comparison exact:
/// - `OWNER`: the conversation's owner; `PLAYER`: the party's leader (party +0x1E8, so the city gates' reserve answers for the
///   hero it stands in for, #297);
/// - ten units or more beginning `HENCH`: through the active party in its order (+0x234, [`crate::game::party::membership::members`]):
///   `HENCH:<tag>` is the first member from index 1 (the leader at 0 passed over) whose tag is `<tag>`; any other (the toolset's
///   `HENCHMAN_<n>`) the member at index `<n>` unless it is the owner (none then), the number read from the tenth unit on
///   (`ForScript_StringToInt`, 0 for none);
/// - anything else: the nearest object of the tag to the owner, a creature (`GetCreatureById`), else to the leader
///   ([`find_nearest_by_tag`]), none where neither is one.
///
/// None is the engine's -1. This is the resolver as a conversation's line asks it, with no index
/// ([`resolve_object_tag_at`] with 0).
pub fn resolve_object_tag(world: &World, tag: &str, owner: u32, include_inactive: bool) -> Option<u32> {
    resolve_object_tag_at(world, tag, owner, include_inactive, 0)
}

/// `Conversation::ResolveObjectTag` (0x007F2D80) with its `index` argument (the fourth, `[ESP + 0x58]` at 0x007F2F11), which
/// a cut's player alone gives ([`crate::conversation::cutscene::player::resolve_tag`], 0x007CD0A0): for a tag of ten units or more
/// beginning `HENCH` with no `:` after it, a non-zero `index` is the party member's place (`TEST EDI, EDI; JNZ` at 0x007F2F15
/// jumps past the substr and StringToInt of the tag's digits); 0 parses them. No other branch looks at it.
pub fn resolve_object_tag_at(
    world: &World,
    tag: &str,
    owner: u32,
    include_inactive: bool,
    index: usize,
) -> Option<u32> {
    if tag == "OWNER" {
        return Some(owner);
    }
    if tag == PLAYER_TAG {
        return Some(crate::game::party::membership::leader(world.party_state()));
    }
    let units: Vec<u16> = tag.encode_utf16().collect();
    // ResolveObjectTag 0x007F2D80: 0x007F2DFF `cmp eax, 9; jbe` (the length, +0x14), 0x007F2E08 `push 5` (StartsWith "HENCH").
    if units.len() > 9 && tag.starts_with("HENCH") {
        let party = crate::game::party::membership::members(world);
        // ResolveObjectTag 0x007F2D80: 0x007F2E38 `push 5` (operator[]), 0x007F2E49 `cmp ax, 0x3a`; 0x007F2E55 `push 6` (substr).
        if units[5] == u16::from(b':') {
            let wanted = String::from_utf16_lossy(&units[6..]);
            return party
                .iter()
                .skip(1)
                .copied()
                .find(|&id| world.get(id).is_some_and(|o| o.tag == wanted));
        }
        // ResolveObjectTag 0x007F2D80: 0x007F2F1B `push 9` (substr from the tenth unit), only where no index was given
        // (0x007F2F15); the place is compared unsigned (`JBE` at 0x007F2F58), so a negative number is past the end.
        let index = if index == 0 {
            usize::try_from(string_to_int(&String::from_utf16_lossy(&units[9..]))).ok()
        } else {
            Some(index)
        };
        // 0x007F2F66 compares the member with the owner and answers -1 for it.
        return index
            .and_then(|i| party.get(i).copied())
            .filter(|&member| member != owner);
    }
    nearest_by_tag_of_owner_or_leader(world, tag, owner, include_inactive)
}

/// The resolver's last branch (`Conversation::ResolveObjectTag` 0x007F2D80): the nearest object of the tag to the owner,
/// a creature (`GetCreatureById`), else to the party's leader ([`find_nearest_by_tag`], measured from that reference);
/// none where neither is a creature.
pub fn nearest_by_tag_of_owner_or_leader(world: &World, tag: &str, owner: u32, include_inactive: bool) -> Option<u32> {
    let creature = |id: u32| {
        world
            .get(id)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
    };
    let reference = if creature(owner) {
        owner
    } else {
        let leader = crate::game::party::membership::leader(world.party_state());
        if !creature(leader) {
            return None;
        }
        leader
    };
    find_nearest_by_tag(world, reference, tag, include_inactive)
}

/// The count `FUN_004c3bc0` stops after (`CMP EBP, 0x3e` at 0x004C3C96, after the count is incremented: it keeps 63 units).
const FILTERED_TAG_LAST_INDEX: usize = 0x3E;

/// `FUN_004c3bc0` (called at 0x00697564 on `FindNearestByTag`'s tag before each compare): the tag's UTF-16 units that are
/// alphanumeric (`_iswalnum`, the C locale: ASCII) or `_` (0x5F), the first 63 of them.
pub fn filter_tag(tag: &str) -> String {
    let units: Vec<u16> = tag
        .encode_utf16()
        .filter(|&u| u == u16::from(b'_') || u8::try_from(u).is_ok_and(|b| b.is_ascii_alphanumeric()))
        .take(FILTERED_TAG_LAST_INDEX + 1)
        .collect();
    String::from_utf16_lossy(&units)
}

// `ScriptBackend::ForScript_StringToInt`: `_wcstol(str, &end, 0)` (0x004C0975), the one parse (`vm::strings::wcstol`).
use crate::scripting::strings::wcstol as string_to_int;

/// The object who speaks a line, from its speaker tag (`Conversation::LineSpeaker` 0x007F0210): [`resolve_object_tag`] with
/// includeInactive 0 (0x007F0289), the owner where it finds none (an empty tag finds none).
pub fn speaker_of(world: &World, owner: u32, tag: &str) -> u32 {
    resolve_object_tag(world, tag, owner, false).unwrap_or(owner)
}

/// `Conversation::LineListener` (0x007F02F0): the line's listener tag (field 0x2FAB, the empty string where it has none)
/// resolved against the conversation's `owner` (+0x28) by [`resolve_object_tag`] with includeInactive 0 (0x007F0369),
/// `speaker_of`'s sibling; an unresolved one (-1, 0x007F0394) is the conversation's `other` party (+0x2C, 0x007F0399), not
/// the owner as a speaker's is.
pub fn listener_of(world: &World, owner: u32, tag: &str, other: u32) -> u32 {
    resolve_object_tag(world, tag, owner, false).unwrap_or(other)
}
