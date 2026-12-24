use crate::gui::full_screen::Screen;
use crate::gui::tree::{Tree, tests_support::tree};
use crate::gui::views::{ChainView, Member, Slot};

/// `Money::Money` (0x007CA240) files its four attributes by name, "Gold", "Silver", "Copper" and "Total" (the
/// strings at 0xB23058, 0xB23048, 0xB23038 and 0xB0F8C4, slots 0xC and 0x14): the data path `Party.Money.<name>`
/// reads each, the coins the split of the total; a new purse answers 0 for all four.
#[test]
fn money_0x007ca240_names_its_attributes_gold_silver_copper_and_total() {
    let mut tree = Tree::default();
    for name in ["Gold", "Silver", "Copper", "Total"] {
        assert_eq!(tree.get(&format!("Party.Money.{name}")).as_deref(), Some("0"), "{name}");
    }
    tree.money = 10_203;
    let read: Vec<Option<String>> = ["Gold", "Silver", "Copper", "Total"]
        .iter()
        .map(|name| tree.get(&format!("Party.Money.{name}")))
        .collect();
    assert_eq!(
        read,
        [
            Some("1".into()),
            Some("2".into()),
            Some("3".into()),
            Some("10203".into())
        ]
    );
}

/// A Tattoo slider (0x22) at the given value, as the creation page lists it.
fn tattoo_slider(value: f32) -> crate::gui::panels::appearance::Slider {
    crate::gui::panels::appearance::Slider {
        id: 0x22,
        name: String::new(),
        group: 1,
        value,
        stored: value,
        min: 0.0,
        max: 4.0,
        integral: true,
    }
}

/// `GUIPaperdoll::RegisterTokens` (0x007BD030) files the paperdoll as the token `Paperdoll` (SetObject at
/// 0x007BD099): the names it gives read under that root, and a name it did not give reads nothing.
/// `Paperdoll.CameraMode` is the paperdoll's +0x144 (0x007BD15B): the preset its camera is in, 0 the body until one
/// is set, and what was last set after.
#[test]
fn register_tokens_0x007bd030_files_the_paperdoll_as_paperdoll() {
    let mut t = Tree::default();
    assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("0"));
    t.paperdoll.camera_mode = 1;
    assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("1"));
    assert_eq!(t.get("Paperdoll.Rotation"), None);
    assert_eq!(t.get("GUIPaperdoll.CameraMode"), None);
    t.paperdoll.camera_mode = 0;
    assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("0"));
}

/// `Paperdoll.PaperCreature` is the paper creature (+0x5C, 0x007BD0FC): its portrait and its portrait's tint read
/// through it; no portrait made reads nothing.
#[test]
fn register_tokens_0x007bd030_paper_creature_reads_its_portrait() {
    let mut t = Tree::default();
    assert_eq!(t.get("Paperdoll.PaperCreature.Portrait"), None);
    t.paperdoll.portrait = Some("head".into());
    t.paperdoll.tint = 3;
    assert_eq!(t.get("Paperdoll.PaperCreature.Portrait").as_deref(), Some("head"));
    assert_eq!(
        t.get("Paperdoll.PaperCreature.PortraitProperties.PortraitTint")
            .as_deref(),
        Some("3")
    );
}

/// `Paperdoll.HasTattoo` is the paperdoll's +0x154 (0x007BD21F), which SetTattoo (0x008039B0) makes `value != 0`:
/// the Tattoo slider's value as the movie last wrote it, else as listed.
#[test]
fn register_tokens_0x007bd030_has_tattoo_is_the_tattoo_value_not_zero() {
    let mut t = Tree::default();
    t.appearance.sliders = vec![tattoo_slider(0.0)];
    assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("0"));
    t.appearance.sliders = vec![tattoo_slider(2.0)];
    assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("1"));
    t.written
        .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0".into());
    assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("0"));
    t.written
        .insert("GUICharGen.AppearanceSliders.0.Value".into(), "1".into());
    assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("1"));
}

