//! `SoundManager`'s rules over its event instances: what an event's path resolves to (a voice line through its
//! project's templates), the cutscene scale and a channel group's position.

use paragon_types::GameMode;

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
    /// [`get_event_path`](crate::music_ducks::get_event_path) puts back in the template's path.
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
        let narrated = resolve_voice_template("bank/VO/1_m", templates(&lists)).unwrap();
        assert_eq!(
            (narrated.template.as_str(), narrated.index),
            ("bank/vo/VOambient_ss", 0)
        );
        assert_eq!(resolve_voice_template("bank/VO/9_m", templates(&lists)), None);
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

    /// `GetChannelGroupPositionMs` 0x005BF2C0: no group (0x005BF2CA), or one with no channel and no child, has none; a
    /// channel `getChannel` fails on, or that is null, is a None (0x005BF2FE, 0x005BF306); the first channel that
    /// answers, 0 included, ends the walk (0x005BF313), the channels before the children; with none, the children are
    /// asked in order, each down to its own children first (0x005BF32B..0x005BF362).
    #[test]
    fn get_channel_group_position_ms_asks_the_channels_then_the_children_depth_first() {
        let leaf = |c: Vec<Option<u32>>| ChannelGroup {
            channels: c,
            groups: vec![],
        };
        let group = |channels, groups| ChannelGroup { channels, groups };
        assert_eq!(channel_group_position_ms(None), None);
        let cases = [
            (ChannelGroup::default(), None),
            (leaf(vec![None, Some(250), Some(900)]), Some(250)),
            (group(vec![Some(3)], vec![leaf(vec![Some(9)])]), Some(3)),
            (
                group(
                    vec![None],
                    vec![group(vec![], vec![leaf(vec![Some(7)])]), leaf(vec![Some(9)])],
                ),
                Some(7),
            ),
            (
                group(
                    vec![None],
                    vec![
                        group(vec![None], vec![leaf(vec![Some(0), Some(500)])]),
                        leaf(vec![Some(100)]),
                    ],
                ),
                Some(0),
            ),
            (
                group(
                    vec![None, Some(700)],
                    vec![
                        group(vec![None], vec![leaf(vec![Some(0), Some(500)])]),
                        leaf(vec![Some(100)]),
                    ],
                ),
                Some(700),
            ),
        ];
        for (tree, position) in cases {
            assert_eq!(channel_group_position_ms(Some(&tree)), position, "{tree:?}");
        }
    }
}
