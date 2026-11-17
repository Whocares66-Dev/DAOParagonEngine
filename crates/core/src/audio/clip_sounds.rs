//! A clip's sounds: `AnimBase::KeepClipEventHandle` and `ReleaseClipAttachments`.

// --- A clip's sounds (AnimBase::KeepClipEventHandle 0x00A60260, ReleaseClipAttachments 0x00A603C0) -------------------------------------------

/// A clip's name: its file's, without the extension.
pub fn clip_name(file: &str) -> std::sync::Arc<str> {
    std::sync::Arc::from(file.strip_suffix(".ani").unwrap_or(file))
}

/// `AnimBase::KeepClipEventHandle` (0x00A60260): the sound `handle` is kept under the clip `name` (the multimap at the
/// AnimBase's +0x110, inserted at the end of the name's range by 0x00A5F570), unless the name's range already holds that
/// handle (the walk from `_Lbound` to `_Ubound` comparing each entry's +0x28 with it, 0x00A60328), so the same sound is
/// kept once per clip. A sound kept under another name is kept under this one too.
///
/// The exe's handle is the event the movement slot's instance holds (`SoundEventInstance::GetEvent`, written by
/// `PlayMovementSoundInstance` 0x006AA940 where `Start` succeeded), so a slot that plays again the event it holds passes
/// the handle it passed before. The app's handle is the voice a start made, new with each start: there the compare holds
/// only for a voice handed over twice, and a slot's earlier voices stay under the name, already stopped, until the clip's release.
///
/// Not ported: the null handle's early return (0x00A6028C): `PlayAnimationEventSound` (0x006B6290) passes the handle its
/// movement slot's `PlayMovementSoundInstance` set, null where nothing started, and the app keeps only sounds that started.
/// Nor the checked iterators' `_invalid_parameter_noinfo` guards, which never fire.
pub fn keep_clip_event_handle<V: PartialEq>(
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &std::sync::Arc<str>,
    handle: V,
) {
    if !attached.iter().any(|(n, v)| **n == **name && *v == handle) {
        attached.push((name.clone(), handle));
    }
}

/// The sounds kept under `name` leave `attached`, in the order they were kept: `ReleaseClipAttachments` stops each handle of
/// the key and erases it.
pub fn release_named<V>(attached: &mut Vec<(std::sync::Arc<str>, V)>, name: &str) -> Vec<V> {
    let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(attached).into_iter().partition(|(n, _)| &**n == name);
    *attached = kept;
    gone.into_iter().map(|(_, v)| v).collect()
}

/// `AnimBase::ReleaseClipAttachments` (0x00A603C0): the sounds kept under the clip `name` all leave `attached` (the map's
/// `erase` of the key at 0x00A6048F), but they are stopped (`SoundManager::StopEvent`, 0x00A60474) only where the clip's
/// length in whole milliseconds is above 0 (`GetNodeLengthByName` 0x00A5EE50, the `JLE` at 0x00A6043F): `length_seconds`
/// times the double 1000.0 at 0x00AEBC00 (the `FMUL` at 0x00A5EEA0), truncated (`_ftol2_sse`). The sounds of a shorter clip
/// are dropped but play on to their own end. Answers the sounds to stop, in the order they were kept.
///
/// Not ported: a clip no tree has (`GetNodeLengthByName`'s branch at 0x00A5EEC0, -1000 ms, nothing stopped). Each caller
/// finds the clip's tree first (`SetWeight` 0x00A6062C, `StopAnimation` 0x00A60716, `StopClipGroup` 0x00A60783), and
/// Paragon releases only clips that are nodes of the creature's graph, each with its own length. Nor the checked
/// iterators' `_invalid_parameter_noinfo` guards (0x00A603E3 to 0x00A60464), which never fire.
pub fn release_clip_attachments<V>(
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &str,
    length_seconds: f32,
) -> Vec<V> {
    let gone = release_named(attached, name);
    let length_ms = (f64::from(length_seconds) * f64::from(crate::ai::ai_slice::MS_PER_SECOND)) as i32;
    if length_ms > 0 { gone } else { Vec::new() }
}

#[cfg(test)]
mod clip_sound_tests {
    use super::*;