/// `Party.Members` is the bar's four slots whatever the party's size (`resize(4)` at CCParty.cpp:3391, `RebuildBar`
/// 0x00635B60 sets four ids, -1 past the members): a party of one counts four, its member reads by path, and a -1
/// slot reads nothing (`FindMember` 0x00631AB0), so the interface hides it.
#[test]
fn the_party_is_read_by_path() {
    let t = tree();
    assert_eq!(t.get("Party.Members.0.Attributes.7.Current").as_deref(), Some("25"));
    assert_eq!(t.get("Party.Members.0.Attributes.7.Total").as_deref(), Some("90"));
    assert_eq!(t.get("Party.Members.0").as_deref(), Some("4"));
    assert_eq!(t.count("Party.Members"), 4);
    for slot in 1..4 {
        assert_eq!(t.get(&format!("Party.Members.{slot}")), None, "slot {slot}");
        assert_eq!(t.get(&format!("Party.Members.{slot}.ID")), None, "slot {slot}");
    }
}

#[test]
fn creation_reads_the_heros_points() {
    // The pages skip themselves on points they cannot read (#224): AttributesScene reads `Attributes.34.Total`,
    // SkillsScene 35, SpellsTalentsScene 36, and every message names `CharGenCreature.ID`.
    let mut t = tree();
    t.front_end = 1;
    let mut hero = t.members[0].clone();
    hero.attributes.insert(34, (0.0, 5.0));
    hero.attributes.insert(1, (0.0, 15.0));
    hero.bases.insert(1, (15.0, 0.0));
    t.members.clear();
    t.chargen_creature = Some(hero);
    assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("4"));
    assert_eq!(t.get("CharGenCreature.Attributes.34.Total").as_deref(), Some("5"));
    assert_eq!(t.get("CharGenCreature.Attributes.35.Total").as_deref(), Some("0"));
    assert_eq!(t.get("CharGenCreature.Attributes.1.Modifier").as_deref(), Some("0"));
    assert_eq!(t.get("GUI.SelectedChar.Attributes.1.Total").as_deref(), Some("15"));
}

/// The select handlers (0x00736760 race, 0x007369F0 class, 0x00736C80 background) only raise the events, whose
/// scripts set the creature: creation's race, class (property 27) and background (property 37) are the creature's
/// own. Outside creation and the level-up `CharGenCreature` is cleared (`ClearToken`, 0x00738410, 0x007386B0; filed
/// only by STARTCHARGEN 0x0066B0E0), so nothing below it answers.
#[test]
fn creations_race_class_and_background_are_the_creatures_own() {
    let mut t = tree();
    t.front_end = 1;
    let mut hero = t.members[0].clone();
    hero.race = 3;
    hero.attributes.insert(27, (2.0, 2.0));
    hero.attributes.insert(37, (5.0, 5.0));
    t.chargen_creature = Some(hero);
    assert_eq!(t.get("CharGenCreature.Stats.Race").as_deref(), Some("3"));
    assert_eq!(t.get("CharGenCreature.Attributes.27.Total").as_deref(), Some("2"));
    assert_eq!(t.get("GUI.SelectedChar.Attributes.37.Total").as_deref(), Some("5"));
    t.front_end = crate::gui::tree::IN_GAME;
    t.chargen_creature = None;
    assert_eq!(t.get("CharGenCreature.Stats.Race"), None);
    assert_eq!(t.get("CharGenCreature.ID"), None);
}

#[test]
fn a_members_action_is_blank_not_missing() {
    // The portraits movie loads the icon it reads: a missing one was undefined, a black square (#182).
    let mut t = tree();
    assert_eq!(t.get("Party.Members.0.CurrentActionIcon").as_deref(), Some(""));
    assert_eq!(t.get("Party.Members.0.PendingAction").as_deref(), Some(""));
    t.members[0].action = ("Attacking".into(), "ic_attack".into());
    assert_eq!(t.get("Party.Members.0.CurrentAction").as_deref(), Some("Attacking"));
    assert_eq!(t.get("Party.Members.0.CurrentActionIcon").as_deref(), Some("ic_attack"));
}

