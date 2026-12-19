//! The party picker's requirements (`GameModePartyPicker`, mode 12): who is chosen and locked as it opens, the click on
//! the stage, a portrait's unselect, Remove All and Accept. The choice is the picker's own copy of the entries' states
//! (the entry's +8) and its four slots (+0x124); a free slot is [`PICKER_FREE`].

use super::*;
use crate::game_modes::screens::{
    PICKER_CLICK, PICKER_MOST, handle_message_select_party_member_under_cursor_message,
    handle_message_unselect_party_member_message, picker_clear, picker_offered, picker_start, picker_state,
    picker_submit,
};
use crate::gui::PortraitRelease;
use crate::gui::mode_effects::PartyPickerPhase;

/// The status the picker may change the party in.
const USE: i32 = 2; // script.ldf PP_GUI_STATUS_USE
/// The choice the picker opens with in the pool of [`POOL`].
const START: &[&str] = &[HERO, "alistair", "morrigan", FREE];
/// Four chosen from [`POOL`].
const FOUR: &[&str] = &[HERO, "alistair", "morrigan", "leliana"];

/// A pool at the picker's opening; the creatures are named by index, 0 the hero.
struct Open {
    case: &'static str,
    hero_state: Option<i32>,
    pool: &'static [(&'static str, i32)],
    leader: Option<usize>,
    summoned: Option<usize>,
    chosen: &'static [usize],
    locked: &'static [usize],
}

fn open(
    case: &'static str,
    hero_state: Option<i32>,
    pool: &'static [(&'static str, i32)],
    leader: Option<usize>,
    summoned: Option<usize>,
    chosen: &'static [usize],
    locked: &'static [usize],
) -> Open {
    Open {
        case,
        hero_state,
        pool,
        leader,
        summoned,
        chosen,
        locked,
    }
}

/// Fixture: a pool whose leader is moved to the end.
const MOVED: &[(&str, i32)] = &[
    ("alistair", ACTIVE),
    ("morrigan", LOCKED_ACTIVE),
    ("leliana", AVAILABLE),
    ("sten", ACTIVE),
];

#[rustfmt::skip]
fn open_cases() -> [Open; 6] {
    [
        open("the hero leads; the locked and the active chosen", None, &POOL, None, None, &[0, 1, 2], &[0, 1]),
        open("a leader in state 7 is locked once", Some(LOCKED_ACTIVE), &POOL[..2], None, None, &[0, 1, 2], &[0, 1]),
        open("a new leader keeps its pool slot", None, MOVED, Some(4), None, &[0, 1, 2, 4], &[2, 4]),
        open("available, unavailable and suspended are left", None, &POOL[2..], None, None, &[0], &[0]),
        open("the hero, active from its making, though another leads", None, &POOL[1..2], Some(1), None, &[0, 1], &[1]),
        open("a summoned creature is no entry", None, &POOL[..1], None, Some(1), &[0], &[0]),
    ]
}

/// The world of an opening case and its creatures by index.
fn opened(case: &Open) -> (World, Vec<u32>) {
    let mut w = picker_world(case.pool);
    let mut all = vec![w.hero()];
    all.extend(case.pool.iter().map(|(tag, _)| id(&w, tag)));
    if let Some(state) = case.hero_state {
        crate::game::party::membership::set_follower_state(&mut w, all[0], state);
    }
    if let Some(l) = case.leader {
        crate::game::party::membership::for_script_set_party_leader(&mut w, all[l]);
    }
    if let Some(s) = case.summoned {
        w.creature_data_mut(all[s]).summon_link.is_summoned = true;
    }
    (w, all)
}

/// When the picker opens, the party picker shall immediately choose, in the pool's order and at most four, the leader
/// and each entry in state ACTIVE or LOCKED_ACTIVE, a summoned creature never. [BuildEntries 0x0076C170: 0x0076C2A9,
/// 0x0076C55A..0x0076C5CE; ForScript_GetFollowerState 0x00632810 at 0x0076C2C8]
/// BuildEntries locks each leader and state-7 member once, also in pool order (0x0076C4F6..0x0076C537).
#[test]
fn the_picker_opens_with_the_active_chosen_and_the_leader_and_state_seven_locked_once() {
    for case in open_cases() {
        let (w, all) = opened(&case);
        let (chosen, locked) = picker_start(&w);
        let expected: Vec<u32> = case.locked.iter().map(|&i| all[i]).collect();
        assert_eq!(locked, expected, "{}", case.case);
        let mut expected: Vec<u32> = case.chosen.iter().map(|&i| all[i]).collect();
        expected.resize(PICKER_MOST, PICKER_FREE);
        assert_eq!(chosen, expected, "{}", case.case);
    }
}

