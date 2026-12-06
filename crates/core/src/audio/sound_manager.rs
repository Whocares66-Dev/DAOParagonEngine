//! `SoundManager`'s rules over its event instances: what an event's path resolves to (a voice line through its
//! project's templates), the cutscene scale and a channel group's position.

use crate::gui::GameMode;

// --- The sound manager's rules over its event instances
// -----------------------------------------------------------------

/// The category a music event is made in (the string at 0x00AFEC1C).
const MUSIC_CATEGORY: &str = "music";
/// The one group a `music` event may be played from as a sound (the string at 0x00AFEC68).
const CUTSCENE_GROUP: &str = "cutscene";

/// `SoundEventInstance::Resolve` (0x005BA530) refuses an event of the `music` category (0x005BABC3) whose group is not
/// `cutscene` (0x005BABF8; the refusal at 0x005BAC30): the music plays through the theme, and a sound of it only as a
/// cutscene's switch event. Both names are compared exactly. The group is the event's own, the folder its path names
/// last.
pub fn resolves_in_its_group(path: &str, category: &str) -> bool {
    let group = path.rsplit('/').nth(1).unwrap_or("");
    category != MUSIC_CATEGORY || group == CUTSCENE_GROUP
}

// --- A voice line through its project's templates (Resolve's fallback)
// ---------------------------------------------------

/// The voice templates `SoundEventInstance::Resolve` (0x005BA530) tries, in this order, for a voice line with no event
/// of its own (`g_voiceCategoryNames`, the table at 0x00BF9820: its four strings at 0x00AFEB74, 0x00AFEB60, 0x00AFEB44
/// and 0x00AFEB2C). DAOLib's dev/AUDIO.md lists them in another order; the exe's table is this one.
pub const VOICE_TEMPLATES: [&str; 4] = ["VOconversation", "VOambient", "VOambient_ss", "VOnarration"];

/// The template event's user property that lists its lines (`g_allLinesListName`): their names, `;` between them.
pub const ALL_LINES_LIST: &str = "all_lines_list";

/// The longest a name of `all_lines_list` is read: the fallback copies each into a buffer of 16 bytes with its
/// terminator (`char token[16]`, the index held at 15 once it reaches it), so a longer name is cut to its first 15
/// bytes.
const LIST_NAME_MAX: usize = 15;

/// The folder a voice line's template lies in and the line's name: the path up to and with its last slash, lower-cased
/// (`ToLowerAscii`), and what follows (`find_last_of(L"/")`); none where the folder has no `/vo/` past its first
/// character (`prefix.Find(L"/vo/", 0) > 0`, after the lower-casing, so any case of the path's `VO`) or the path no
/// slash.
fn voice_folder(path: &str) -> Option<(String, &str)> {
    let slash = path.rfind('/')?;
    let folder = path[..=slash].to_ascii_lowercase();
    folder
        .find("/vo/")
        .is_some_and(|at| at > 0)
        .then(|| (folder, &path[slash + 1..]))
}

/// The place of `line` in a template's `all_lines_list`, counted from 0: the list split at each `;` (an empty name
/// between two counts as one), each name cut to its first `LIST_NAME_MAX` bytes, compared with the whole line name byte
/// for byte (`strcmp`), so a line of a longer name is never found.
pub fn line_index(all_lines_list: &str, line: &str) -> Option<usize> {
    all_lines_list
        .split(';')
        .position(|name| &name.as_bytes()[..name.len().min(LIST_NAME_MAX)] == line.as_bytes())
}

/// A voice line found in one of its project's templates: what `Resolve`'s fallback hands the event's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateLine {
    /// The template event's path, the line's folder lower-cased and the template's name (`Format(L"%s%s")`): the path
    /// the content loads (`LoadEvent` 0x005C3390 keeps it at +0x1C).
    pub template: String,
    /// The line's place in the template's list: the entry the template's programmer-selected sound definitions play
    /// (`SetSoundDefIndex` 0x005BEFA0 stores it at +0xC8; the select-index callback 0x005BF000 hands it to FMOD).
    pub index: usize,
    /// The line's name, the path's last part (`SetSoundDefIndex`'s name, +0xAC), which
    /// [`get_event_path`](crate::audio::music_ducks::get_event_path) puts back in the template's path.
    pub line: String,
}