#[test]
fn the_selected_creature_has_two_names_and_the_quickbar() {
    let t = tree();
    for path in ["GUI.SelectedChar.ID", "SelectedChar.ID"] {
        assert_eq!(t.get(path).as_deref(), Some("4"), "{path}");
    }
    assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.0").as_deref(), Some("11106"));
    assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.1").as_deref(), Some("0"));
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.QuickSlots.0.ItemIcon").as_deref(),
        Some("ab_fire")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.QuickSlots.0.AbilityTemplate.Icon")
            .as_deref(),
        Some("ab_fire")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.QuickSlots.1.AbilityTemplate.Icon")
            .as_deref(),
        None
    );
    // The slot's ability instance's Status (SetAbilityGuiAttribute 0x00719A40): 1 for a mode on, as the movie's
    // ActiveHighlight reads it (AbilityIcon.as:144-155).
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.QuickSlots.0.Status").as_deref(),
        Some("1")
    );
}

/// A second member of the party, beside `tree()`'s hero.
fn with_second_member(mut t: Tree) -> Tree {
    t.members.push(Member {
        id: 5,
        name: "Follower".into(),
        ..Member::default()
    });
    t
}

/// GetAbilityAttributes 0x00714570 resolves the requested token path (0x005C6C80).
/// The three named lists registered at 0x0071AB10 do not supply a fallback for unknown names.
#[test]
fn unknown_ability_chain_has_no_entry() {
    let mut t = tree();
    t.chains.insert(3, vec![ChainView::default()]);
    assert!(t.chain("Unknown", 0).is_none());
}

/// 0x0071AB10 files the party data's +0 (the bar's lock) under each creature's Stats as `QuickbarLocked`
/// (0x0071ABBE to 0x0071AC18): each member reads its own flag.
#[test]
fn register_party_data_attributes_0x0071ab10_files_each_members_quickbar_lock() {
    let mut t = with_second_member(tree());
    t.members[1].quickbar_locked = true;
    assert_eq!(t.get("Party.Members.0.Stats.QuickbarLocked").as_deref(), Some("0"));
    assert_eq!(t.get("Party.Members.1.Stats.QuickbarLocked").as_deref(), Some("1"));
    assert_eq!(t.get("GUI.SelectedChar.Stats.QuickbarLocked").as_deref(), Some("0"));
}

/// 0x0071AB10 files the party data's +0x30 under the creature's Stats as `AutoLevelUp` (0x0071AC2B to 0x0071AC86).
#[test]
fn register_party_data_attributes_0x0071ab10_files_each_members_auto_level_up() {
    let mut t = with_second_member(tree());
    t.members[0].auto_level = 1;
    assert_eq!(t.get("Party.Members.0.Stats.AutoLevelUp").as_deref(), Some("1"));
    assert_eq!(t.get("Party.Members.1.Stats.AutoLevelUp").as_deref(), Some("0"));
}

/// 0x0071AB10 files the party data's +0x10 under the creature's Stats as `QuickSlots` (0x0071AB46 to 0x0071ABAB):
/// the selected member's bar is read slot by slot, an empty slot 0; the other member's slots read 0.
#[test]
fn register_party_data_attributes_0x0071ab10_files_the_selected_members_quick_slots() {
    let mut t = with_second_member(tree());
    t.slots.push(Slot::default());
    t.slots.push(Slot {
        ability: 200,
        ..Slot::default()
    });
    assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.0").as_deref(), Some("11106"));
    assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.1").as_deref(), Some("0"));
    assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.2").as_deref(), Some("200"));
    assert_eq!(t.get("Party.Members.1.Stats.QuickSlots.0").as_deref(), Some("0"));
}