/// SetLeader (0x00636180) moves the leader to the front of activePartyIds only.
/// BuildEntries (0x0076C170) assigns slots as it walks poolMembers.
#[test]
fn changing_leader_keeps_picker_slots_in_pool_order() {
    for case in open_cases().into_iter().filter(|case| case.leader.is_some()) {
        let (w, all) = opened(&case);
        let mut chosen: Vec<u32> = case.chosen.iter().map(|&i| all[i]).collect();
        chosen.resize(PICKER_MOST, PICKER_FREE);
        assert_eq!(picker_start(&w).0, chosen, "{}", case.case);
    }
}

/// When the picker's entries are offered, the party picker shall immediately list, tag by tag in the order of the
/// module's table, the pool members of each tag but the hero. [BuildPartyPickerList 0x00638580;
/// GameModePartyPicker::BuildEntries 0x0076C170]
#[test]
fn the_picker_offers_the_pool_by_the_tables_tags() {
    struct Offer {
        case: &'static str,
        tags: &'static [&'static str],
        offered: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Offer { case: "the table's order, the rowless left out", tags: &["sten", "leliana", "alistair"], offered: &["sten", "leliana", "alistair"] },
        Offer { case: "the hero never offered", tags: &[HERO, "morrigan"], offered: &["morrigan"] },
        Offer { case: "every state offered", tags: &["alistair", "jowan", "zevran"], offered: &["alistair", "jowan", "zevran"] },
        Offer { case: "no table, none offered", tags: &[], offered: &[] },
    ];
    let mut w = picker_world(&POOL);
    let hero = w.hero();
    w.get_mut(hero).unwrap().tag = HERO.into();
    for case in cases {
        assert_eq!(
            picker_offered(&w, &table(case.tags)),
            ids(&w, case.offered),
            "{}",
            case.case
        );
    }
}

/// The picker's phase a click case gives.
#[derive(Clone, Copy)]
enum Phase {
    Running,
    Opening,
    Closing,
}

impl Phase {
    fn phase(self) -> PartyPickerPhase {
        match self {
            Self::Running => PartyPickerPhase::default(),
            Self::Opening => PartyPickerPhase::entered(),
            Self::Closing => PartyPickerPhase {
                closing: true,
                ..PartyPickerPhase::default()
            },
        }
    }
}

/// Where the pointer is as the click comes.
#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    OnTheStage,
    OverTheInterface,
}

/// The click on the stage as the host sends it. Whether the choice changed.
fn click_as(
    w: &mut World,
    chosen: &mut Vec<u32>,
    phase: Phase,
    status: i32,
    pointer: Pointer,
    under: Option<u32>,
) -> bool {
    let over_gui = pointer == Pointer::OverTheInterface;
    handle_message_select_party_member_under_cursor_message(w, chosen, &phase.phase(), status, over_gui, under)
}

/// A click on `tag`'s entry, the picker running, the status USE, the pointer on the stage.
fn click(w: &mut World, chosen: &mut Vec<u32>, tag: &str) -> bool {
    let under = id(w, tag);
    click_as(w, chosen, Phase::Running, USE, Pointer::OnTheStage, Some(under))
}

/// A click case: the chosen before, the entry clicked, the chosen after.
struct Choice {
    case: &'static str,
    before: &'static [&'static str],
    clicked: &'static str,
    after: &'static [&'static str],
}

