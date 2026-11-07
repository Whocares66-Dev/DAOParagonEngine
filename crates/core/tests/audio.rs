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