/// 0x0071AB10 files the party data's +0xB0, +0xCC and +0xE8 under the creature's Stats as `TalentChains`,
/// `SpellChains` and `SkillChains` (0x0071AE54 to 0x0071AF89): each name reaches its own list.
#[test]
fn register_party_data_attributes_0x0071ab10_files_the_three_chain_lists_by_name() {
    let mut t = tree();
    t.full_screens.show_only(Screen::Skills);
    let chain = |id: i32, state: i32| ChainView {
        entry: crate::gui::chains::ChainEntry {
            id,
            state,
            ..crate::gui::chains::ChainEntry::default()
        },
        name: format!("a{id}"),
        ..ChainView::default()
    };
    t.chains.insert(1, vec![chain(10, 1)]);
    t.chains.insert(2, vec![chain(20, 2)]);
    t.chains.insert(3, vec![chain(30, 3)]);
    assert!(t.chain("Unknown", 0).is_none());
    assert_eq!(t.get("GUI.SelectedChar.Stats.Unknown.0.DisplayState"), None);
    let lists = [
        ("TalentChains", "a10", "1"),
        ("SpellChains", "a20", "2"),
        ("SkillChains", "a30", "3"),
    ];
    for (list, name, state) in lists {
        assert_eq!(t.chain(list, 0).unwrap().name, name);
        let at = format!("GUI.SelectedChar.Stats.{list}.0");
        assert_eq!(
            t.get(&format!("{at}.AbilityTemplate.Name")).as_deref(),
            Some(name),
            "{list}"
        );
        assert_eq!(t.get(&format!("{at}.DisplayState")).as_deref(), Some(state), "{list}");
        assert_eq!(
            t.get(&format!("GUI.SelectedChar.Stats.{list}.1.DisplayState")),
            None,
            "{list}"
        );
    }
}

/// The effect bar's icons (EffectBar.as UpdateEffectList): the list's notice changes when an icon comes, so the
/// movie pulls the count and each icon's ability, hostility and what is left of it.
#[test]
fn the_effect_list_notices_a_mode_and_gives_its_icon() {
    use crate::gui::views::EffectIcon;
    let mut t = tree();
    t.file_lists();
    let empty = t.walk("GUI.SelectedChar.EffectList");
    assert_eq!(empty.text.as_deref(), Some(""), "a list's own text is empty");
    assert_eq!(t.count("GUI.SelectedChar.EffectList"), 0);
    t.members[0].effects.push(EffectIcon {
        ability: 704,
        ..EffectIcon::default()
    });
    t.file_lists();
    assert_ne!(
        t.walk("GUI.SelectedChar.EffectList"),
        empty,
        "the list tells its observers"
    );
    assert_eq!(t.count("GUI.SelectedChar.EffectList"), 1);
    assert_eq!(t.get("GUI.SelectedChar.EffectList.0.AbilityID").as_deref(), Some("704"));
    assert_eq!(
        t.get("GUI.SelectedChar.EffectList.0.IsConsideredHostile").as_deref(),
        Some("0")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.EffectList.0.RemainingPercent").as_deref(),
        Some("0")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.EffectList.0.RemainingTime").as_deref(),
        Some("0")
    );
}

/// `CCCreature::RefreshEffectList` 0x006B9470 notifies through the list's slot 0x24 (0x006B95F9) after the rebuild:
/// the list's value changes when an icon goes, and the members read are the new list's.
#[test]
fn refresh_effect_list_0x006b9470_notices_an_icon_that_goes() {
    let effect = |ability| crate::game::effects::EffectData {
        ability,
        duration_type: 3,
        ..Default::default()
    };
    let mut t = tree();
    crate::gui::views::refresh_effect_icons(&mut t.members[0].effects, &[effect(704), effect(705)], |_| false);
    t.file_lists();
    let both = t.walk("GUI.SelectedChar.EffectList");
    assert_eq!(t.count("GUI.SelectedChar.EffectList"), 2);
    crate::gui::views::refresh_effect_icons(&mut t.members[0].effects, &[effect(705)], |_| false);
    t.file_lists();
    assert_ne!(t.walk("GUI.SelectedChar.EffectList"), both);
    assert_eq!(t.count("GUI.SelectedChar.EffectList"), 1);
    assert_eq!(t.get("GUI.SelectedChar.EffectList.0.AbilityID").as_deref(), Some("705"));
}