/// When a click finds an available entry with fewer than four chosen, the party picker shall immediately choose it into
/// the first free of the four slots, else the slot after the chosen. [HandleMessage_SelectPartyMemberUnderCursorMessage
/// 0x00768AE0 at 0x00768B50; SelectEntry 0x00766040: 0x00766050, 0x00766111, 0x00766173]
#[test]
fn a_click_chooses_an_available_entry_into_the_first_free_slot() {
    #[rustfmt::skip]
    let cases = [
        Choice { case: "the slot after the chosen", before: &[HERO, "alistair"], clicked: "leliana", after: &[HERO, "alistair", "leliana"] },
        Choice { case: "the first free, before a taken one", before: &[HERO, FREE, "alistair", FREE], clicked: "leliana", after: &[HERO, "leliana", "alistair", FREE] },
        Choice { case: "the last free", before: &[HERO, "leliana", "alistair", FREE], clicked: "sten", after: &[HERO, "leliana", "alistair", "sten"] },
        Choice { case: "a slot let go", before: &[HERO, "alistair", FREE, "sten"], clicked: "morrigan", after: &[HERO, "alistair", "morrigan", "sten"] },
    ];
    for case in cases {
        let mut w = picker_world(&POOL);
        let mut chosen = ids(&w, case.before);
        assert!(click(&mut w, &mut chosen, case.clicked), "{}", case.case);
        assert_eq!(chosen, ids(&w, case.after), "{}", case.case);
    }
}

/// When a click finds a chosen entry, the party picker shall immediately let it go, its slot left free and the later
/// slots unmoved, its entry shown available. [0x00768AE0 at 0x00768B66; DeselectEntry 0x007661B0: 0x007661ED,
/// 0x0076626D, 0x00766284]
#[test]
fn a_click_lets_a_chosen_entry_go_and_leaves_its_slot_free() {
    #[rustfmt::skip]
    let cases = [
        Choice { case: "a middle slot freed", before: FOUR, clicked: "morrigan", after: &[HERO, "alistair", FREE, "leliana"] },
        Choice { case: "the last slot", before: START, clicked: "morrigan", after: &[HERO, "alistair", FREE, FREE] },
    ];
    for case in cases {
        let mut w = picker_world(&POOL);
        let (_, locked) = picker_start(&w);
        let mut chosen = ids(&w, case.before);
        assert!(click(&mut w, &mut chosen, case.clicked), "{}", case.case);
        assert_eq!(chosen, ids(&w, case.after), "{}", case.case);
        let who = id(&w, case.clicked);
        assert_eq!(
            picker_state(&w, &chosen, &locked, who),
            AVAILABLE,
            "{}: shown available",
            case.case
        );
    }
}

/// A refused click: the picker's phase, the party's status, the pointer, the entry under the cursor, the leader made
/// and the chosen before.
struct Refused {
    case: &'static str,
    phase: Phase,
    status: i32,
    pointer: Pointer,
    under: Option<&'static str>,
    leader: Option<&'static str>,
    before: &'static [&'static str],
}

/// If a click on the stage meets one of the handler's refusals, then the party picker shall immediately change no
/// choice and ask no portrait. [0x00768AE0: 0x00768AE3, 0x00768AF0, 0x00768B0E, 0x00768B28, 0x00768B36, 0x00768B3A,
/// 0x00768B4B; SelectEntry 0x00766040 at 0x00766050]
#[test]
fn a_refused_click_changes_no_choice() {
    use Phase::{Closing, Opening, Running};
    use Pointer::{OnTheStage as Stage, OverTheInterface};
    #[rustfmt::skip]
    let cases = [
        Refused { case: "opening, a chosen entry", phase: Opening, status: USE, pointer: Stage, under: Some("morrigan"), leader: None, before: START },
        Refused { case: "opening, an available entry", phase: Opening, status: USE, pointer: Stage, under: Some("leliana"), leader: None, before: START },
        Refused { case: "closing, a chosen entry", phase: Closing, status: USE, pointer: Stage, under: Some("morrigan"), leader: None, before: START },
        Refused { case: "closing, an available entry", phase: Closing, status: USE, pointer: Stage, under: Some("leliana"), leader: None, before: START },
        Refused { case: "status 0", phase: Running, status: 0, pointer: Stage, under: Some("leliana"), leader: None, before: START },
        Refused { case: "status 1, read only", phase: Running, status: 1, pointer: Stage, under: Some("morrigan"), leader: None, before: START },
        Refused { case: "status 3", phase: Running, status: 3, pointer: Stage, under: Some("leliana"), leader: None, before: START },
        Refused { case: "over the interface", phase: Running, status: USE, pointer: OverTheInterface, under: Some("leliana"), leader: None, before: START },
        Refused { case: "no entry under the cursor", phase: Running, status: USE, pointer: Stage, under: None, leader: None, before: START },
        Refused { case: "the hero leading", phase: Running, status: USE, pointer: Stage, under: Some(HERO), leader: None, before: START },
        Refused { case: "a chosen leader", phase: Running, status: USE, pointer: Stage, under: Some("morrigan"), leader: Some("morrigan"), before: START },
        Refused { case: "an available leader", phase: Running, status: USE, pointer: Stage, under: Some("leliana"), leader: Some("leliana"), before: START },
        Refused { case: "a locked entry", phase: Running, status: USE, pointer: Stage, under: Some("alistair"), leader: None, before: START },
        Refused { case: "an unavailable entry", phase: Running, status: USE, pointer: Stage, under: Some("jowan"), leader: None, before: START },
        Refused { case: "a suspended entry", phase: Running, status: USE, pointer: Stage, under: Some("zevran"), leader: None, before: START },
        Refused { case: "a fifth", phase: Running, status: USE, pointer: Stage, under: Some("sten"), leader: None, before: FOUR },
    ];
    for case in cases {
        let mut w = picker_world(&POOL);
        if let Some(l) = case.leader {
            let l = id(&w, l);
            crate::game::party::membership::set_leader(&mut w, l);
        }
        let under = case.under.map(|t| id(&w, t));
        let mut chosen = ids(&w, case.before);
        let changed = click_as(&mut w, &mut chosen, case.phase, case.status, case.pointer, under);
        assert!(!changed, "{}", case.case);
        assert_eq!(chosen, ids(&w, case.before), "{}", case.case);
        assert!(
            crate::gui::interface_queues::portraits_told(&w).is_empty(),
            "{}",
            case.case
        );
    }
}

