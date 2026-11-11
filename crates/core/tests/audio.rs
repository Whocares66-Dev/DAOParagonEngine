//! The sound manager's contracts, through core's public API only (DAOLib dev/AUDIO.md; the exe's addresses in each name).
//! A refactor that breaks one of these changes what is heard, so the test names the exe function it holds.

use paragon_core::GameMode;
use paragon_core::audio::{
    ChannelGroup, CutsceneStart, channel_group_position_ms, cutscene_start, scale_after_cutscene,
};

/// SoundEventInstance::Start 0x005BAC80, the cutscene block: in a conversation or a cutscene, an event whose category has no
/// VO in it is widened by the conversation scale and gets the `cutscene` parameter; three categories get the parameter only.
#[test]
fn sound_event_instance_start_cutscene_block() {
    let widened = CutsceneStart {
        scale: Some(1.8),
        cutscene_parameter: true,
    };
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        assert_eq!(cutscene_start(true, mode, "vfx", 1.0, Some(1.8)), Some(widened));
        assert_eq!(cutscene_start(true, mode, "VOambient", 1.0, Some(1.8)), None);
        for left_out in ["CRambient_ss", "dog_main", "dog_ambient"] {
            let block = cutscene_start(true, mode, left_out, 1.0, Some(1.8)).unwrap();
            assert_eq!((block.scale, block.cutscene_parameter), (None, true));
        }
    }
    assert_eq!(cutscene_start(true, GameMode::Explore, "vfx", 1.0, Some(1.8)), None);
    assert_eq!(cutscene_start(false, GameMode::Dialog, "vfx", 1.0, Some(1.8)), None);
    assert_eq!(cutscene_start(true, GameMode::Dialog, "vfx", 1.8, Some(1.8)), None);
}

/// SoundManager::Update 0x005BD970: the widening ends with the conversation or the cutscene.
#[test]
fn sound_manager_update_ends_the_widening_outside_a_conversation() {
    assert_eq!(scale_after_cutscene(GameMode::Explore, 1.8), Some(1.0));
    assert_eq!(scale_after_cutscene(GameMode::Dialog, 1.8), None);
    assert_eq!(scale_after_cutscene(GameMode::Explore, 1.0), None);
}

/// GetChannelGroupPositionMs 0x005BF2C0: the first channel that answers, then the child groups depth first.
#[test]
fn get_channel_group_position_ms_asks_channels_then_children() {
    assert_eq!(channel_group_position_ms(None), None);
    let group = ChannelGroup {
        channels: vec![None, Some(40)],
        groups: vec![ChannelGroup {
            channels: vec![Some(7)],
            groups: vec![],
        }],
    };
    assert_eq!(channel_group_position_ms(Some(&group)), Some(40));
    let children = ChannelGroup {
        channels: vec![],
        groups: group.groups.clone(),
    };
    assert_eq!(channel_group_position_ms(Some(&children)), Some(7));
}

/// CClientExoApp::SetPaused 0x005D6740: pausing in the GUI mode holds the three speech categories, unpausing releases them in
/// every mode, and pausing in any other mode holds none (it plays the OnGamePause duck instead).
#[test]
fn client_exo_app_set_paused_categories() {
    use paragon_core::audio::set_paused_categories;
    let speech = ["VOambient", "VOconversation", "VOnarration"];
    let (names, held) = set_paused_categories(true, GameMode::Gui).unwrap();
    assert_eq!((names, held), (&speech[..], true));
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Loading,
    ] {
        assert_eq!(set_paused_categories(true, mode), None);
        assert_eq!(set_paused_categories(false, mode), Some((&speech[..], false)));
    }
    assert_eq!(set_paused_categories(false, GameMode::Gui), Some((&speech[..], false)));
}

/// GameModePartyPicker::Enter 0x0076CF40 and Leave 0x0076BEC0: entering holds `ambient` and `vfxamb_combat`, leaving releases them.
#[test]
fn game_mode_party_picker_enter_and_leave_hold_the_ambience() {
    use paragon_core::audio::party_picker_categories;
    let held = ["ambient", "vfxamb_combat"];
    assert_eq!(
        party_picker_categories(GameMode::Explore, GameMode::PartyPicker),
        Some((&held[..], true))
    );
    assert_eq!(
        party_picker_categories(GameMode::PartyPicker, GameMode::Explore),
        Some((&held[..], false))
    );
    assert_eq!(party_picker_categories(GameMode::Explore, GameMode::Combat), None);
    assert_eq!(
        party_picker_categories(GameMode::PartyPicker, GameMode::PartyPicker),
        None
    );
}

/// EventCategoryI::setPaused (fmod_event.dll 0x10008D10) on a channel group under its parent's (0x10008555): a pause reaches
/// the three categories that have a parent, and no others; the child's own pause is its own.
#[test]
fn event_category_set_paused_reaches_the_children() {
    use paragon_core::audio::{category_is_paused, parent_category};
    for (child, parent) in [
        ("vfxamb_combat", "vfxambient"),
        ("rat_ambient", "CRambient_ss"),
        ("dog_ambient", "dog_main"),
    ] {
        assert_eq!(parent_category(child), Some(&parent.to_ascii_lowercase()[..]));
        let parent_lower = parent.to_ascii_lowercase();
        assert!(
            category_is_paused(child, |c| c == parent_lower),
            "{child} under {parent}"
        );
        assert!(
            !category_is_paused(parent, |c| c == child),
            "a child's pause does not reach its parent"
        );
        assert!(category_is_paused(child, |c| c == child));
    }
    assert_eq!(parent_category("ambient"), None);
    assert!(!category_is_paused("ambient", |c| c == "vfxambient"));
}

/// SetSoundSet 0x006BD0E0 at 0x006BD1EB: a project with `Disable2DAProbabilities` at 1 raises the creature's flag (+0x969),
/// and nothing lowers it, though its set is changed; a thing that is not a creature has none.
#[test]
fn set_sound_set_disable_2da_probabilities_flag_is_raised_and_stays() {
    use paragon_core::{World, ignores_2da_probabilities, set_ignores_2da_probabilities, set_sound_set};
    let mut world = World::default();
    let hero = world.hero();
    assert!(!ignores_2da_probabilities(&world, hero));
    set_sound_set(&mut world, hero, "ss_pc_mhuman_wise", false);
    set_ignores_2da_probabilities(&mut world, hero);
    assert!(ignores_2da_probabilities(&world, hero));
    set_sound_set(&mut world, hero, "ss_pc_default", false);
    assert!(ignores_2da_probabilities(&world, hero));
    assert!(!ignores_2da_probabilities(&world, 999_999));
}
