//! Which of the gate's groups are on (modes.rs), kept as the engine keeps them (read for #352):
//!
//! - **The game mode's** ([`Slot::GameMode`]): each mode's Enter puts its group and its Leave takes it if it is still
//!   there. The conversation's goes on at its first line (`Conversation::PlayLine` → 0x00691716), not on entering
//!   the mode. Loading has none. CharGen's Leave takes only `GameModeCharGen`, so the level-up's stays until the
//!   next mode's Enter replaces it; Paragon's level-up does not enter that mode yet, so its group is never put. The combat mode runs the explore mode's Enter and Leave.
//! - **`PostCutsceneInputFilter`**: the explore (or combat) mode's Enter after a conversation or a cutscene sets a timer
//!   of 2 s (0x00C35E78, 0x0070E9B4) and pushes the group; the mode's update pops it when the timer runs out
//!   (0x0071300F), and its Leave (0x00711640).
//! - **The cursor's** ([`Slot::Cursor`]), each frame: in the explore and combat modes `UpdateInputContext`
//!   (0x00710120) puts the first that holds of mouse-look, a box being dragged, the interface, the aim, nothing under
//!   the cursor, and what is under it; in the other modes 0x00694730 only puts `CursorOverGUI` over the interface and
//!   takes it off it, so what the explore mode left stays.
//! - **The interface's** ([`Slot::Interface`] and the set): what the movies ask by fscommand ([`ContextCommand`]),
//!   applied at the next frame's start.

use super::modes::{InputModes, Slot};
use super::tables::Group;
use crate::input::controls::{DragBox, Orbit, UnderCursor};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use paragon_core::GameMode;
use paragon_core::mode_effects::loading_enter_retargets_camera;
use std::sync::{Arc, Mutex};