/// Where the party is as the picker chooses.
#[derive(Clone, Copy, PartialEq)]
enum Party {
    AwayFromCamp,
    InCamp,
}

/// When the party picker chooses an entry away from camp, it shall immediately ask that creature's portrait rendered
/// again, once a choice; in camp, or for a click that chooses nobody, none. [SelectEntry 0x00766040: 0x00766050,
/// 0x00766071, UpdatePortrait 0x006AE2D0 at 0x0076608A; DeselectEntry 0x007661B0]
#[test]
fn a_choice_away_from_camp_renders_its_portrait_again() {
    struct Portraits {
        case: &'static str,
        party: Party,
        before: &'static [&'static str],
        clicks: &'static [&'static str],
        portraits: &'static [&'static str],
    }
    use Party::{AwayFromCamp as Away, InCamp};
    #[rustfmt::skip]
    let cases = [
        Portraits { case: "a choice away from camp", party: Away, before: &[HERO, "alistair"], clicks: &["leliana"], portraits: &["leliana"] },
        Portraits { case: "chosen again, asked again", party: Away, before: &[HERO, "alistair"], clicks: &["leliana", "leliana", "leliana"], portraits: &["leliana", "leliana"] },
        Portraits { case: "a let go asks none", party: Away, before: START, clicks: &["morrigan"], portraits: &[] },
        Portraits { case: "in camp, none", party: InCamp, before: &[HERO, "alistair"], clicks: &["leliana"], portraits: &[] },
        Portraits { case: "a refused fifth asks none", party: Away, before: FOUR, clicks: &["sten"], portraits: &[] },
    ];
    for case in cases {
        let mut w = picker_world(&POOL);
        if case.party == InCamp {
            camp(&mut w);
        }
        let mut chosen = ids(&w, case.before);
        for clicked in case.clicks {
            click(&mut w, &mut chosen, clicked);
        }
        assert_eq!(
            crate::gui::interface_queues::portraits_told(&w),
            ids(&w, case.portraits),
            "{}",
            case.case
        );
    }
}