/// `SoundEventInstance::Resolve` (0x005BA530)'s fallback for a path with no event of its own: a voice line's path
/// (`voice_folder`) is looked for in its folder's templates in [`VOICE_TEMPLATES`]' order, and the first template that
/// loads, has an `all_lines_list` and holds the line ([`line_index`]) plays it. `all_lines_list` answers a template
/// event's path with its list, none where the project has no such event or the event no such text property (each then
/// passed over). The caller stops every instance named as the asked path first (`StopByPath` 0x005BA100) and plays the
/// template's event with the line's entry. `SoundManager::EventExists` (0x005BBBD0) asks the same, with no stop.
pub fn resolve_voice_template<S: AsRef<str>>(
    path: &str,
    mut all_lines_list: impl FnMut(&str) -> Option<S>,
) -> Option<TemplateLine> {
    let (folder, line) = voice_folder(path)?;
    VOICE_TEMPLATES.iter().find_map(|template| {
        let template = format!("{folder}{template}");
        let index = line_index(all_lines_list(&template)?.as_ref(), line)?;
        Some(TemplateLine {
            template,
            index,
            line: line.to_owned(),
        })
    })
}

/// What `SoundEventInstance::Start`'s cutscene block (0x005BAD48..0x005BADF9) does to an event as it starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutsceneStart {
    /// The instance's max-distance scale (+0x34) becomes this (`sound_settings` row 14 through the manager's +0x2C) and
    /// `ApplyMaxDistanceScale` (0x005B6AF0) runs; none for the three categories left out.
    pub scale: Option<f32>,
    /// The event's parameter `cutscene` (0x00AFEC68) is set to 1.0 in every case of the block (0x005BAD86 is the last
    /// test before it).
    pub cutscene_parameter: bool,
}

/// The block, for an event started with the cutscene scale asked (0x005BAD48): in the manager's modes 4 and 5
/// (0x005BAD56, 0x005BAD5B), the category without `VO` anywhere in it (0x005BAD6F: `Find` below 0), with the scale
/// still 1.0 (0x005BAD7E). Of the categories `CRambient_ss` (0x00AFECF4), `dog_main` (0x00AFECE0) and `dog_ambient`
/// (0x00AFECC8) none is widened (0x005BAD98, 0x005BADAA, 0x005BADBC); the parameter is set for them too. `None` where
/// the block is skipped.
pub fn cutscene_start(
    asked: bool,
    mode: GameMode,
    category: &str,
    scale_now: f32,
    conversation_scale: Option<f32>,
) -> Option<CutsceneStart> {
    if !asked || !mode.is_dialog_or_cutscene() || category.contains("VO") || scale_now != 1.0 {
        return None;
    }
    let left_out = matches!(category, "CRambient_ss" | "dog_main" | "dog_ambient");
    Some(CutsceneStart {
        scale: if left_out { None } else { conversation_scale },
        cutscene_parameter: true,
    })
}

/// The scale an instance holds once the manager's mode is neither 4 nor 5 (`SoundManager::Update` 0x005BD970): back to
/// 1.0, answered only when it changes (the scale is not 1.0 there), for `ApplyMaxDistanceScale` (0x005B6AF0) and the
/// `cutscene` parameter's reset to 0.0 to follow.
pub fn scale_after_cutscene(mode: GameMode, scale: f32) -> Option<f32> {
    (!mode.is_dialog_or_cutscene() && scale != 1.0).then_some(1.0)
}

/// A group of FMOD channels (`FMOD::ChannelGroup`), as `GetChannelGroupPositionMs` (0x005BF2C0) walks it: each channel
/// by the position `Channel::getPosition(.., FMOD_TIMEUNIT_MS)` gave, none where `getChannel` or `getPosition` failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelGroup {
    pub channels: Vec<Option<u32>>,
    pub groups: Vec<Self>,
}