/// A movie's fscommand on the input's groups (DAOLib dev/GUI.md's fscommand table), each with the group's name.
#[derive(Clone, Debug, PartialEq, Eq)]
// Sent by the interface's hosts alone (gui.rs).
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub enum ContextCommand {
    /// `CreateContext` (0x0051BF70): the group made.
    Create(String),
    /// `PushContext` (0x005205A0).
    Push(String),
    /// `PopContext` (0x0051FA40).
    Pop(String),
    /// `ActivateContext` (0x0051C000): into the set.
    Activate(String),
    /// `DeactivateContext` (0x0051C090): out of the set.
    Deactivate(String),
    /// `EnableGameMessage` (0x0051C1B0): the group and the text it lets through.
    Enable(String, String),
    /// `BlockGameMessage` (0x0051C2A0): the group and the text it stops.
    Block(String, String),
    /// `BlockGameMessagesByDefault` (0x0051C390): the group, made if there is none, stops every text it does not allow.
    BlockByDefault(String),
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl ContextCommand {
    /// The fscommand of this name with its argument (`"<context> <message text>"` for the two messages', the text
    /// keeping its spaces), if it is one of these.
    pub fn parse(name: &str, raw: &str) -> Option<Self> {
        let args = raw.trim();
        Some(match name {
            "CreateContext" => Self::Create(args.to_owned()),
            "PushContext" => Self::Push(args.to_owned()),
            "PopContext" => Self::Pop(args.to_owned()),
            "ActivateContext" => Self::Activate(args.to_owned()),
            "DeactivateContext" => Self::Deactivate(args.to_owned()),
            "EnableGameMessage" => {
                let (group, text) = Self::group_and_text(raw);
                Self::Enable(group, text)
            }
            "BlockGameMessage" => {
                let (group, text) = Self::group_and_text(raw);
                Self::Block(group, text)
            }
            "BlockGameMessagesByDefault" => Self::BlockByDefault(args.to_owned()),
            _ => return None,
        })
    }

    /// `EnableGameMessage`'s (0x0051C1B0) and `BlockGameMessage`'s (0x0051C2A0) split of its argument, untrimmed: the
    /// group is what comes before the first space (`wstring::find` 0x0051C1FD, 0x0051C2ED), the text all after it. With no space the find gives npos, so the group is
    /// the whole argument and, npos + 1 wrapping to 0, so is the text.
    fn group_and_text(args: &str) -> (String, String) {
        let (group, text) = args.split_once(' ').unwrap_or((args, args));
        (group.to_owned(), text.to_owned())
    }
}

/// The movies' commands since the last frame, shared with the interface's hosts (gui.rs), which run apart.
#[derive(Resource, Clone, Default)]
pub struct ContextCommands(Arc<Mutex<Vec<ContextCommand>>>);

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl ContextCommands {
    pub fn send(&self, command: ContextCommand) {
        self.0.lock().unwrap().push(command);
    }
}

/// The movies' commands applied, in the order they came. A name no group has is dropped by all but `CreateContext`,
/// the three messages', `EnableGameMessage`, `BlockGameMessage` and `BlockGameMessagesByDefault`, which make it, and
/// `PushContext` and `PopContext`, whose stack holds names.
pub fn interface(commands: Res<ContextCommands>, mut modes: ResMut<InputModes>) {
    let commands = std::mem::take(&mut *commands.0.lock().unwrap());
    for command in commands {
        debug!("input context: {command:?}");
        match command {
            ContextCommand::Create(name) => _ = modes.create(&name),
            ContextCommand::Push(name) => modes.push_context(&name),
            ContextCommand::Pop(name) => modes.pop_context(&name),
            ContextCommand::Activate(name) => {
                if let Some(g) = modes.named(&name) {
                    modes.push(g);
                }
            }
            ContextCommand::Deactivate(name) => {
                if let Some(g) = modes.named(&name) {
                    modes.pop(g);
                }
            }
            // `InputModes::Group` (0x00890C60) reaches the group through `GroupAt` (0x008909D0), the map's `operator[]`:
            // a name no group has is made one.
            ContextCommand::Enable(name, text) => {
                let g = modes.create(&name);
                modes.allow_text(g, &text);
            }
            ContextCommand::Block(name, text) => {
                let g = modes.create(&name);
                modes.bar_text(g, &text);
            }
            // `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0), which makes a name no
            // group has (0x00890A3F to 0x00890A73); the flag is then set on the new group (0x0051C3E9).
            ContextCommand::BlockByDefault(name) => {
                let g = modes.create(&name);
                modes.block_game_messages_by_default(g);
            }
        }
    }
}

/// A game mode's group (each mode's Enter, 0x00890CA0 with its class's name); none for loading and the invalid mode.
fn mode_group(mode: GameMode, level_up: bool) -> Option<Group> {
    Some(match mode {
        GameMode::Explore => Group::GameModeExplore,
        GameMode::Combat => Group::GameModeCombat,
        GameMode::Dead => Group::GameModeDead,
        GameMode::Gui => Group::GameModeGUI,
        GameMode::Dialog => Group::GameModeDialog,
        GameMode::Cutscene => Group::GameModeCutscene,
        GameMode::FlyCam => Group::GameModeFlyCam,
        GameMode::Fixed => Group::GameModeFixed,
        GameMode::Pregame => Group::GameModePregame,
        GameMode::Movie => Group::GameModeMovie,
        GameMode::CharGen if level_up => Group::GameModeCharGenLevelUp,
        GameMode::CharGen => Group::GameModeCharGen,
        GameMode::PartyPicker => Group::GameModePartyPicker,
        GameMode::Loading | GameMode::Invalid => return None,
    })
}

/// The mode the slot last followed, and the post-cutscene filter's time left.
#[derive(Resource, Debug, Default)]
pub struct ModeContext {
    mode: Option<GameMode>,
    filter_left: f32,
    /// The tutorial's mode as the last frame saw it (`SetTrainingMode`'s session).
    training: i32,
}

/// The seconds the post-cutscene filter lasts: the float at 0x00B16154, stored to `s_postCutsceneInputFilterTimer` by
/// `GameModeExplore::Enter` (FLD 0x0070E975, FSTP 0x0070E97B).
const POST_CUTSCENE_FILTER_SECONDS: f32 = 2.0;

/// The game mode's group, on the mode's change (`GameModeController::SwitchMode` 0x00641D30 calls the old mode's Leave at 0x00641DB0 and
/// the new one's Enter at 0x00641E8B); the conversation's on its first line; the post-cutscene filter.
pub fn game_mode(
    world: Res<ScriptWorld>,
    lines: Res<crate::conversation::dialogue::Dialogue>,
    time: Res<Time>,
    mut context: ResMut<ModeContext>,
    mut modes: ResMut<InputModes>,
    mut camera: MessageWriter<crate::camera::CameraTarget>,
    mut clip: ResMut<crate::camera::projection::SceneClip>,
) {
    let w = &world.0;
    let mode = w.interface.game_mode;
    if context.mode != Some(mode) {
        let previous = context.mode;
        // The fly camera's Enter (0x0076D4A0) and Leave (0x0076D560) set the scene camera's clip planes.
        if let Some((near, far)) = paragon_core::mode_effects::fly_cam_clip_change(previous, mode) {
            *clip = crate::camera::projection::SceneClip { near, far };
        }
        // `GameModeMovie::Leave` 0x006DBE20 calls `GameModeController::RequestCameraReset` (0x006DBE46) before the mode's own
        // leave, and the cutscene's leave does too: the explore camera is reset behind its creature as an entered one is.
        if previous.is_some_and(paragon_core::mode_effects::leave_resets_camera) {
            camera.write(crate::camera::CameraTarget::Entered);
        }
        // `GameModeLoading::Enter` (0x006C5950): `CameraRig::SetCollisionMode(0, true)` (0x006C596D) clears the pull-in, and a load
        // of kind 3 entered from a dialogue or a cutscene re-targets the camera at the controlled creature (0x006C59BB).
        if mode == GameMode::Loading {
            camera.write(crate::camera::CameraTarget::ClearPullIn); // CALL SetCollisionMode 0x006C2890 at 0x006C596D
            let (left, kind) = (previous.unwrap_or(GameMode::Explore), w.interface.loading_kind);
            let retarget = loading_enter_retargets_camera(left, kind); // CALL SetTarget 0x007EE840 at 0x006C59C3, CameraRig::Update 0x006C4C60 at 0x006C59F5
            if retarget {
                camera.write(crate::camera::CameraTarget::Entered);
            }
        }
        // The old mode's Leave: its group taken if still there (CharGen's takes only its own).
        if let Some(group) = previous.and_then(|m| mode_group(m, false)) {
            modes.deactivate(Slot::GameMode, group);
        }
        if previous.is_some_and(GameMode::is_explore_or_combat) {
            // `GameModeExplore::Leave` (0x00711480) pops the group and leaves `s_postCutsceneInputFilterTimer` as it is.
            modes.pop(Group::PostCutsceneInputFilter);
        }
        // The new mode's Enter: its group, but the conversation's, which waits for its first line.
        if mode != GameMode::Dialog
            && let Some(group) = mode_group(mode, false)
        {
            modes.activate(Slot::GameMode, group);
        }
        // Explore's Enter (0x0070E820): a previous mode of 4 or 5 (0x0070E96B, 0x0070E970) sets the timer, and the group is pushed
        // whenever the timer is above 0, so a timer left from an earlier entry pushes it again.
        if mode.is_explore_or_combat() {
            if previous.is_some_and(GameMode::is_dialog_or_cutscene) {
                context.filter_left = POST_CUTSCENE_FILTER_SECONDS;
            }
            if context.filter_left > 0.0 {
                modes.push(Group::PostCutsceneInputFilter); // CALL Push 0x00890D40 at 0x0070E9B4
            }
        }
        // Explore's Enter pushes it while the mode is set (`Push` 0x00890D40 at 0x00692FBE).
        let set = w.interface.training_mode;
        let enter = training_group(true, mode, set, context.training); // 0x00692E90 at 0x00692F7B
        if enter == Some(true) {
            modes.push(Group::TrainingTutorialMode); // 0x00890D40 at 0x00692FBE
        }
        context.mode = Some(mode);
    }
    let training = w.interface.training_mode;
    let edge = training_group(false, mode, training, context.training); // 0x00692E90 at 0x00692F7B
    match edge {
        Some(true) => modes.push(Group::TrainingTutorialMode), // Push 0x00890D40, called at 0x00692FBE
        Some(false) => modes.pop(Group::TrainingTutorialMode), // Pop 0x0088F8B0, called at 0x006930A2
        None => {}
    }
    context.training = training;
    // Paragon's conversation shows its first line as it starts playing.
    if mode == GameMode::Dialog && lines.is_playing() {
        modes.activate(Slot::GameMode, Group::GameModeDialog);
    }
    // The timer runs in `GameModeExplore::Update` (0x00712F90, which `GameModeCombat::Update` 0x0076E6C0 calls at 0x0076E6C8) only.
    if mode.is_explore_or_combat() && context.filter_left != 0.0 {
        context.filter_left -= time.delta_secs();
        if context.filter_left <= 0.0 {
            modes.pop(Group::PostCutsceneInputFilter);
            context.filter_left = 0.0; // stored back to 0 after the pop, as `Update` does
        }
    }
}

/// What the tutorial's input group does this frame (`Some(true)` push, `Some(false)` pop): `SetTrainingMode` (0x00692E90) pushes
/// `TrainingTutorialMode` when a session begins (`was` 0, `training` not) in explore or combat (the game mode 0 or 1, 0x00692F7B),
/// Explore's Enter (`entered`) pushes it while the mode is set, and a session ending (`training` 0 after one) pops it.
fn training_group(entered: bool, mode: GameMode, training: i32, was: i32) -> Option<bool> {
    if training == 0 {
        return (was != 0).then_some(false);
    }
    (mode.is_explore_or_combat() && (entered || was == 0)).then_some(true)
}

/// A creature's effects' groups, as `CCCreature::RefreshInputEffectGroups` (0x0069F200) sets them each time core asks
/// ([`paragon_core::take_input_group_refreshes`]: `RefreshPoolMemberState` 0x006BBCB0 for the controlled creature whose effects
/// changed, `SetSelection` 0x006368F0 for the creature selected): `Effect_DisableInput` and `Effect_DisableMovement` popped
/// (0x0069F24A, 0x0069F281), then pushed for the effects' flag 0x80 and 0x01 (`paragon_core::effect_input_groups`, pushes at
/// 0x0069F2C3, 0x0069F2FC). Between the asks the groups stay as they are.
pub fn effect_groups(
    mut world: ResMut<ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
    mut modes: ResMut<InputModes>,
) {
    let refreshes = paragon_core::take_input_group_refreshes(&mut world.0);
    let w = &world.0;
    let data = install
        .as_ref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    for id in refreshes {
        let flags = paragon_core::effects_flags(w, data.as_ref().map(|d| d as &dyn paragon_core::Data), id);
        let (input, movement) = paragon_core::effect_input_groups(flags);
        modes.pop(Group::EffectDisableInput);
        modes.pop(Group::EffectDisableMovement);
        if input {
            modes.push(Group::EffectDisableInput);
        }
        if movement {
            modes.push(Group::EffectDisableMovement);
        }
    }
}

/// The cursor's group each frame (`UpdateInputContext` 0x00710120 in the explore and combat modes, 0x00694730 in the
/// others).
///
/// It also writes the pre-move byte `s_movePressed` as the exe does: cleared while the camera looks (0x0071016C) or a box is
/// dragged (0x00710191), while an ability is aimed (0x007101B6), and, after any other choice, when the pick's ground record
/// (+0xD0) is not there or not walkable (+0xD4: 0x007108D9), as [`UnderCursor::Ground`] says it is.
///
/// A creature's byte (+0x4E8)+0xC is read as its hostility to the controlled creature, and the interface's slot 0x11C as the
/// pointer being over it.
#[allow(clippy::too_many_arguments)]
pub fn cursor(
    world: Res<ScriptWorld>,
    under: Res<UnderCursor>,
    over: Res<crate::ui::hud::PointerOverGui>,
    mut orbit: ResMut<Orbit>,
    drag: Res<DragBox>,
    targeting: Res<crate::input::aim::AbilityTargeting>,
    pick: crate::input::aim::PickPoint,
    mut modes: ResMut<InputModes>,
) {
    let w = &world.0;
    if !w.interface.game_mode.is_explore_or_combat() {
        orbit.move_context = false;
        if over.over {
            modes.activate(Slot::Cursor, Group::CursorOverGUI);
        } else {
            modes.deactivate(Slot::Cursor, Group::CursorOverGUI);
        }
        return;
    }
    let object = match *under {
        UnderCursor::Object(id) => w.get(id).map(|o| (id, o)),
        _ => None,
    };
    // The two early exits (0x00710161, 0x007101C1) clear the byte and leave it so; the rest end with the ground test below.
    let early = orbit.latched || drag.dragging();
    if early || targeting.is_in_targeting_mode() {
        // 0x0071016C, 0x00710191 and 0x007101B6: `s_movePressed = 0`.
        orbit.disarm();
    }
    let group = if orbit.latched {
        Group::CursorLookMode
    } else if drag.dragging() {
        Group::DragSelectMode
    } else if over.over && object.is_none() {
        if targeting.is_in_targeting_mode() {
            Group::TargetingModeOverGUI
        } else {
            Group::CursorOverGUI
        }
    } else if let Some(aim) = targeting.aim.as_ref() {
        // 0x007102F6: `AimRecordValid(pick record, TargetType)` first (walkable ground with the ground bit, or an object taken),
        // then `ValidTarget(object, TargetType)` (0x00710319).
        let portrait = over.targeted_player.filter(|id| w.get(*id).is_some());
        let valid = pick.record_valid(w, aim, portrait)
            || object.is_some_and(|(id, _)| crate::input::aim::valid_target(w, id, aim.target_type));
        if valid {
            Group::TargetingModeOverValidTarget
        } else {
            Group::TargetingModeOverInvalidTarget
        }
    } else {
        match object {
            None => match *under {
                UnderCursor::Ground { walkable: true, .. } => Group::CursorOverStaticGeometry,
                _ => Group::CursorOverNull,
            },
            Some((id, o)) if o.kind == paragon_core::ObjectType::Creature => {
                let controlled = paragon_core::controlled(w);
                // 0x0071049D: a creature that is not the controlled one and is dead (slot 0x1D0, `CCCreature::IsDead`) is
                // `CursorOverUsableObject`, before the party and the hostility are asked.
                let party = id == controlled || paragon_core::members_in_order(w).contains(&id);
                if id != controlled && w.creature_dead(id) {
                    Group::CursorOverUsableObject
                } else if party {
                    if over.over {
                        Group::CursorOverPortrait
                    } else {
                        Group::CursorOverPartyMember
                    }
                } else if paragon_core::hostile_to(w, controlled, id) {
                    Group::CursorOverHostileNPC
                } else {
                    Group::CursorOverFriendlyNPC
                }
            }
            Some((_, o)) if o.kind == paragon_core::ObjectType::Placeable => {
                // 0x00710712: the placeable's byte +0x42C, which every object's constructor makes 1 (0x006999AF `MOV byte ptr
                // [ESI+0x42c], 1`) until a template or a script gives it another.
                if o.state.get("interactive").copied().unwrap_or(1) != 0 {
                    Group::CursorOverUsableObject
                } else {
                    Group::CursorOverNull
                }
            }
            Some(_) => Group::CursorOverNull,
        }
    };
    orbit.move_context = matches!(group, Group::CursorOverNull | Group::CursorOverStaticGeometry);
    // 0x007108D9: `s_movePressed = 0` unless both the ground record (+0xD0) and its walkable byte (+0xD4) are set.
    if !early && !matches!(*under, UnderCursor::Ground { walkable: true, .. }) {
        orbit.disarm();
    }
    modes.activate(Slot::Cursor, group);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a tutorial session's number.
    const SESSION: i32 = 3;

    /// The movies' commands applied to the gate as [`interface`] applies them at a frame's start.
    fn apply(modes: InputModes, commands: Vec<ContextCommand>) -> InputModes {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let sent = ContextCommands::default();
        for command in commands {
            sent.send(command);
        }
        world.insert_resource(sent);
        world.insert_resource(modes);
        world.run_system_once(interface).unwrap();
        world.remove_resource::<InputModes>().unwrap()
    }

    fn block_by_default(name: &str) -> ContextCommand {
        ContextCommand::parse("BlockGameMessagesByDefault", name).unwrap()
    }

    /// 0x0051C3E9 sets the named group's byte +0: once it is on, the texts it allows still pass and every other text is
    /// barred, even one another group on allows.
    #[test]
    fn block_game_messages_by_default_bars_every_text_the_group_does_not_allow() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let b = modes.create("B");
        modes.allow_text(a, "X");
        modes.allow_text(b, "Y");
        modes.push(a);
        modes.push(b);
        assert!(modes.allows_text("X"));
        assert!(modes.allows_text("Y"));
        let modes = apply(modes, vec![block_by_default("A")]);
        assert!(modes.allows_text("X"));
        assert!(!modes.allows_text("Y"));
    }

    /// `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0, the insert 0x00890A3F to
    /// 0x00890A73): a name no group has is made, empty, with the byte set, so it bars every text once it is on.
    #[test]
    fn block_game_messages_by_default_makes_a_group_no_name_has() {
        let mut modes = InputModes::default();
        assert_eq!(modes.named("New"), None);
        let b = modes.create("B");
        modes.allow_text(b, "Y");
        modes.push(b);
        let mut modes = apply(modes, vec![block_by_default("New")]);
        let new = modes.named("New").expect("the group is made");
        // Made, not put on.
        assert!(modes.allows_text("Y"));
        modes.push(new);
        assert!(!modes.allows_text("Y"));
    }

    /// Only byte +0 is written: the group's allowed and barred texts, the other groups' rules and which groups are on
    /// stay as they were (a group not on still bars nothing).
    #[test]
    fn block_game_messages_by_default_keeps_the_other_rules_and_what_is_on() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let b = modes.create("B");
        modes.allow_text(a, "X");
        modes.allow_text(a, "Z");
        modes.bar_text(a, "Z");
        modes.allow_text(b, "Y");
        modes.push(b);
        let mut modes = apply(modes, vec![block_by_default("A")]);
        assert_eq!(modes.named("A"), Some(a));
        // "A" is not on, and "B" bars no more than before.
        assert!(modes.allows_text("Y"));
        assert!(!modes.allows_text("W"));
        modes.pop(b);
        assert!(!modes.allows_text("Y"));
        modes.push(a);
        assert!(modes.allows_text("X"));
        assert!(!modes.allows_text("Z"));
    }

    /// The tutorial's input group follows `SetTrainingMode`: pushed when a session begins in explore or combat and when explore or
    /// combat is entered while it is set, never in another mode, popped when the session ends.
    #[test]
    fn training_tutorial_mode_is_pushed_by_a_session_in_explore_or_combat_and_popped_when_it_ends() {
        assert_eq!(training_group(false, GameMode::Explore, SESSION, 0), Some(true));
        assert_eq!(training_group(false, GameMode::Combat, SESSION, 0), Some(true));
        assert_eq!(training_group(false, GameMode::Dialog, SESSION, 0), None);
        assert_eq!(training_group(true, GameMode::Dialog, SESSION, SESSION), None);
        assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
        assert_eq!(training_group(false, GameMode::Explore, SESSION, SESSION), None);
        assert_eq!(training_group(false, GameMode::Explore, 0, SESSION), Some(false));
        assert_eq!(training_group(false, GameMode::Explore, 0, 0), None);
    }

    /// The input's groups after the movies' commands, run through the interface's system.
    fn run(modes: InputModes, commands: &[(&str, &str)]) -> InputModes {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let sent = ContextCommands::default();
        for (name, args) in commands {
            sent.send(ContextCommand::parse(name, args).expect("a context command"));
        }
        world.insert_resource(sent);
        world.insert_resource(modes);
        world.run_system_once(interface).unwrap();
        world.remove_resource::<InputModes>().unwrap()
    }

    #[test]
    fn activate_context_turns_a_made_group_on() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_on_an_unknown_name_changes_nothing() {
        let modes = run(InputModes::default(), &[("ActivateContext", "MenuContext")]);
        assert_eq!(modes.named("MenuContext"), None);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_leaves_out_a_group_in_a_slot() {
        // PushContext puts the group in the interface's slot; the activate then does nothing, so once the pop empties
        // the slot the group is off.
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("PushContext", "MenuContext"),
                ("ActivateContext", "MenuContext"),
                ("PopContext", "MenuContext"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_twice_is_undone_by_one_deactivate() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
                ("ActivateContext", "MenuContext"),
                ("DeactivateContext", "MenuContext"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    /// A made group with its text, activated into the set.
    const MENU_ON: [(&str, &str); 3] = [
        ("CreateContext", "MenuContext"),
        ("EnableGameMessage", "MenuContext OpenMenuMessage"),
        ("ActivateContext", "MenuContext"),
    ];

    #[test]
    fn deactivate_context_takes_a_group_out_of_the_set() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("DeactivateContext", "MenuContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn deactivate_context_on_an_unknown_name_changes_nothing() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("DeactivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert_eq!(modes.named("PopupContext"), None);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn deactivate_context_on_a_group_not_in_the_set_changes_nothing() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("CreateContext", "PopupContext"));
        commands.push(("EnableGameMessage", "PopupContext ClosePopupMessage"));
        commands.push(("DeactivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("ClosePopupMessage"));
    }

    #[test]
    fn deactivate_context_leaves_a_group_in_a_slot_on() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("PushContext", "MenuContext"),
                ("DeactivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_lets_the_text_through_its_group() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext SelectResponseMessage 3"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("SelectResponseMessage 3"));
        assert!(!modes.allows_text("SelectResponseMessage 4"));
    }

    #[test]
    fn enable_game_message_splits_at_the_first_space_untrimmed() {
        let enable = |args| ContextCommand::parse("EnableGameMessage", args);
        assert_eq!(
            enable("MenuContext SelectResponseMessage 3"),
            Some(ContextCommand::Enable(
                "MenuContext".into(),
                "SelectResponseMessage 3".into()
            ))
        );
        assert_eq!(
            enable("MenuContext  OpenMenuMessage "),
            Some(ContextCommand::Enable("MenuContext".into(), " OpenMenuMessage ".into()))
        );
        assert_eq!(
            enable(" MenuContext OpenMenuMessage"),
            Some(ContextCommand::Enable("".into(), "MenuContext OpenMenuMessage".into()))
        );
    }

    #[test]
    fn enable_game_message_without_a_space_names_group_and_text_alike() {
        assert_eq!(
            ContextCommand::parse("EnableGameMessage", "OpenMenuMessage"),
            Some(ContextCommand::Enable(
                "OpenMenuMessage".into(),
                "OpenMenuMessage".into()
            ))
        );
        let modes = run(
            InputModes::default(),
            &[
                ("EnableGameMessage", "OpenMenuMessage"),
                ("ActivateContext", "OpenMenuMessage"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_makes_a_group_for_an_unknown_name() {
        let modes = run(
            InputModes::default(),
            &[("EnableGameMessage", "MenuContext OpenMenuMessage")],
        );
        assert!(modes.named("MenuContext").is_some());
        assert!(!modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", "MenuContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_again_keeps_the_groups_rules() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("EnableGameMessage", "MenuContext CloseMenuMessage"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
        assert!(modes.allows_text("CloseMenuMessage"));
    }

    #[test]
    fn block_game_message_stops_the_text_another_group_allows() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("CreateContext", "PopupContext"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.allows_text("OpenMenuMessage"));
        let mut modes = run(modes, &[("ActivateContext", "PopupContext")]);
        assert!(!modes.allows_text("OpenMenuMessage"));
        modes = run(modes, &[("DeactivateContext", "PopupContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_splits_at_the_first_space_untrimmed() {
        let block = |args| ContextCommand::parse("BlockGameMessage", args);
        assert_eq!(
            block("PopupContext SelectResponseMessage 3"),
            Some(ContextCommand::Block(
                "PopupContext".into(),
                "SelectResponseMessage 3".into()
            ))
        );
        assert_eq!(
            block("PopupContext  OpenMenuMessage "),
            Some(ContextCommand::Block("PopupContext".into(), " OpenMenuMessage ".into()))
        );
        assert_eq!(
            block(" PopupContext OpenMenuMessage"),
            Some(ContextCommand::Block("".into(), "PopupContext OpenMenuMessage".into()))
        );
    }

    #[test]
    fn block_game_message_without_a_space_names_group_and_text_alike() {
        assert_eq!(
            ContextCommand::parse("BlockGameMessage", "OpenMenuMessage"),
            Some(ContextCommand::Block(
                "OpenMenuMessage".into(),
                "OpenMenuMessage".into()
            ))
        );
        let mut commands = MENU_ON.to_vec();
        commands.push(("BlockGameMessage", "OpenMenuMessage"));
        commands.push(("ActivateContext", "OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_makes_a_group_for_an_unknown_name() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.named("PopupContext").is_some());
        assert!(modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", "PopupContext")]);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_again_keeps_the_texts_the_group_stops() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("EnableGameMessage", "MenuContext CloseMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext CloseMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        commands.push(("ActivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("CloseMenuMessage"));
    }
}