/// What a case does to the choice: a click on an entry, or a portrait's unselect of a slot.
#[derive(Clone, Copy)]
enum Act {
    Click(&'static str),
    Unselect(usize),
}

/// When the party picker chooses or lets go an entry, it shall never change the follower's own state.
/// [SelectEntry 0x00766040 at 0x0076605D, DeselectEntry 0x007661B0: the entry's +8 alone]
#[test]
fn the_pickers_choice_never_changes_a_followers_state() {
    struct Kept {
        case: &'static str,
        act: Act,
        who: &'static str,
        state: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Kept { case: "a click lets an active member go", act: Act::Click("morrigan"), who: "morrigan", state: ACTIVE },
        Kept { case: "a click chooses an available member", act: Act::Click("leliana"), who: "leliana", state: AVAILABLE },
        Kept { case: "an unselect lets an active member go", act: Act::Unselect(2), who: "morrigan", state: ACTIVE },
    ];
    for case in cases {
        let mut w = picker_world(&POOL);
        let (mut chosen, locked) = picker_start(&w);
        let changed = match case.act {
            Act::Click(tag) => click(&mut w, &mut chosen, tag),
            Act::Unselect(slot) => handle_message_unselect_party_member_message(&w, &mut chosen, &locked, USE, slot),
        };
        assert!(changed, "{}", case.case);
        let who = id(&w, case.who);
        assert_eq!(
            crate::game::party::membership::follower_state(&w, who),
            case.state,
            "{}",
            case.case
        );
    }
}

/// An unselect case: the party's status, the leader made, the chosen before, the slot and the chosen after.
struct Unselect {
    case: &'static str,
    status: i32,
    leader: Option<&'static str>,
    before: &'static [&'static str],
    slot: usize,
    after: &'static [&'static str],
}

/// A portrait's unselect as the host sends it, the locked as the picker opened: the world, the choice after and
/// whether it changed.
fn unselect(case: &Unselect) -> (World, Vec<u32>, bool) {
    let mut w = picker_world(&POOL);
    if let Some(l) = case.leader {
        let l = id(&w, l);
        crate::game::party::membership::set_leader(&mut w, l);
    }
    let (_, locked) = picker_start(&w);
    let mut chosen = ids(&w, case.before);
    let changed = handle_message_unselect_party_member_message(&w, &mut chosen, &locked, case.status, case.slot);
    (w, chosen, changed)
}

/// When a portrait's unselect names the slot of a chosen entry, neither the leader's nor locked, the party picker shall
/// immediately let it go, its slot left free and the later ones unmoved. [HandleMessage_UnselectPartyMemberMessage
/// 0x00767100: 0x0076713E, 0x007671B1, 0x007671D3]
#[test]
fn unselect_frees_only_an_unlocked_members_slot_when_the_picker_is_usable() {
    const GAP: &[&str] = &[HERO, "alistair", FREE, "leliana"];
    #[rustfmt::skip]
    let cases = [
        Unselect { case: "the last slot", status: USE, leader: None, before: START, slot: 2, after: &[HERO, "alistair", FREE, FREE] },
        Unselect { case: "a middle slot", status: USE, leader: None, before: FOUR, slot: 2, after: &[HERO, "alistair", FREE, "leliana"] },
        Unselect { case: "the hero's when another leads", status: USE, leader: Some("morrigan"), before: START, slot: 0, after: &[FREE, "alistair", "morrigan", FREE] },
        Unselect { case: "status 0", status: 0, leader: None, before: START, slot: 2, after: START },
        Unselect { case: "status 1", status: 1, leader: None, before: START, slot: 2, after: START },
        Unselect { case: "status 3", status: 3, leader: None, before: START, slot: 2, after: START },
        Unselect { case: "a slot past the chosen", status: USE, leader: None, before: START, slot: 3, after: START },
        Unselect { case: "a free slot", status: USE, leader: None, before: GAP, slot: 2, after: GAP },
        Unselect { case: "the hero leading", status: USE, leader: None, before: START, slot: 0, after: START },
        Unselect { case: "another leader", status: USE, leader: Some("morrigan"), before: START, slot: 2, after: START },
        Unselect { case: "a locked entry", status: USE, leader: None, before: START, slot: 1, after: START },
    ];
    for case in cases {
        let (w, chosen, changed) = unselect(&case);
        assert_eq!(changed, case.before != case.after, "{}", case.case);
        assert_eq!(chosen, ids(&w, case.after), "{}", case.case);
        assert!(
            crate::gui::interface_queues::portraits_told(&w).is_empty(),
            "{}",
            case.case
        );
    }
}

