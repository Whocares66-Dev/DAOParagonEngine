//! `GUI::DragonAgeGUISystem::SelectAdjacentCharacter` and `GUICharacterRecord::OnShow`: the character screens'
//! next and previous member.

use crate::game::party::membership::members;
use crate::world::World;

/// The follower state that lets the walk stop on an entry of -1 (`GetFollowerState` at 0x0060EFE4, `CMP EAX, 0x3` at
/// 0x0060EFE9): script.ldf's `FOLLOWER_STATE_UNAVAILABLE`.
const WALK_STOPS_ON_FOLLOWER_STATE: i32 = 3;

/// The next or previous of the list from the one given, wrapping; nothing where it is not in the list
/// (`SelectAdjacentCharacter` 0x0060EE60). A step lands again on the next when the entry is one of the party's summons
/// (`VectorContains` of `summons`, the party's +0x100, 0x0060EF64); an entry of -1 is taken only when it is the
/// selected creature (0x0060EFBB) or its follower state is [`WALK_STOPS_ON_FOLLOWER_STATE`] (0x0060EFE9), any other
/// entry at once (0x0060EF8A). The exe loops until one is taken (back to 0x0060EF34), for ever where none is; the walk
/// here goes round the list once and gives none.
fn adjacent_member(
    members: &[u32],
    from: u32,
    next: bool,
    summons: &[u32],
    follower_state: impl Fn(u32) -> i32,
) -> Option<u32> {
    let mut at = members.iter().position(|&m| m == from)?;
    let step = if next { 1 } else { members.len() - 1 };
    for _ in 0..members.len() {
        at = (at + step) % members.len();
        let candidate = members[at];
        if summons.contains(&candidate) {
            continue;
        }
        if candidate != u32::MAX || candidate == from || follower_state(candidate) == WALK_STOPS_ON_FOLLOWER_STATE {
            return Some(candidate);
        }
    }
    None
}

/// script.ldf's `EVENT_TYPE_CHAR_RECORD_OPENED`: the event `SelectAdjacentCharacter` sends with the record up
/// (`MOV dword ptr [EBX + 0x20], 0x5f` at 0x0060F07D) and the record's `OnShow` sends as it shows
/// (`MOV dword ptr [EDI + 0x20], 0x5f` at 0x0073C2AD).
const CHAR_RECORD_OPENED: i32 = 0x5F;

/// `GUI::DragonAgeGUISystem::SelectAdjacentCharacter` (0x0060EE60): the creature the screens' arrows select from
/// `from`, the one selected (+0x15C). In camp (`IsInCamp` 0x0062F250) the walk is the party's pool (+0x244), else the
/// active party in its order (+0x234); the summons it steps over are the bar's four slots (+0x100,
/// [`crate::game::party::party_bar::PartyBar::summon_slots`]). The rule of the walk is [`adjacent_member`].
pub fn select_adjacent_character(world: &World, in_camp: bool, from: u32, next: bool) -> Option<u32> {
    let members = if in_camp {
        crate::game::party::membership::pool(world)
    } else {
        members(world)
    };
    let summons = crate::game::party::party_bar::party_bar(world).summon_slots();
    adjacent_member(&members, from, next, &summons, |c| {
        crate::game::party::membership::follower_state(world, c)
    })
}

/// The module's event after `SelectAdjacentCharacter`'s `SetSelectedChar` (0x0060F01C-0x0060F0AD): with the character
/// record's scene (scene 0) shown, [`CHAR_RECORD_OPENED`] delivered at once to the module, created by it, object 0 the
/// creature selected; with the record not shown, none.
pub fn char_record_opened(
    world: &World,
    record_up: bool,
    selected: u32,
) -> Option<crate::scripting::events::EventData> {
    record_up.then(|| gui_character_record_on_show(world, Some(selected)))
}

