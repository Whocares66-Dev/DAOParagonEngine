//! The data tree's contract asked at its boundary: what a movie's observer of a path is told, and when (the interface
//! page's part 5, properties 1 and 2). A frame here is the refresh's write of the views, the lists filed
//! ([`Tree::file_lists`]), then each observer's look at its walk ([`TokenObserver::update`]).

use super::Tree;
use super::observer::TokenObserver;
use crate::gui::views::{ContainerView, EffectIcon, Member};

/// A frame's seconds.
const FRAME: f32 = 1.0 / 30.0;

/// A tree with two members of the same name, the first the screens' creature.
fn two_alike() -> Tree {
    let member = |id| Member {
        id,
        name: "Twin".into(),
        ..Member::default()
    };
    let mut t = Tree {
        members: vec![member(1), member(2)],
        selected: 0,
        ..Tree::default()
    };
    t.file_lists();
    t
}

/// One frame's look: the lists filed, then the observer's update; answers what it was told, if it was.
fn look(t: &mut Tree, o: &mut TokenObserver, dt: f32) -> Option<Option<String>> {
    t.file_lists();
    o.update(t.walk(o.path()), dt).then(|| o.told().map(str::to_owned))
}

/// Property 1 (0x0051A4A0, 0x005C7AC0, 0x005C7F50): a new observer is told the value's text at its first look, and a
/// path that does not resolve is told as none (the empty string the movie gets).
#[test]
fn a_new_observer_is_told_once_and_a_missing_path_as_empty() {
    let mut t = two_alike();
    let mut name = TokenObserver::new("GUI.SelectedChar.Name", 0.0);
    assert_eq!(look(&mut t, &mut name, FRAME), Some(Some("Twin".into())));
    assert_eq!(look(&mut t, &mut name, FRAME), None, "told once");
    let mut missing = TokenObserver::new("Party.Members.7.Name", 0.0);
    assert_eq!(look(&mut t, &mut missing, FRAME), Some(None));
}

/// Property 1 (0x007358C0, 0x005C7550, 0x005C7CF0): a value set any number of times in a frame is told once, with the
/// last; set to the value it holds, no one is told.
#[test]
fn a_change_is_told_once_with_the_last_value_and_a_same_set_tells_no_one() {
    let mut t = two_alike();
    let mut name = TokenObserver::new("Party.Members.1.Name", 0.0);
    look(&mut t, &mut name, FRAME);
    t.members[1].name = "A".into();
    t.members[1].name = "B".into();
    assert_eq!(look(&mut t, &mut name, FRAME), Some(Some("B".into())));
    t.members[1].name = "B".into();
    assert_eq!(look(&mut t, &mut name, FRAME), None);
}

/// Property 1 (0x005C7CF0): an observer with a delay is told its first value at once, then at most once per delay,
/// the value as it is when the delay has passed.
#[test]
fn a_delayed_observer_is_told_at_most_once_per_delay() {
    let mut t = two_alike();
    let mut name = TokenObserver::new("Party.Members.1.Name", 0.1);
    assert!(look(&mut t, &mut name, 0.0).is_some(), "the first value at once");
    t.members[1].name = "A".into();
    assert_eq!(look(&mut t, &mut name, 0.05), None);
    t.members[1].name = "B".into();
    assert_eq!(look(&mut t, &mut name, 0.06), Some(Some("B".into())));
}

/// Property 2 (0x005C7AC0, 0x005C7550): `GUI.SelectedChar` re-pointed tells every observer whose path passes through
/// it, the value read the new way, though its text is the same.
#[test]
fn a_re_pointed_selected_char_tells_its_paths_again() {
    let mut t = two_alike();
    let mut name = TokenObserver::new("GUI.SelectedChar.Name", 0.0);
    look(&mut t, &mut name, FRAME);
    t.selected = 1;
    assert_eq!(look(&mut t, &mut name, FRAME), Some(Some("Twin".into())));
    assert_eq!(look(&mut t, &mut name, FRAME), None);
}

/// Property 2 (0x006B9470, 0x0062E9C0): a list built again with other members tells the observers of the list and of
/// its members, the list's own text staying empty; one its owner builds whatever it holds tells every time.
#[test]
fn a_list_built_again_tells_the_paths_through_it() {
    let mut t = two_alike();
    let mut effects = TokenObserver::new("GUI.SelectedChar.EffectList", 0.0);
    assert_eq!(look(&mut t, &mut effects, FRAME), Some(Some(String::new())));
    t.members[0].effects = vec![EffectIcon {
        ability: 17,
        ..EffectIcon::default()
    }];
    assert_eq!(look(&mut t, &mut effects, FRAME), Some(Some(String::new())));
    assert_eq!(look(&mut t, &mut effects, FRAME), None, "the same icons tell no one");
    let mut chains = TokenObserver::new("CharGenCreature.Stats.SkillChains", 0.0);
    look(&mut t, &mut chains, FRAME);
    t.chains_found(3, Vec::new());
    assert!(
        look(&mut t, &mut chains, FRAME).is_some(),
        "FindAbilityChains tells whatever it made"
    );
}