/// When Remove All is pressed, the party picker shall immediately run the unselect over slots 0 to 3 in turn, playing
/// the Click (row 0x40) once for each slot that let nobody go. [HandleMessage_ClearPartyPickerMessage 0x00767230 at
/// 0x00767284; HandleMessage_UnselectPartyMemberMessage 0x00767100 at 0x007671FE]
#[test]
fn remove_all_unselects_each_slot_and_clicks_for_each_left() {
    struct Clear {
        case: &'static str,
        status: i32,
        before: &'static [&'static str],
        after: &'static [&'static str],
        clicks: usize,
    }
    assert_eq!(PICKER_CLICK, 0x40);
    #[rustfmt::skip]
    let cases = [
        Clear { case: "the hero and the locked stay", status: USE, before: START, after: &[HERO, "alistair", FREE, FREE], clicks: 3 },
        Clear { case: "a free slot clicks", status: USE, before: &[HERO, "alistair", FREE, "morrigan"], after: &[HERO, "alistair", FREE, FREE], clicks: 3 },
        Clear { case: "four chosen: both later slots let go", status: USE, before: FOUR, after: &[HERO, "alistair", FREE, FREE], clicks: 2 },
        Clear { case: "status 1: four clicks", status: 1, before: START, after: START, clicks: 4 },
    ];
    for case in cases {
        let w = picker_world(&POOL);
        let (_, locked) = picker_start(&w);
        let mut chosen = ids(&w, case.before);
        assert_eq!(
            picker_clear(&w, &mut chosen, &locked, case.status),
            case.clicks,
            "{}",
            case.case
        );
        assert_eq!(chosen, ids(&w, case.after), "{}", case.case);
    }
}

/// An Accept case: the clicks after the opening, the chosen put in their place, the table's tags, the events queued
/// (type, object; no object for CLOSED) and the followers' states after.
struct Accept {
    case: &'static str,
    clicks: &'static [&'static str],
    chosen: Option<&'static [&'static str]>,
    tags: &'static [&'static str],
    events: &'static [(i32, &'static str)],
    states: &'static [(&'static str, i32)],
}

fn accept(
    case: &'static str,
    clicks: &'static [&'static str],
    chosen: Option<&'static [&'static str]>,
    tags: &'static [&'static str],
    events: &'static [(i32, &'static str)],
    states: &'static [(&'static str, i32)],
) -> Accept {
    Accept {
        case,
        clicks,
        chosen,
        tags,
        events,
        states,
    }
}

/// Fixture: the event types Accept queues, and no object.
const ADD: i32 = 66;
const DROP: i32 = 67;
const CLOSE: i32 = 71;
const NONE: &str = "";

#[rustfmt::skip]
fn accept_cases() -> [Accept; 8] {
    const ALL: &[&str] = &["alistair", "morrigan", "leliana", "sten", "jowan"];
    const CAMP: &[&str] = &["leliana", "sten", "morrigan"];
    [
        accept("a chosen member let go is dropped", &["morrigan"], None, &["morrigan"], &[(DROP, "morrigan"), (ADD, HERO), (CLOSE, NONE)], &[("morrigan", AVAILABLE)]),
        accept("each chosen added, the hero too", &["leliana"], None, &["morrigan", "leliana"], &[(ADD, HERO), (ADD, "morrigan"), (ADD, "leliana"), (CLOSE, NONE)], &[("leliana", AVAILABLE), ("morrigan", ACTIVE)]),
        accept(
            "added in slot order, not the table's",
            &["leliana", "morrigan", "sten"],
            None,
            CAMP,
            &[
                (DROP, "morrigan"),
                (ADD, HERO),
                (ADD, "sten"),
                (ADD, "leliana"),
                (CLOSE, NONE),
            ],
            &[("morrigan", AVAILABLE), ("sten", AVAILABLE)],
        ),
        accept(
            "a free slot adds nothing",
            &["leliana", "morrigan"],
            None,
            CAMP,
            &[
                (DROP, "sten"),
                (DROP, "morrigan"),
                (ADD, HERO),
                (ADD, "leliana"),
                (CLOSE, NONE),
            ],
            &[("morrigan", AVAILABLE), ("sten", AVAILABLE)],
        ),
        accept(
            "dropped in the entries' order before any add",
            &["morrigan"],
            None,
            &["sten", "leliana", "morrigan"],
            &[
                (DROP, "sten"),
                (DROP, "leliana"),
                (DROP, "morrigan"),
                (ADD, HERO),
                (CLOSE, NONE),
            ],
            &[("sten", AVAILABLE), ("leliana", AVAILABLE), ("morrigan", AVAILABLE)],
        ),
        accept("nothing offered or chosen still closes", &[], Some(&[]), &[], &[(CLOSE, NONE)], &[("morrigan", ACTIVE), ("alistair", LOCKED_ACTIVE)]),
        accept(
            "locked, unavailable and suspended left alone",
            &[],
            None,
            &["alistair", "jowan", "zevran", "morrigan"],
            &[(ADD, HERO), (ADD, "morrigan"), (CLOSE, NONE)],
            &[
                ("alistair", LOCKED_ACTIVE),
                ("jowan", UNAVAILABLE),
                ("zevran", SUSPENDED),
                ("morrigan", ACTIVE),
            ],
        ),
        accept(
            "the whole accept",
            &["morrigan", "leliana"],
            None,
            ALL,
            &[
                (DROP, "morrigan"),
                (DROP, "sten"),
                (ADD, HERO),
                (ADD, "leliana"),
                (CLOSE, NONE),
            ],
            &[
                ("leliana", AVAILABLE),
                ("morrigan", AVAILABLE),
                ("alistair", LOCKED_ACTIVE),
            ],
        ),
    ]
}