/// The quick bar's lock and expansion are the party's (saved with it, 16292 and 16310): the movie reads the world's
/// values, a new party's 0 and 0.0 as the constructor (0x0063A3C0) makes them.
#[test]
fn the_quickbars_settings_are_the_partys() {
    let mut t = tree();
    assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("0"));
    assert_eq!(t.get("Party.QuickbarLocked").as_deref(), Some("0"));
    t.quickbar_expand = 94.0;
    t.quickbar_locked = true;
    assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("94"));
    assert_eq!(t.get("Party.QuickbarLocked").as_deref(), Some("1"));
}

/// While the party's auto-level default is set, a movie shall read `Party.AutoLevelDefault` as "1", and as "0" while
/// it is clear, as a new party's is; a member the party does not name shall read as nothing, and the party's other
/// members shall read as before. [`CCParty::CCParty` 0x0063A3C0 names the bool at +0x84 `AutoLevelDefault` beside
/// `QuickbarLocked` and makes it false; `GetAutoLevelFollowers` 0x00666300 pushes the same byte]
#[test]
fn the_auto_level_default_is_the_partys() {
    let mut t = tree();
    assert_eq!(t.get("Party.AutoLevelDefault").as_deref(), Some("0"), "a new party's");
    t.auto_level_default = true;
    assert_eq!(t.get("Party.AutoLevelDefault").as_deref(), Some("1"));
    assert_eq!(t.get("Party.AutoLevelDefault.Value"), None, "a bool has no members");
    assert_eq!(t.get("Party.AutoLevelDefaults"), None);
    assert_eq!(
        t.get("Party.QuickbarLocked").as_deref(),
        Some("0"),
        "the HUD's members still read"
    );
}

/// `CharacterRecord.as` reads `GUI.SelectedChar.HeroicStats.<offset>.Total` (property id `1000 + offset`) and
/// `GUI.SelectedChar.HeroicPartyStats.<offset>.Total` (property id `2000 + offset`). Unwritten rows default to 0.
#[test]
fn heroic_and_heroic_party_stats_read_their_property_mirrors() {
    let mut t = tree();
    t.members[0].attributes.insert(1002, (0.0, 47.0));
    t.members[0].bases.insert(1002, (47.0, 0.0));
    t.members[0].attributes.insert(2005, (0.0, 128.0));
    t.members[0].bases.insert(2005, (128.0, 0.0));

    assert_eq!(t.get("GUI.SelectedChar.HeroicStats.2.Total").as_deref(), Some("47"));
    assert_eq!(t.get("GUI.SelectedChar.HeroicStats.2.Base").as_deref(), Some("47"));
    assert_eq!(t.get("GUI.SelectedChar.HeroicStats.9.Total").as_deref(), Some("0"));
    assert_eq!(
        t.get("GUI.SelectedChar.HeroicPartyStats.5.Total").as_deref(),
        Some("128")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.HeroicPartyStats.5.Base").as_deref(),
        Some("128")
    );
    assert_eq!(t.get("GUI.SelectedChar.HeroicPartyStats.9.Total").as_deref(), Some("0"));
    assert_eq!(t.get("GUI.SelectedChar.HeroicStats.-1.Total"), None);
}