/// Property 2 (`GameModeDialog::ShowResponses` 0x00690B70, `ClearResponses` 0x00690700): each run, told the tree
/// (`ResponsesShown`), tells the observers of the replies whatever the list holds and those of the ready flag, cleared
/// and set again, though its text is the "1" it was: replies offered in place of others while the flag is set are told
/// as the first were, and with no run no one is told.
#[test]
fn a_run_of_show_responses_tells_the_ready_flags_observers_its_text_the_same() {
    use crate::gui::views::ConversationView;
    let offer = |replies: &[&str]| ConversationView {
        responses: replies.iter().map(|r| ((*r).to_owned(), 0)).collect(),
        ready: true,
        ..ConversationView::default()
    };
    let mut t = Tree {
        conversation: Some(offer(&[""])),
        ..Tree::default()
    };
    let mut ready = TokenObserver::new("Conversation.ResponsesReady", 0.0);
    let mut replies = TokenObserver::new("Conversation.Responses", 0.0);
    t.responses_shown();
    assert_eq!(look(&mut t, &mut ready, FRAME), Some(Some("1".into())));
    assert_eq!(look(&mut t, &mut replies, FRAME), Some(Some(String::new())));
    assert_eq!(look(&mut t, &mut ready, FRAME), None, "no run, no one told");
    // The continue taken into the offer of a line passed over: other replies, the flag still set.
    t.conversation = Some(offer(&["One", "Two", "Three"]));
    t.responses_shown();
    assert_eq!(look(&mut t, &mut ready, FRAME), Some(Some("1".into())));
    assert_eq!(look(&mut t, &mut replies, FRAME), Some(Some(String::new())));
    assert_eq!(look(&mut t, &mut ready, FRAME), None);
    // The same replies shown again by another run are told too (`responses.NotifyObservers()`).
    t.responses_shown();
    assert_eq!(look(&mut t, &mut replies, FRAME), Some(Some(String::new())));
    assert_eq!(look(&mut t, &mut ready, FRAME), Some(Some("1".into())));
}

/// Property 2 (0x005C6C80, 0x005C6650): an observer of a root not filed yet is told when the object is filed.
#[test]
fn a_root_filed_later_tells_its_observers() {
    let mut t = two_alike();
    let mut name = TokenObserver::new("Container.Name", 0.0);
    assert_eq!(look(&mut t, &mut name, FRAME), Some(None));
    t.container = Some(ContainerView {
        id: 9,
        name: "Chest".into(),
        ..ContainerView::default()
    });
    assert_eq!(look(&mut t, &mut name, FRAME), Some(Some("Chest".into())));
}

/// Property 1 (0x0071E300, 0x007358C0): a property an equip changes is set on its own attribute
/// (`CCCreatureStats::RefreshCreatureAttributes` writes each `Attributes.<n>` member through its `Set`), so the
/// observer of that property's path is told once, with the new value; the character record's statistics, which observe
/// `GUI.SelectedChar` itself (characterrecord.gfx, `CharacterRecord.AddBaseStat`), are not told until the screens'
/// creature changes, as the running game leaves them (the Willpower of 27 shown after an equip took it to 24, until the
/// record was shown again).
#[test]
fn a_property_changed_by_an_equip_tells_its_path_and_not_the_selected_char() {
    const WILLPOWER: i32 = 3;
    let mut t = two_alike();
    t.members[0].attributes.insert(WILLPOWER, (27.0, 27.0));
    let mut willpower = TokenObserver::new("GUI.SelectedChar.Attributes.3.Total", 0.0);
    let mut sheet = TokenObserver::new("GUI.SelectedChar", 0.0);
    look(&mut t, &mut willpower, FRAME);
    look(&mut t, &mut sheet, FRAME);
    t.members[0].attributes.insert(WILLPOWER, (24.0, 24.0));
    assert_eq!(look(&mut t, &mut willpower, FRAME), Some(Some("24".into())));
    assert_eq!(look(&mut t, &mut willpower, FRAME), None, "told once");
    assert_eq!(look(&mut t, &mut sheet, FRAME), None);
    t.selected = 1;
    assert!(
        look(&mut t, &mut sheet, FRAME).is_some(),
        "a change of creature tells it"
    );
}