/// The world after an Accept case's clicks and its Accept.
fn accepted(case: &Accept) -> World {
    let mut w = picker_world(&POOL);
    let mut slots = picker_start(&w).0;
    for clicked in case.clicks {
        click(&mut w, &mut slots, clicked);
    }
    if let Some(chosen) = case.chosen {
        slots = ids(&w, chosen);
    }
    let offered = picker_offered(&w, &table(case.tags));
    picker_submit(&mut w, &offered, &slots);
    w
}

/// When Accept is pressed, the party picker shall immediately queue to the module, in this order: DROPPED (67) per
/// offered entry left available, ADDED (66) per chosen slot, then CLOSED (71). [ApplyPartyChanges 0x00766C10:
/// 0x00766EB0, 0x00766F2B, 0x00766FBD, 0x00767014; AddEventDeltaTime 0x0064ACE0]
#[test]
fn accept_queues_the_dropped_then_the_added_in_slot_order_then_closed() {
    for case in accept_cases() {
        let w = accepted(&case);
        let module = w.module();
        let object = |who: &str| if who == NONE { vec![] } else { vec![id(&w, who)] };
        let expected: Vec<(i32, Vec<u32>)> = case.events.iter().map(|&(kind, who)| (kind, object(who))).collect();
        let pending = w.pending_events();
        let queued: Vec<(i32, Vec<u32>)> = pending
            .iter()
            .map(|(_, q)| (q.event.kind, q.event.data.objects().to_vec()))
            .collect();
        assert_eq!(queued, expected, "{}", case.case);
        for (to, q) in pending {
            let from_and_to = (to, q.event.creator, q.at);
            assert_eq!(
                from_and_to,
                (module, module, w.world_ms()),
                "{}: to and from the module, due now",
                case.case
            );
        }
    }
}

/// When Accept is pressed away from camp, the party picker shall let each dropped entry's portrait go, in the offered
/// order; in camp, none. [ApplyPartyChanges 0x00766C10: IsInCamp 0x0062F250, ReleasePortrait 0x0069F470]
#[test]
fn accept_away_from_camp_lets_the_dropped_portraits_go() {
    for case in accept_cases() {
        let mut w = accepted(&case);
        let dropped: Vec<u32> = case
            .events
            .iter()
            .filter(|(kind, _)| *kind == DROP)
            .map(|&(_, who)| id(&w, who))
            .collect();
        let released: Vec<u32> = w.take_told::<PortraitRelease>().iter().map(|r| r.creature).collect();
        assert_eq!(released, dropped, "{}", case.case);
    }
    let case = accept_cases()
        .into_iter()
        .find(|case| case.events.iter().any(|(kind, _)| *kind == DROP))
        .expect("a case that drops");
    let mut w = picker_world(&POOL);
    camp(&mut w);
    w.forget_told::<PortraitRelease>();
    let mut slots = picker_start(&w).0;
    for clicked in case.clicks {
        click(&mut w, &mut slots, clicked);
    }
    if let Some(chosen) = case.chosen {
        slots = ids(&w, chosen);
    }
    let offered = picker_offered(&w, &table(case.tags));
    picker_submit(&mut w, &offered, &slots);
    assert!(w.take_told::<PortraitRelease>().is_empty(), "in camp");
}