/// Ability tooltips on both the quickbar (`Slot`) and spellbook/level-up (`ChainView`) read `Conditions`,
/// `ConditionMode`, `Speed`, prerequisites, `RequiresCombatTraining`, and `Warning`.
#[test]
fn ability_template_conditions_and_combat_training_resolve_on_slots_and_chains() {
    let mut t = tree();
    t.slots[0].columns.insert("Conditions", 3.0);
    t.slots[0].columns.insert("ConditionMode", 700.0);
    t.slots[0].columns.insert("Speed", 1.0);
    t.slots[0].columns.insert("PrereqLevel", 4.0);
    t.slots[0].columns.insert("PrereqAttributeID", 1.0);
    t.slots[0].columns.insert("PrereqAttributeValue", 18.0);
    t.slots[0].columns.insert("RequiresCombatTraining", 1.0);

    for (field, want) in [
        ("AbilityTemplate.Conditions", "3"),
        ("AbilityTemplate.ConditionMode", "700"),
        ("AbilityTemplate.Speed", "1"),
        ("AbilityTemplate.PrereqLevel", "4"),
        ("AbilityTemplate.PrereqAttributeID", "1"),
        ("AbilityTemplate.PrereqAttributeValue", "18"),
        ("AbilityTemplate.RequiresCombatTraining", "1"),
        ("Conditions", "3"),
        ("ConditionMode", "700"),
        ("Warning", "0"),
    ] {
        assert_eq!(
            t.get(&format!("GUI.SelectedChar.Stats.QuickSlots.0.{field}"))
                .as_deref(),
            Some(want),
            "{field}"
        );
    }

    t.full_screens.show_only(Screen::SpellsTalents);
    let mut chain = ChainView::default();
    chain.columns.insert("Conditions", 5.0);
    chain.columns.insert("ConditionMode", 701.0);
    chain.columns.insert("RequiresCombatTraining", 1.0);
    t.chains.insert(1, vec![chain]);
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.TalentChains.0.AbilityTemplate.RequiresCombatTraining")
            .as_deref(),
        Some("1")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.TalentChains.0.Conditions").as_deref(),
        Some("5")
    );
    assert_eq!(
        t.get("GUI.SelectedChar.Stats.TalentChains.0.ConditionMode").as_deref(),
        Some("701")
    );
}

#[test]
fn party_creature_effect_list_counts_resolve_for_members_summons_and_pool() {
    use crate::gui::views::{EffectIcon, Member};
    let mut t = tree();
    t.members[0].effects.push(EffectIcon {
        ability: 704,
        ..EffectIcon::default()
    });
    let mut wolf = Member {
        id: 55,
        ..Default::default()
    };
    wolf.effects.push(EffectIcon::default());
    wolf.effects.push(EffectIcon::default());
    t.summons[1] = Some(wolf.clone());
    t.pool_members.push(wolf);

    assert_eq!(t.count("Party.Members.0.EffectList"), 1);
    assert_eq!(t.count("Party.Summons.1.EffectList"), 2);
    assert_eq!(t.count("Party.Summons.0.EffectList"), 0);
    assert_eq!(t.count("Party.PoolMembers.0.EffectList"), 2);
}

#[test]
fn level_up_owns_only_chargen_and_creation_keeps_the_hero_id() {
    let mut t = tree();
    t.front_end = 1;
    t.hero = 130;
    assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("130"));
    assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Hero"));
    assert_eq!(t.chargen_creature_path("GUI.SelectedChar.Name"), None);

    t.chargen_creature = Some(Member {
        id: 7,
        name: "New".into(),
        ..Default::default()
    });
    assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("130"));
    t.full_screens.show_only(Screen::LevelUp);
    t.levelup = 99;
    assert_eq!(t.chargen_creature_path("CharGenCreature.ID"), Some(None));
    assert_eq!(t.get("GUI.SelectedChar.ID").as_deref(), Some("130"));
    assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("New"));

    t.levelup = 4;
    assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("4"));
    assert_eq!(t.get("CharGenCreature.Stats.QuickSlots.0").as_deref(), Some("11106"));
    assert_eq!(t.get("CharGenCreature.Stats.QuickSlots.0.Status").as_deref(), Some("1"));
    assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.0").as_deref(), Some("0"));
    assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.0.Status"), None);
    t.levelup = 7;
    assert_eq!(t.get("CharGenCreature.Stats.QuickSlots.0").as_deref(), Some("0"));
    assert_eq!(t.get("CharGenCreature.Stats.QuickSlots.0.Status"), None);
}

#[test]
fn level_up_reads_its_pool_creature_independently_of_the_controlled_member() {
    let mut t = tree();
    let mut follower = Member {
        id: 5,
        ..Default::default()
    };
    follower.attributes.insert(34, (0.0, 1.0));
    t.pool_members = vec![t.members[0].clone(), follower];
    t.full_screens.show_only(Screen::LevelUp);
    t.levelup = 5;
    assert!(t.creature(5).is_some());
    assert_eq!(t.get("GUI.SelectedChar.ID").as_deref(), Some("4"));
    assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("5"));
    assert_eq!(t.get("CharGenCreature.Attributes.34.Total").as_deref(), Some("1"));
}