/// The playback position, in ms, of the first channel that gives one: the group's channels in order (0x005BF313), then
/// each child group depth first (0x005BF359); none for no group (0x005BF2C0).
pub fn channel_group_position_ms(group: Option<&ChannelGroup>) -> Option<u32> {
    let group = group?;
    group
        .channels
        .iter()
        .find_map(|c| *c)
        .or_else(|| group.groups.iter().find_map(|g| channel_group_position_ms(Some(g))))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SoundEventInstance::Start 0x005BAD48..0x005BADF9.
    #[test]
    fn the_cutscene_block_widens_non_vo_sounds_in_modes_4_and_5_and_sets_the_parameter() {
        let go = |asked, mode, cat: &str, now, row| cutscene_start(asked, mode, cat, now, row);
        let widened = CutsceneStart {
            scale: Some(1.8),
            cutscene_parameter: true,
        };
        // 0x005BAD48: not asked, skipped.
        assert_eq!(go(false, GameMode::Cutscene, "vfx", 1.0, Some(1.8)), None);
        // 0x005BAD59 and 0x005BAD5E: modes 4 and 5 only.
        assert_eq!(go(true, GameMode::Dialog, "vfx", 1.0, Some(1.8)), Some(widened));
        assert_eq!(go(true, GameMode::Cutscene, "vfx", 1.0, Some(1.8)), Some(widened));
        assert_eq!(go(true, GameMode::Explore, "vfx", 1.0, Some(1.8)), None);
        // 0x005BAD76: a category with VO in it is skipped, wherever it is.
        assert_eq!(go(true, GameMode::Dialog, "VOambient", 1.0, Some(1.8)), None);
        assert_eq!(go(true, GameMode::Dialog, "xVOx", 1.0, Some(1.8)), None);
        assert!(go(true, GameMode::Dialog, "vo_lower", 1.0, Some(1.8)).is_some());
        // 0x005BAD86: a scale already set is skipped.
        assert_eq!(go(true, GameMode::Dialog, "vfx", 1.8, Some(1.8)), None);
        // 0x005BAD98, 0x005BADAA, 0x005BADBC: three categories keep their scale but get the parameter.
        for cat in ["CRambient_ss", "dog_main", "dog_ambient"] {
            assert_eq!(
                go(true, GameMode::Cutscene, cat, 1.0, Some(1.8)),
                Some(CutsceneStart {
                    scale: None,
                    cutscene_parameter: true
                })
            );
        }
        // No row 14 in the table: nothing to widen by.
        assert_eq!(go(true, GameMode::Dialog, "vfx", 1.0, None).unwrap().scale, None);
    }

    // SoundManager::Update 0x005BD970.
    #[test]
    fn the_scale_goes_back_to_1_once_the_mode_is_neither_dialog_nor_cutscene() {
        assert_eq!(scale_after_cutscene(GameMode::Explore, 1.8), Some(1.0));
        assert_eq!(scale_after_cutscene(GameMode::Explore, 1.0), None);
        assert_eq!(scale_after_cutscene(GameMode::Dialog, 1.8), None);
        assert_eq!(scale_after_cutscene(GameMode::Cutscene, 1.8), None);
    }

    // GetChannelGroupPositionMs 0x005BF2C0.
    #[test]
    fn a_channel_groups_position_is_the_first_channels_then_the_children_depth_first() {
        // 0x005BF2CA: no group; 0x005BF2E0: a group whose channel count cannot be had has no channels here; 0x005BF2EE:
        // no channels, so the children; 0x005BF2FE and 0x005BF306: a channel `getChannel` fails on, or that is null, is
        // a None.
        assert_eq!(channel_group_position_ms(None), None);
        let leaf = |c: Vec<Option<u32>>| ChannelGroup {
            channels: c,
            groups: vec![],
        };
        // 0x005BF313: the first channel that answers, the failed ones skipped.
        assert_eq!(
            channel_group_position_ms(Some(&leaf(vec![None, Some(250), Some(900)]))),
            Some(250)
        );
        // 0x005BF31C: the next channel; 0x005BF32B and 0x005BF333: no groups (getNumGroups failing, or none) is false;
        // 0x005BF343 and 0x005BF34B: a child `getGroup` fails on, or that is null, is not in the tree; 0x005BF359: a
        // child that answers ends the walk; 0x005BF362: the next child. No channel answers, the children are asked in
        // order, each down to its own children first.
        let tree = ChannelGroup {
            channels: vec![None],
            groups: vec![
                ChannelGroup {
                    channels: vec![],
                    groups: vec![leaf(vec![Some(7)])],
                },
                leaf(vec![Some(9)]),
            ],
        };
        assert_eq!(channel_group_position_ms(Some(&tree)), Some(7));
        assert_eq!(channel_group_position_ms(Some(&ChannelGroup::default())), None);
        // The channels come before the children.
        let both = ChannelGroup {
            channels: vec![Some(3)],
            groups: vec![leaf(vec![Some(9)])],
        };
        assert_eq!(channel_group_position_ms(Some(&both)), Some(3));
    }

    /// Fixture: a project's templates by path, each with its `all_lines_list`.
    fn templates<'a>(lists: &'a [(&'a str, &'a str)]) -> impl FnMut(&str) -> Option<&'a str> {
        move |path: &str| lists.iter().find(|(p, _)| *p == path).map(|(_, list)| *list)
    }

    // Resolve 0x005BA530's fallback: the table at 0x00BF9820 is tried in its order, VOconversation, VOambient,
    // VOambient_ss, VOnarration; the first template holding the line takes it, at its place in that template's list.
    #[test]
    fn resolve_0x005ba530_a_line_takes_the_first_template_of_the_tables_order_that_holds_it() {
        let lists = [
            ("bank/vo/VOnarration", "1_m"),
            ("bank/vo/VOambient_ss", "1_m;2_m"),
            ("bank/vo/VOambient", "3_m;2_m"),
            ("bank/vo/VOconversation", "do not delete me"),
        ];
        let found = resolve_voice_template("bank/VO/2_m", templates(&lists)).unwrap();
        assert_eq!(
            found,
            TemplateLine {
                template: "bank/vo/VOambient".into(),
                index: 1,
                line: "2_m".into(),
            }
        );
        assert_eq!(
            VOICE_TEMPLATES,
            ["VOconversation", "VOambient", "VOambient_ss", "VOnarration"]
        );
        let narrated = resolve_voice_template("bank/VO/1_m", templates(&lists)).unwrap();
        assert_eq!(
            (narrated.template.as_str(), narrated.index),
            ("bank/vo/VOambient_ss", 0)
        );
        assert_eq!(resolve_voice_template("bank/VO/9_m", templates(&lists)), None);
    }

    // The folder is lower-cased before `/vo/` is looked for (`ToLowerAscii`, then `Find(L"/vo/", 0) > 0`): any case of
    // the path's `VO` is a voice folder, one that begins the path is not, and the template's path is the folder
    // lower-cased.
    #[test]
    fn resolve_0x005ba530_only_a_vo_folder_past_the_paths_start_is_a_voice_folder() {
        let lists = [("bank/vo/VOconversation", "1_m"), ("/vo/VOconversation", "1_m")];
        assert_eq!(
            resolve_voice_template("Bank/Vo/1_m", |p: &str| {
                assert!(p.starts_with("bank/vo/"), "{p}");
                templates(&lists)(p)
            })
            .map(|t| t.template),
            Some("bank/vo/VOconversation".into())
        );
        assert_eq!(resolve_voice_template("/vo/1_m", templates(&lists)), None);
        assert_eq!(resolve_voice_template("bank/sfx/1_m", templates(&lists)), None);
        assert_eq!(resolve_voice_template("1_m", templates(&lists)), None);
    }

    // The list is split at each `;` and the index counts every name, an empty one too; each name is cut to 15 bytes
    // (its 16-byte buffer), and compared with the whole line name (`strcmp`), case and all.
    #[test]
    fn resolve_0x005ba530_the_list_counts_every_name_and_reads_15_bytes_of_each() {
        assert_eq!(line_index("a;;b", "b"), Some(2));
        assert_eq!(line_index("a;;b", ""), Some(1));
        assert_eq!(line_index("", ""), Some(0));
        assert_eq!(line_index("179932_m;179933_m", "179933_m"), Some(1));
        assert_eq!(line_index("179932_M", "179932_m"), None);
        assert_eq!(line_index("0123456789abcdefgh;x", "0123456789abcde"), Some(0));
        assert_eq!(line_index("0123456789abcdefgh", "0123456789abcdefgh"), None);
    }

    // A template the project lacks, or one without the list, is passed over for the next in the table.
    #[test]
    fn resolve_0x005ba530_a_template_without_its_list_is_passed_over() {
        let found = resolve_voice_template("bank/VO/1_m", |p: &str| {
            (p == "bank/vo/VOnarration").then_some(String::from("1_m"))
        });
        assert_eq!(found.map(|t| t.template), Some("bank/vo/VOnarration".into()));
    }
}

