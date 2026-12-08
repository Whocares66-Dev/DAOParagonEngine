//! Skip requests from the keyboard and remote control.

use crate::conversation::cutscene::Cutscenes;
use crate::conversation::dialogue::open_conversation::Dialogue;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// What the skip reads of the app beside the rules: the keys, and the remote control's choice.
#[derive(SystemParam)]
pub(in crate::conversation::cutscene) struct SkipKeys<'w, 's> {
    keys: MessageReader<'w, 's, crate::input::KeyMessage>,
    input: ResMut<'w, crate::conversation::dialogue::DialogueInput>,
}

/// The skip (or the remote control's): a script's cutscene to its next skip marker, else to its end, on
/// `SkipCutsceneMessage` (Escape, the cutscene mode's); a line's cut to its next skip marker, else its replies offered
/// at once, on `SkipDialogMessage` (Escape, the conversation mode's), for as long as the line's cut plays. Only the
/// line skip that offers replies needs an exclusive command, because availability conditions can run scripts.
pub(in crate::conversation::cutscene) fn skip(
    mut commands: Commands,
    frame: Option<SkipKeys>,
    cutscenes: Option<ResMut<Cutscenes>>,
    dialogue: Option<Res<Dialogue>>,
    movies: Option<ResMut<crate::ui::video::Movies>>,
    music: Option<MessageWriter<crate::audio::music::MusicCommand>>,
) {
    let (Some(mut f), Some(mut cutscenes), Some(mut movies)) = (frame, cutscenes, movies) else {
        return;
    };
    let asked = cutscenes.skip;
    if asked {
        cutscenes.skip = false;
    }
    let (cut, dialog) = f.keys.read().fold((false, false), |(c, d), m| match m {
        crate::input::KeyMessage::SkipCutscene => (true, d),
        crate::input::KeyMessage::SkipDialog => (c, true),
        _ => (c, d),
    });
    let Some(playing) = cutscenes.playing.as_ref() else {
        return;
    };
    let line = playing.line.is_some();
    // A line's cut is played by the conversation, whose Skip it is: with none there is no Skip to take.
    if line && dialogue.is_none() {
        return;
    }
    let pressed = if line { dialog } else { cut };
    // A line's cut plays (state 3) from its start to the next line, holding its last frame: the conversation's Skip
    // asks it for its next marker all that while, after the replies are offered too (0x0068DC9F). The remote control's
    // skip (a given 0) is the key's; while the cut holds the replies any choice given skips, as there is none to
    // choose.
    let given = line
        && match f.input.0 {
            Some(0) => true,
            Some(_) => dialogue.as_ref().is_some_and(|d| d.mode.cut_holds_replies()),
            None => false,
        };
    if given {
        f.input.0 = None;
    }
    if !(asked || pressed || given) {
        return;
    }
    if line {
        // Offering replies can execute NSS conditions. Keep only that call exclusive, at this system's flush.
        commands.queue(skip_dialogue);
        return;
    }
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    let sought = playing.skip_cutscene();
    if sought {
        // The clock's next update goes to the marker and resets the actors (`update`).
        info!("cutscene {}: seeking to its next skip marker", playing.name);
        return;
    }
    // No marker left: the music hands back to `main` (SeekToNextSkipMarker 0x007CF2E0), from either skip (0x0068DCA8,
    // 0x00691E23).
    if let Some(mut music) = music {
        music.write(crate::audio::music::MusicCommand::ReturnToMain);
    }
    // A seek stops the movie in its own step; a skip to the end stops it here before the cut is let go.
    movies.skip_cut();
    info!("cutscene {} skipped to its end", playing.name);
}

/// A line skip offers replies whose availability conditions can run arbitrary scripts.
fn skip_dialogue(world: &mut World) {
    use paragon_core::conversation::dialogue_mode::SkipDialog;
    let mut cutscenes = world.resource_mut::<Cutscenes>();
    let Some(mut playing) = cutscenes.bypass_change_detection().playing.take() else {
        return;
    };
    let result = Dialogue::cut_skipped(world, &mut || playing.player.seek_to_next_skip_marker());
    let changed = match result {
        Some(SkipDialog::Sought) => {
            info!("cutscene {}: seeking to its next skip marker", playing.name);
            true
        }
        Some(SkipDialog::Passed { cut_skipped: true, .. }) => {
            playing.player.mark_skipped_to_end();
            true
        }
        _ => false,
    };
    let mut cutscenes = world.resource_mut::<Cutscenes>();
    cutscenes.bypass_change_detection().playing = Some(playing);
    if changed {
        cutscenes.set_changed();
    }
    if matches!(result, Some(SkipDialog::Passed { .. })) {
        world.write_message(crate::audio::music::MusicCommand::ReturnToMain);
    }
}