/// When Accept is pressed, the party picker shall immediately set each offered entry left available to AVAILABLE and
/// change no other follower's state. [ApplyPartyChanges 0x00766C10: 0x00766E20, 0x00766E64]
#[test]
fn accept_makes_the_dropped_available_and_sets_no_other_state() {
    for case in accept_cases() {
        let w = accepted(&case);
        for &(who, state) in case.states {
            let o = id(&w, who);
            assert_eq!(
                crate::game::party::membership::follower_state(&w, o),
                state,
                "{}: {who}",
                case.case
            );
        }
    }
}

/// ApplyPartyChanges (0x00766C10) queues ADDED by slot but never reorders active members.
/// A later SetFollowerState(1) (0x0063B9A0) calls Add (0x00637560), which appends type-zero
/// followers. BuildEntries (0x0076C170) still reads the pool in its original order.
#[test]
fn submitting_slots_does_not_reorder_existing_or_rejoining_followers() {
    use crate::game::party::membership::{members, set_follower_state};
    let mut w = picker_world(&[("alistair", ACTIVE), ("morrigan", ACTIVE), ("leliana", ACTIVE)]);
    let original = ids(&w, FOUR);
    let offered = &original[1..];
    let reordered = ids(&w, &[HERO, "alistair", "leliana", "morrigan"]);
    picker_submit(&mut w, offered, &reordered);
    let existing = members(&w);
    let leliana = id(&w, "leliana");
    set_follower_state(&mut w, leliana, AVAILABLE);
    assert_eq!(members(&w), ids(&w, &[HERO, "alistair", "morrigan"]));
    picker_submit(&mut w, offered, &reordered);
    set_follower_state(&mut w, leliana, ACTIVE);
    assert_eq!(existing, original, "before the scripts run");
    assert_eq!(members(&w), original, "after the script activates the follower");
    assert_eq!(picker_start(&w).0, original, "reopened");
}

/// `GameModePartyPicker::ApplyPartyChanges` (0x00766C10) switches on `entry->state` and checks `party->leader`
/// (not `world.hero()`): a `LOCKED_ACTIVE` hero/leader emits no `PARTYMEMBER_ADDED`, and when another companion leads,
/// an unselected hero is dropped while the leader stays locked.
#[test]
fn accept_checks_party_leader_and_omits_locked_active_hero_from_added() {
    use crate::game::party::membership::{follower_state, for_script_set_party_leader, set_follower_state};

    // Hero in LOCKED_ACTIVE (state 7) receives no PARTYMEMBER_ADDED on submit.
    let mut w = picker_world(&[("morrigan", ACTIVE)]);
    let hero = w.hero();
    let morrigan = id(&w, "morrigan");
    set_follower_state(&mut w, hero, LOCKED_ACTIVE);
    let chosen = picker_start(&w).0;
    picker_submit(&mut w, &[hero, morrigan], &chosen);
    let events: Vec<(i32, Vec<u32>)> = w
        .pending_events()
        .iter()
        .map(|(_, q)| (q.event.kind, q.event.data.objects().to_vec()))
        .collect();
    assert_eq!(events, [(ADD, vec![morrigan]), (CLOSE, vec![])]);

    // When another companion leads (e.g. rescue sequence), deselecting the hero drops the hero on submit.
    let mut w = picker_world(&[("morrigan", ACTIVE), ("leliana", AVAILABLE)]);
    let hero = w.hero();
    let morrigan = id(&w, "morrigan");
    let leliana = id(&w, "leliana");
    for_script_set_party_leader(&mut w, morrigan);
    let (mut chosen, locked) = picker_start(&w);
    assert_eq!(locked, [morrigan]);
    assert!(handle_message_unselect_party_member_message(
        &w,
        &mut chosen,
        &locked,
        USE,
        0
    ));
    assert_eq!(chosen, [PICKER_FREE, morrigan, PICKER_FREE, PICKER_FREE]);
    picker_submit(&mut w, &[hero, morrigan, leliana], &chosen);
    assert_eq!(follower_state(&w, hero), AVAILABLE);
    let events: Vec<(i32, Vec<u32>)> = w
        .pending_events()
        .iter()
        .map(|(_, q)| (q.event.kind, q.event.data.objects().to_vec()))
        .collect();
    assert_eq!(
        events,
        [
            (DROP, vec![hero]),
            (DROP, vec![leliana]),
            (ADD, vec![morrigan]),
            (CLOSE, vec![]),
        ]
    );
}