/// The sound manager's contracts, through core's public API only (DAOLib dev/AUDIO.md; the exe's addresses in each
/// name). A refactor that breaks one of these changes what is heard, so the test names the exe function it holds.
#[cfg(test)]
mod audio_tests {
    use crate::audio::sound_manager::ChannelGroup;
    use crate::audio::sound_manager::CutsceneStart;
    use crate::audio::sound_manager::channel_group_position_ms;
    use crate::audio::sound_manager::cutscene_start;
    use crate::audio::sound_manager::scale_after_cutscene;
    use crate::gui::GameMode;

    /// SoundEventInstance::Start 0x005BAC80, the cutscene block: in a conversation or a cutscene, an event whose
    /// category has no VO in it is widened by the conversation scale and gets the `cutscene` parameter; three
    /// categories get the parameter only.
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

    /// SoundEventInstance::Start 0x005BAD56/0x005BAD5B: only the modes 4 and 5; 0x005BAD76: `VO` found anywhere, case
    /// and all; 0x005BAD86: a scale of NaN fails the equality (`JP`) and skips the block.
    #[test]
    fn the_cutscene_block_asks_modes_4_and_5_no_vo_and_a_scale_of_exactly_one() {
        /// Fixture: the conversation scale.
        const WIDE: f32 = 1.8;
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Loading,
        ] {
            assert_eq!(cutscene_start(true, mode, "vfx", 1.0, Some(WIDE)), None, "{mode:?}");
        }
        assert_eq!(
            cutscene_start(true, GameMode::Cutscene, "creatureVO_x", 1.0, Some(WIDE)),
            None
        );
        let lower = cutscene_start(true, GameMode::Cutscene, "voambient", 1.0, Some(WIDE)).unwrap();
        assert_eq!(lower.scale, Some(WIDE), "`vo` in lower case is no `VO`");
        assert_eq!(
            cutscene_start(true, GameMode::Dialog, "vfx", f32::NAN, Some(WIDE)),
            None
        );
        assert_eq!(cutscene_start(true, GameMode::Dialog, "vfx", 0.5, Some(WIDE)), None);
    }

    /// 0x005BAD98..0x005BADC7: the three categories are left unwidened by exact, case-sensitive name (the whole-string
    /// not-equal 0x004C0E80); another case is widened. 0x005BADCC..0x005BADF1: the `cutscene` parameter in every case.
    #[test]
    fn the_three_left_out_categories_are_matched_exactly_and_all_get_the_parameter() {
        /// Fixture: the conversation scale.
        const WIDE: f32 = 1.8;
        for name in ["crambient_ss", "Dog_main", "dog_ambient2", "CRambient"] {
            let block = cutscene_start(true, GameMode::Dialog, name, 1.0, Some(WIDE)).unwrap();
            assert_eq!(
                block,
                CutsceneStart {
                    scale: Some(WIDE),
                    cutscene_parameter: true
                },
                "{name}"
            );
        }
        for name in ["CRambient_ss", "dog_main", "dog_ambient"] {
            let block = cutscene_start(true, GameMode::Cutscene, name, 1.0, Some(WIDE)).unwrap();
            assert_eq!(
                block,
                CutsceneStart {
                    scale: None,
                    cutscene_parameter: true
                },
                "{name}"
            );
        }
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
            groups: group.groups,
        };
        assert_eq!(channel_group_position_ms(Some(&children)), Some(7));
    }
}