    // AnimBase::KeepClipEventHandle 0x00A60260 files a sound under its clip's name and ReleaseClipAttachments 0x00A603C0 stops
    // those of the name it is given, so a sound kept by one clip is not let go with another's.
    #[test]
    fn a_clip_let_go_releases_only_the_sounds_kept_under_its_name() {
        let walk: std::sync::Arc<str> = clip_name("mh_walk.ani");
        let idle: std::sync::Arc<str> = clip_name("mh_idle");
        assert_eq!(&*walk, "mh_walk");
        let mut attached = vec![(walk.clone(), 1), (idle.clone(), 2), (walk.clone(), 3)];
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![1, 3]);
        assert_eq!(attached, vec![(idle, 2)]);
        assert!(release_named(&mut attached, "mh_walk").is_empty());
    }

    fn kept() -> Vec<(std::sync::Arc<str>, u32)> {
        let (walk, idle) = (clip_name("mh_walk"), clip_name("mh_idle"));
        vec![(walk.clone(), 1), (idle, 2), (walk, 3)]
    }

    /// `ReleaseClipAttachments` (0x00A603C0, the erase at 0x00A6048F): every sound under the clip's name leaves the kept sounds,
    /// whatever the clip's length; the others' stay.
    #[test]
    fn release_clip_attachments_0x00a603c0_erases_the_clips_sounds_at_any_length() {
        for length in [1.0, 0.0, -1.0] {
            let mut attached = kept();
            release_clip_attachments(&mut attached, "mh_walk", length);
            assert_eq!(attached, vec![(clip_name("mh_idle"), 2)], "length {length}");
        }
    }

    /// 0x00A603C0: a clip with length above 0 ms (the JLE at 0x00A6043F) has its sounds stopped (StopEvent at 0x00A60474), in the
    /// order they were kept.
    #[test]
    fn release_clip_attachments_0x00a603c0_stops_a_clips_sounds_in_order() {
        let mut attached = kept();
        assert_eq!(release_clip_attachments(&mut attached, "mh_walk", 1.5), vec![1, 3]);
    }

    /// 0x00A603C0: a clip of 0 ms or less has its sounds dropped unstopped: they play on.
    #[test]
    fn release_clip_attachments_0x00a603c0_stops_nothing_of_a_clip_without_length() {
        for length in [0.0, -1.0] {
            let mut attached = kept();
            assert!(
                release_clip_attachments(&mut attached, "mh_walk", length).is_empty(),
                "length {length}"
            );
            assert_eq!(attached.len(), 1);
        }
    }

    /// `GetNodeLengthByName` (0x00A5EE50): seconds times 1000 (0x00A5EEA0), truncated (`_ftol2_sse`). A clip under 1 ms is 0 ms
    /// and stops nothing; one of 1 ms stops its sounds.
    #[test]
    fn release_clip_attachments_0x00a603c0_truncates_the_length_to_whole_milliseconds() {
        let one_ms = 1.0 / crate::ai::ai_slice::MS_PER_SECOND;
        let mut attached = kept();
        assert!(release_clip_attachments(&mut attached, "mh_walk", 0.9 * one_ms).is_empty());
        let mut attached = kept();
        assert_eq!(release_clip_attachments(&mut attached, "mh_walk", one_ms), vec![1, 3]);
        let mut attached = kept();
        assert!(release_clip_attachments(&mut attached, "mh_walk", -0.9 * one_ms).is_empty());
    }

    /// `KeepClipEventHandle` (0x00A60260, the insert at 0x00A60381): a handle new to the clip's name is kept under it, and
    /// its release answers it.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_new_handle_under_the_name() {
        let walk = clip_name("mh_walk");
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &walk, 7);
        assert_eq!(attached, vec![(walk.clone(), 7)]);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![7]);
    }

    /// 0x00A60260 (the compare at 0x00A60328): a handle the name already holds is not kept again, so its release answers it once.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_handle_once_per_name() {
        let walk = clip_name("mh_walk");
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &walk, 7);
        keep_clip_event_handle(&mut attached, &walk, 7);
        assert_eq!(attached.len(), 1);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![7]);
    }

    /// 0x00A60260: only the name's own range is searched (`_Lbound` to `_Ubound`), so a handle another clip holds is kept
    /// under this one too.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_handle_another_name_holds() {
        let (walk, idle) = (clip_name("mh_walk"), clip_name("mh_idle"));
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &idle, 7);
        keep_clip_event_handle(&mut attached, &walk, 7);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![7]);
        assert_eq!(release_named(&mut attached, "mh_idle"), vec![7]);
    }

    /// 0x00A5F570 inserts at the end of the key's range: a name's handles are released in the order they were kept.
    #[test]
    fn keep_clip_event_handle_0x00a60260_releases_in_the_order_kept() {
        let walk = clip_name("mh_walk");
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        for h in [3, 1, 2] {
            keep_clip_event_handle(&mut attached, &walk, h);
        }
        assert_eq!(release_clip_attachments(&mut attached, "mh_walk", 1.0), vec![3, 1, 2]);
    }

    /// 0x00A60260 after `ReleaseClipAttachments` (0x00A603C0, the erase at 0x00A6048F): the release empties the name's range,
    /// so a handle the name held before it is kept anew (the range's emptiness at 0x00A602EC), at any clip length.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_handle_again_after_the_names_release() {
        let walk = clip_name("mh_walk");
        for length in [1.0, 0.0] {
            let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
            keep_clip_event_handle(&mut attached, &walk, 7);
            release_clip_attachments(&mut attached, "mh_walk", length);
            keep_clip_event_handle(&mut attached, &walk, 7);
            assert_eq!(attached, vec![(walk.clone(), 7)], "length {length}");
        }
    }

    /// 0x00A60260: keeping under one name leaves the other names' handles as they were.
    #[test]
    fn keep_clip_event_handle_0x00a60260_leaves_other_names_alone() {
        let (walk, idle) = (clip_name("mh_walk"), clip_name("mh_idle"));
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &idle, 2);
        keep_clip_event_handle(&mut attached, &walk, 5);
        keep_clip_event_handle(&mut attached, &walk, 6);
        assert_eq!(release_named(&mut attached, "mh_idle"), vec![2]);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![5, 6]);
    }

    /// 0x00A603C0 (0x00A6042D): a clip with nothing kept under its name does nothing.
    #[test]
    fn release_clip_attachments_0x00a603c0_of_a_clip_with_nothing_kept_does_nothing() {
        let mut attached = kept();
        assert!(release_clip_attachments(&mut attached, "mh_run", 1.0).is_empty());
        assert_eq!(attached, kept());
    }
}