/// `GUI::GUICharacterRecord::OnShow` (0x0073C1D0): the module's event as the record shows. The creature is the GUI
/// system's selected one (+0x15C, read at 0x0073C204): `selected_char`, the screens' creature where one was picked
/// apart from the controlled one, else the controlled creature. [`CHAR_RECORD_OPENED`] (0x0073C2AD) goes to the module
/// at once, created by it, object 0 that creature (`SetObject(0, …)` 0x0073C2B7, `DeliverNow` 0x0073C2D1): the same
/// event the arrows send with the record up ([`char_record_opened`]). The rest of the show (the paperdoll made anew,
/// refreshed with the creature, bound to the movie, mode 0) is the app's paperdoll (ui/paperdoll.rs, ui/stage.rs).
pub fn gui_character_record_on_show(world: &World, selected_char: Option<u32>) -> crate::scripting::events::EventData {
    let selected = selected_char.unwrap_or_else(|| crate::game::party::selection::controlled(world.party_state()));
    let module = world.module();
    let mut event = crate::scripting::events::EventData::new(CHAR_RECORD_OPENED);
    event.creator = module;
    event.target = module;
    event.data.set_objects(vec![selected]);
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::party::selection::set_selection_list;
    use crate::game::party::tests_support::party_of_three;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// The walk of `SelectAdjacentCharacter` (0x0060EE60) over a list, each row a rule of it:
    /// - 0x0060EE9A, 0x0060EF04: with nobody to walk, or the selected creature not in the list (`VectorIndexOf` -1),
    ///   nothing is selected;
    /// - 0x0060EF34-0x0060EF45: `(count + direction + index) % count`, one forward for next and one back for previous,
    ///   wrapping past either end;
    /// - 0x0060EF64-0x0060EF6B: an entry in the party's summons is stepped over, and the next one tried, whichever the
    ///   way;
    /// - 0x0060EFBB: an entry of -1 is taken where it is the selected creature itself, its follower state not asked;
    /// - 0x0060EFE4-0x0060EFEC: any other entry of -1 is taken only where `GetFollowerState` of the entry (-1 itself)
    ///   answers [`WALK_STOPS_ON_FOLLOWER_STATE`]; else the walk goes on.
    #[test]
    fn select_adjacent_character_0x0060ee60_walks_the_list() {
        const HOLE: u32 = OBJECT_INVALID;
        let stops = WALK_STOPS_ON_FOLLOWER_STATE;
        // (case, list, from, next, summons, the hole's follower state, the creature selected)
        let cases: [(&str, &[u32], u32, bool, &[u32], i32, Option<u32>); 14] = [
            ("nobody to walk", &[], 1, true, &[], 0, None),
            ("the selected is not listed", &[1, 2, 3], 9, true, &[], 0, None),
            ("next", &[1, 2, 3], 2, true, &[], 0, Some(3)),
            ("previous", &[1, 2, 3], 2, false, &[], 0, Some(1)),
            ("next wraps past the end", &[1, 2, 3], 3, true, &[], 0, Some(1)),
            ("previous wraps past the start", &[1, 2, 3], 1, false, &[], 0, Some(3)),
            ("a list of one wraps to itself", &[1], 1, true, &[], 0, Some(1)),
            ("a summon stepped over", &[1, 2, 3, 4], 1, true, &[2], 0, Some(3)),
            ("two summons stepped over", &[1, 2, 3, 4], 1, true, &[2, 3], 0, Some(4)),
            (
                "a summon stepped over going back",
                &[1, 2, 3, 4],
                1,
                false,
                &[4],
                0,
                Some(3),
            ),
            (
                "a hole that is the selected creature",
                &[HOLE, 5],
                HOLE,
                true,
                &[5],
                0,
                Some(HOLE),
            ),
            (
                "a hole whose follower state stops the walk",
                &[1, HOLE, 3],
                1,
                true,
                &[],
                stops,
                Some(HOLE),
            ),
            ("a hole of follower state 0", &[1, HOLE, 3], 1, true, &[], 0, Some(3)),
            ("a hole of follower state 2", &[1, HOLE, 3], 1, true, &[], 2, Some(3)),
        ];
        for (case, list, from, next, summons, hole_state, selected) in cases {
            let state = |c: u32| if c == HOLE { hole_state } else { 0 };
            assert_eq!(adjacent_member(list, from, next, summons, state), selected, "{case}");
        }
    }

    /// `HandleMessage_SelectNextCharacterMessage` (0x0060F3B0) is `SelectAdjacentCharacter(1)` (`PUSH 0x1` at
    /// 0x0060F3B0): the next of the active party from the one selected, never the previous, wrapping from the last to
    /// the first. The handler answers 1 whatever the step found (0x0060F3B7); with the selected creature not in the
    /// walk, the step selects nobody (0x0060EF04) and nothing else changes.
    #[test]
    fn handle_message_select_next_character_message_0x0060f3b0_steps_forward() {
        let (w, hero, a, b) = party_of_three();
        assert_eq!(select_adjacent_character(&w, false, hero, true), Some(a));
        assert_eq!(select_adjacent_character(&w, false, a, true), Some(b));
        assert_eq!(
            select_adjacent_character(&w, false, b, true),
            Some(hero),
            "the last wraps to the first"
        );
        assert_ne!(
            select_adjacent_character(&w, false, a, true),
            select_adjacent_character(&w, false, a, false),
            "next is not previous"
        );
        assert_eq!(select_adjacent_character(&w, false, 0x7fff_0000, true), None);
    }

    /// 0x0060EF8A: an entry that is not -1 (and no summon) is taken at once, whatever its follower state.
    #[test]
    fn select_adjacent_character_0x0060ee60_takes_any_other_entry_at_once() {
        let asked = std::cell::Cell::new(0);
        let state = |_: u32| {
            asked.set(asked.get() + 1);
            0
        };
        assert_eq!(adjacent_member(&[1, 2, 3], 1, true, &[], state), Some(2));
        assert_eq!(asked.get(), 0, "no follower state is asked of it");
    }

    /// The summons stepped over are the party's +0x100 as `RebuildBar` stores it (0x00635C27, 0x00635DB1): four slots,
    /// -1 in those with no summon, so a hole of -1 is stepped over as a summon though its follower state would stop the
    /// walk; only with all four slots holding a summon does the follower state decide.
    #[test]
    fn select_adjacent_character_0x0060ee60_steps_over_a_hole_while_a_bar_slot_has_no_summon() {
        let stops = |_: u32| WALK_STOPS_ON_FOLLOWER_STATE;
        let some = crate::game::party::party_bar::PartyBar {
            summons: vec![7],
            ..Default::default()
        }
        .summon_slots();
        assert_eq!(adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &some, stops), Some(3));
        let full = crate::game::party::party_bar::PartyBar {
            summons: vec![7, 8, 9, 10],
            ..Default::default()
        }
        .summon_slots();
        assert_eq!(
            adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &full, stops),
            Some(OBJECT_INVALID)
        );
    }

    /// A member's `SummonedCreatureID` (+0x614) puts its summon on the bar's +0x100, and the walk steps over it, the
    /// arrows going from the member to the one after the summon.
    #[test]
    fn select_adjacent_character_0x0060ee60_steps_over_a_members_summon_on_the_bar() {
        let (mut w, hero, a, b) = party_of_three();
        assert_eq!(
            select_adjacent_character(&w, false, a, true),
            Some(b),
            "no summon yet: b is the next"
        );
        w.creature_data_mut(a).summon_link.summoned_creature = Some(b);
        assert_eq!(select_adjacent_character(&w, false, a, true), Some(hero));
        assert_eq!(
            select_adjacent_character(&w, false, hero, false),
            Some(a),
            "going back from the hero, the summon at the end is stepped over"
        );
    }

    /// 0x0060EEAF: in camp the walk is the party's pool (+0x244), which holds a follower available but not in the
    /// active party; out of camp it is the active party (+0x234), which does not.
    #[test]
    fn select_adjacent_character_0x0060ee60_walks_the_pool_in_camp_and_the_active_party_elsewhere() {
        let (mut w, _, a, _) = party_of_three();
        let here = w.place(a).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::AVAILABLE);
        let walk = |in_camp: bool| {
            let mut seen = Vec::new();
            let mut at = a;
            for _ in 0..8 {
                at = select_adjacent_character(&w, in_camp, at, true).unwrap();
                seen.push(at);
            }
            seen
        };
        assert!(walk(true).contains(&c));
        assert!(!walk(false).contains(&c));
    }

    /// 0x0060F003: the creature taken goes to `SetSelectedChar` (0x0060C830), the screens' creature; the controlled
    /// creature is not changed.
    #[test]
    fn select_adjacent_character_0x0060ee60_selects_for_the_screens_and_leaves_control() {
        let (w, hero, _, _) = party_of_three();
        let controlled = crate::game::party::selection::controlled(w.party_state());
        let next = select_adjacent_character(&w, false, hero, true).unwrap();
        let mut tree = crate::gui::tree::Tree::default();
        tree.on_selection_changed(controlled);
        tree.set_selected_char(Some(next));
        assert_eq!(tree.selected_char, Some(next));
        assert_ne!(next, hero);
        assert_eq!(crate::game::party::selection::controlled(w.party_state()), controlled);
    }

    /// 0x0060F01C-0x0060F0AD: with the character record shown, event 0x5F goes to the module at once, created by it,
    /// object 0 the creature selected; with the record not shown, none. The record's show (0x0073C2AD) and the arrows
    /// with the record up (0x0060F07D) send the same event.
    #[test]
    fn select_adjacent_character_0x0060ee60_tells_the_module_only_with_the_record_up() {
        let (w, _, a, _) = party_of_three();
        let event = char_record_opened(&w, true, a).unwrap();
        assert_eq!(event.kind, CHAR_RECORD_OPENED);
        assert_eq!(event.kind, 95);
        assert_eq!((event.creator, event.target), (w.module(), w.module()));
        assert_eq!(event.data.objects(), vec![a]);
        assert!(char_record_opened(&w, false, a).is_none());
        let shown = gui_character_record_on_show(&w, Some(a));
        assert_eq!(
            (shown.kind, shown.creator, shown.target, shown.data.objects()),
            (event.kind, event.creator, event.target, event.data.objects())
        );
    }

    /// `GUICharacterRecord::OnShow` (0x0073C2AD-0x0073C2D1): the show tells the module at once with event 0x5F
    /// (`EVENT_TYPE_CHAR_RECORD_OPENED`), created by the module and delivered to it. Object 0 is the GUI system's
    /// selected creature (+0x15C; 0x0073C204, 0x0073C2B7), the one the screens picked, not the controlled one, and it
    /// is the event's only object.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_object_0_is_the_selected_creature() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
        let event = gui_character_record_on_show(&w, Some(a));
        assert_eq!(event.kind, CHAR_RECORD_OPENED);
        assert_eq!(event.kind, 0x5F);
        assert_ne!(w.module(), OBJECT_INVALID);
        assert_eq!(event.creator, w.module(), "created by the module");
        assert_eq!(event.target, w.module(), "delivered to the module");
        assert_eq!(event.data.objects(), vec![a]);
        assert_eq!(gui_character_record_on_show(&w, Some(b)).data.objects(), vec![b]);
    }

    /// 0x0073C250: `GetCreatureById`'s answer goes only to the paperdoll's `Refresh` (0x0073C37E). The event's object 0
    /// is the id as +0x15C holds it (EBP, pushed at 0x0073C2A0), sent whether or not a creature has it.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_sends_the_selected_id_with_no_creature_found() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, _, _, _) = party_of_three();
        assert!(w.get(GONE).is_none());
        let event = gui_character_record_on_show(&w, Some(GONE));
        assert_eq!(event.kind, CHAR_RECORD_OPENED);
        assert_eq!(event.target, w.module());
        assert_eq!(event.data.objects(), vec![GONE]);
    }

    /// With nobody picked apart from the controlled creature, +0x15C is the controlled creature, and so is object 0.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_with_nobody_picked_object_0_is_the_controlled() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(gui_character_record_on_show(&w, None).data.objects(), vec![hero]);
        assert!(set_selection_list(&mut w, &[a], true));
        assert_eq!(crate::game::party::selection::controlled(w.party_state()), a);
        assert_eq!(gui_character_record_on_show(&w, None).data.objects(), vec![a]);
    }
}
