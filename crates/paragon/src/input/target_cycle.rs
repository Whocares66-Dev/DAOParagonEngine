//! Cycling the explore mode's target with the messages `SelectNext/PreviousCreatureTargetMessage`,
//! `...HostileTargetMessage` and `...UsableObjectMessage` (`GameModeExplore::HandleMessage_*` 0x0070EE10 .. 0x0070F580):
//! (`SelectNextCreatureTargetMessage` 0x0070EE10, `SelectPreviousCreatureTargetMessage` 0x0070EE90, `SelectNextHostileTargetMessage`
//! 0x0070F400, `SelectPreviousHostileTargetMessage` 0x0070F480, `SelectNextUsableObjectMessage` 0x0070F500,
//! `SelectPreviousUsableObjectMessage` 0x0070F580), the core's candidate rules and sorted step (`paragon_core::gui::target_cycle::step_sorted_target`, 0x007C52C0), with the host's answers
//! (screen x, distance, the primary action's kind) built here from the camera and the script world.
//!
//! The rule each handler's iterator asks of an object is `AreaObjectsIterator::IsCandidate` (0x007C4C90, a call through the
//! iterator's function slot), here the closure the handler passes.
//!
//! Each handler is `StepSortedTarget` over the objects its rule accepts, from `g_selectedTarget` (0x00C06794), then
//! `GameModeExplore::SelectTarget` (0x0070D030) with the id it gives. Here that is [`SelectedTarget`], whose change gives the
//! controlled creature's look-at its slot 2 (`SetLookAtTarget(id, 2)` 0x0070D147, creature/lookat.rs `controlled_look`), and which aim.rs's
//! reading of `g_selectedTarget` is to take (it takes it as none until it does).
//!
//! No key sends these messages: neither keymap.gda nor `RegisterActions` binds one of the six (Tab is `HighlightObjects`),
//! so they come from whatever writes a [`KeyMessage`] (the remote control, the interface's messages, a pad's binding).
//!
//! The primary action kind (0x0070CAD0) of an object is the core's, through [`creature_kind`]; the slot 0x6C of its +0x70
//! holder is `CCObject::IsActive` (0x00699FA0, `Object::is_active`); +0x23C is its shown-in-room flag
//! (`Object::shown_in_room`), a placeable's made by its update from its rooms (`CCPlaceable::AIUpdate` 0x0074D8C0,
//! `paragon_core::world::objects::placeables::placeable_ai_update`).
//! INFERRED (#169): the object's position taken as its origin. Not ported of
//! `SelectTarget`: the byte +0x6EC kept while input 0x46 or 0x3D is down, which nothing reads (it is written by `SelectTarget` and the
//! constructor and the mode's copy, and is read by no function of the mode). `SelectTarget`'s other
//! effects are [`paragon_core::gui::target_cycle::select_target`]'s: the "targeted" console line (logged, as the console is: there is no console window), the hover
//! object (while a target is selected the mode's `UpdateHoverObject` 0x0070D170 returns at once, so the hover stays on it: glow.rs
//! `hover`), and the look-at (creature/lookat.rs). `GetTargetingStartObjectId` (0x0070C7D0,
//! [`paragon_core::gui::target_cycle::get_targeting_start_object_id`]) is the pad's targeting mode's, not these handlers'.

use crate::input::KeyMessage;
use crate::input::controls::creature_kind;
use crate::render::render_path::PathCamera;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
use paragon_core::gui::target_cycle::{Candidate, TargetRule};

/// `g_selectedTarget` (0x00C06794): the object the target-cycling messages last selected.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct SelectedTarget(pub Option<u32>);

/// `GameModeExplore` +0xBC (0x0070C7D0 reads it): the controlled creature's last attack target. The mode's update takes the
/// controlled creature's attack target into it whenever there is one (`AttackTargetById`, `!= -1`, 0x0071309A), and
/// `Enter` (0x0070E820, which the combat mode's enter calls too) puts -1 in it.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct PendingTarget(pub Option<u32>);

/// The mode's update and enter writes of [`PendingTarget`].
pub fn track_pending_target(
    world: Res<ScriptWorld>,
    mut pending: ResMut<PendingTarget>,
    mut mode: Local<paragon_core::gui::GameMode>,
) {
    let w = &world.0;
    let now = w.game_mode_controller.mode();
    let left = std::mem::replace(&mut *mode, now);
    if left != now && now.is_explore_or_combat() {
        // `GameModeExplore::Enter` 0x0070E820: `MOV [ESI+0xBC], -1`.
        pending.0 = None;
    }
    if !now.is_explore_or_combat() {
        return;
    }
    // `GameModeExplore::Update` (0x00712F90): `AttackTargetById(controlled) != -1` is stored (0x007130E4).
    let controlled = paragon_core::game::party::selection::controlled(w); // 0x007130C0 and 0x007130D7
    let attack = paragon_core::gui::explore_target_marker::attack_target(w, controlled); // 0x007130C8, 0x007130DF
    if let Some(target) = attack {
        pending.0 = Some(target);
    }
}

/// The pending target's slot 0x19C as `GetTargetingStartObjectId` (0x0070C7F3) asks it: `CanGlow` for a creature
/// (0x006AD200: [`crate::render::glow::creature_can_glow`]); else `CCObject::CanGlow` 0x00695640 of its +0x23C, see
/// [`paragon_core::world::interact::can_glow`].
fn pending_can_glow(
    w: &paragon_core::world::World,
    install: &daolib_sys::Index,
    id: u32,
    o: &paragon_core::world::state::object::Object,
) -> bool {
    match o.kind {
        paragon_core::world::state::object::ObjectType::Creature => {
            crate::render::glow::creature_can_glow(w, install, id)
        }
        _ => paragon_core::world::interact::can_glow(o, o.shown_in_room),
    }
}

/// The name `SelectTarget`'s console line gives an object (`GetName` of its +0xB8, 0x0070D0D6): what a script named it, else its tag
/// (the template's name is the interface's to read).
fn object_name(o: &paragon_core::world::state::object::Object) -> String {
    o.name.text.clone().unwrap_or_else(|| o.tag.clone())
}

/// The rule and the step a message text asks for.
fn request(text: &str) -> Option<(TargetRule, i32)> {
    Some(match text {
        "SelectNextCreatureTargetMessage" => (TargetRule::Creature, 1),
        "SelectPreviousCreatureTargetMessage" => (TargetRule::Creature, -1),
        "SelectNextHostileTargetMessage" => (TargetRule::Hostile, 1),
        "SelectPreviousHostileTargetMessage" => (TargetRule::Hostile, -1),
        "SelectNextUsableObjectMessage" => (TargetRule::Usable, 1),
        "SelectPreviousUsableObjectMessage" => (TargetRule::Usable, -1),
        _ => return None,
    })
}

/// A selected target gone from the world is dropped, as the engine's object id would stop resolving.
/// The candidates are collected as `StepSortedTarget` does through its iterator's collector (the call at 0x007C5308, `AreaObjectsIterator::CollectCandidates` 0x007C5430).
pub fn cycle(
    mut messages: MessageReader<KeyMessage>,
    cameras: Query<(&Camera, &GlobalTransform), With<PathCamera>>,
    objects: Query<(&ScriptObject, &GlobalTransform)>,
    world: Res<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut selected: ResMut<SelectedTarget>,
) {
    let asks: Vec<(TargetRule, i32)> = messages
        .read()
        .filter_map(|m| match m {
            KeyMessage::Other(text) => request(text),
            _ => None,
        })
        .collect();
    if asks.is_empty() {
        return;
    }
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let w = &world.0;
    if selected.0.is_some_and(|id| w.get(id).is_none()) {
        selected.0 = None;
    }
    // `AreaObjectsIterator::CollectCandidates` (0x007C5430): only the controlled creature's area's objects.
    let in_area = paragon_core::gui::target_cycle::AreaObjectsIterator::new(w).collect_candidates(w);
    let mut candidates: Vec<Candidate> = Vec::new();
    for (object, at) in &objects {
        let id = object.0;
        if !in_area.contains(&id) || candidates.iter().any(|c| c.id == id) {
            continue;
        }
        let Some(o) = w.get(id) else { continue };
        // The rules ask the type themselves where they ask it: the hostile's (0x0070EF20) reads no type byte, so whatever
        // has a primary action kind is its candidate.
        let is_creature = o.kind == paragon_core::world::state::object::ObjectType::Creature;
        // `GetPrimaryActionKind` (0x0070CAD0, called at 0x0070EF2A and 0x0070EFAA) is not 0: the core's kind for any type,
        // a placeable's 8 only where it is interactive and offers an action.
        let dialog = is_creature && paragon_core::conversation::asking::conversation_resref(w, id).is_some();
        let has_primary_action = creature_kind(w, &install.0, id, dialog) != 0;
        let position = at.translation();
        let size = camera.logical_viewport_size();
        // `IsObjectOnScreen` (0x007C4D20) of the place, no offset or margins (0x0070BFF0, 0x0070EF77, 0x0070EFFD).
        let on_screen =
            size.is_some_and(|s| crate::camera::projection::is_object_on_screen(camera, eye, s, position, [0.0; 2]));
        candidates.push(Candidate {
            id,
            // `World::ObjectScreenX` (0x007C4EB0): the camera's integer projection of the place (slot 0x48, CALL 0x007C4F1D),
            // its x truncated as `_ftol2` does, in front or not (the flag is never read); only x's initial 0 where
            // nothing projects (0x007C4F1F).
            screen_x: size
                .and_then(|s| crate::camera::projection::project_to_screen(camera, eye, s, position))
                .map_or(0, |(p, _)| p.x as i32),
            is_creature,
            has_primary_action,
            // +0x23C (0x0070BFBB, 0x0070EF42, 0x0070EFC8): the shown-in-room flag.
            flag_23c: o.shown_in_room,
            // Slot 0x6C of the +0x70 holder (0x0070BFCD, 0x0070EF54, 0x0070EFDA): `CCObject::IsActive` (0x00699FA0).
            selectable: o.is_active(),
            distance_to_camera: eye.translation().distance(position),
            on_screen,
        });
    }
    // The candidates in the order the area's list gave them (0x007C5470..0x007C54D0), which the sort by screen x keeps
    // for two at one x.
    candidates.sort_by_key(|c| in_area.iter().position(|&id| id == c.id));
    for (rule, step) in asks {
        let selected = &mut selected.0;
        // Each message's handler in the core: `SelectTarget`'s console line, if any, is logged (0x0070D10C: there is no
        // console window).
        let line = match (rule, step > 0) {
            // `SelectNextCreatureTargetMessage` (0x0070EE10).
            (TargetRule::Creature, true) => {
                paragon_core::gui::target_cycle::handle_message_select_next_creature_target_message(
                    w,
                    &candidates,
                    selected,
                    object_name,
                )
            }
            // `SelectPreviousCreatureTargetMessage` (0x0070EE90).
            (TargetRule::Creature, false) => {
                paragon_core::gui::target_cycle::handle_message_select_previous_creature_target_message(
                    w,
                    &candidates,
                    selected,
                    object_name,
                )
            }
            // `SelectNextHostileTargetMessage` (0x0070F400).
            (TargetRule::Hostile, true) => {
                paragon_core::gui::target_cycle::handle_message_select_next_hostile_target_message(
                    w,
                    &candidates,
                    selected,
                    object_name,
                )
            }
            // `SelectPreviousHostileTargetMessage` (0x0070F480).
            (TargetRule::Hostile, false) => {
                paragon_core::gui::target_cycle::handle_message_select_previous_hostile_target_message(
                    w,
                    &candidates,
                    selected,
                    object_name,
                )
            }
            // `SelectNextUsableObjectMessage` (0x0070F500).
            (TargetRule::Usable, true) => {
                paragon_core::gui::target_cycle::handle_message_select_next_usable_object_message(
                    w,
                    &candidates,
                    selected,
                    object_name,
                )
            }
            // `SelectPreviousUsableObjectMessage` (0x0070F580).
            (TargetRule::Usable, false) => {
                paragon_core::gui::target_cycle::handle_message_select_previous_usable_object_message(
                    w,
                    &candidates,
                    selected,
                    object_name,
                )
            }
        };
        if let Some(Some(line)) = line {
            info!("console: {line}");
        }
    }
}

/// The explore mode's action messages on a target, and the pad's target modes: `PerformSecondaryActionOnTargetUnderCursorMessage` (0x00713300, Shift and
/// the act button's release) on the object under the cursor, and `PerformDefaultActionOnTargetMessage` (0x00713350) and
/// `PerformSecondaryActionOnTargetMessage` (0x00713390) on the target the cycling messages selected ([`SelectedTarget`]): the
/// object's primary or secondary kind, carried out as a click does (core `gui/explore_actions.rs`). An object gone does
/// nothing.
pub fn perform_actions(
    mut messages: MessageReader<KeyMessage>,
    under: Res<crate::input::controls::UnderCursor>,
    mut selected: ResMut<SelectedTarget>,
    pending: Res<PendingTarget>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
) {
    for m in messages.read() {
        let (target, secondary) = match m {
            // The pad's targeting modes select the object they begin from: `ActivateLinearTargetModeMessage` (0x0070D650,
            // [`paragon_core::gui::target_cycle::handle_message_activate_linear_target_mode_message`]) and `ActivateAnalogTargetModeMessage`
            // (0x0070D680, [`paragon_core::gui::target_cycle::handle_message_activate_analog_target_mode_message`]).
            KeyMessage::Other(text @ ("ActivateLinearTargetModeMessage" | "ActivateAnalogTargetModeMessage")) => {
                let w = &world.0;
                let can_glow =
                    |id, o: &paragon_core::world::state::object::Object| pending_can_glow(w, &install.0, id, o);
                let line = if *text == "ActivateLinearTargetModeMessage" {
                    paragon_core::gui::target_cycle::handle_message_activate_linear_target_mode_message(
                        w,
                        pending.0,
                        &mut selected.0,
                        can_glow,
                        object_name,
                    )
                } else {
                    paragon_core::gui::target_cycle::handle_message_activate_analog_target_mode_message(
                        w,
                        pending.0,
                        &mut selected.0,
                        can_glow,
                        object_name,
                    )
                };
                if let Some(Some(line)) = line {
                    info!("console: {line}");
                }
                continue;
            }
            KeyMessage::PerformSecondaryActionUnderCursor => match *under {
                crate::input::controls::UnderCursor::Object(id) => (id, true),
                _ => continue,
            },
            KeyMessage::Other("PerformDefaultActionOnTargetMessage") => match selected.0 {
                Some(id) => (id, false),
                None => continue,
            },
            KeyMessage::Other("PerformSecondaryActionOnTargetMessage") => match selected.0 {
                Some(id) => (id, true),
                None => continue,
            },
            _ => continue,
        };
        if world.0.get(target).is_none() {
            continue;
        }
        let talkers = paragon_core::conversation::asking::with_conversation(&world.0);
        let host = crate::input::controls::ClickHost::new(&install.0, talkers);
        crate::input::controls::order_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            if secondary {
                paragon_core::gui::explore_actions::perform_secondary_action(f, &host, target);
            } else {
                paragon_core::gui::explore_actions::perform_primary_action(f, &host, target);
            }
        });
        info!(
            "{} action on {}",
            if secondary { "secondary" } else { "primary" },
            world.0.get(target).map_or("?", |o| o.tag.as_str())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GameModeExplore::Enter` (0x0070E820, 0x0070E92F: `MOV [ESI+0xBC], -1`) forgets the pending target, the combat mode's
    /// enter too (it runs the explore mode's).
    #[test]
    fn game_mode_explore_enter_0x0070e820_forgets_the_pending_target() {
        let mut app = App::new();
        app.insert_resource(ScriptWorld(paragon_core::world::World::default()))
            .insert_resource(PendingTarget(Some(5)))
            .add_systems(Update, track_pending_target);
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .game_mode_controller
            .set_mode_for_test(paragon_core::gui::GameMode::Dialog);
        app.update();
        assert_eq!(
            app.world().resource::<PendingTarget>().0,
            Some(5),
            "not in explore: kept"
        );
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .game_mode_controller
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        app.update();
        assert_eq!(app.world().resource::<PendingTarget>().0, None);
        app.world_mut().resource_mut::<PendingTarget>().0 = Some(5);
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .game_mode_controller
            .set_mode_for_test(paragon_core::gui::GameMode::Combat);
        app.update();
        assert_eq!(app.world().resource::<PendingTarget>().0, None);
    }

    /// `GameModeExplore::Update` (0x00712F90, 0x007130C0 to 0x007130E4): the controlled creature's attack target is stored as
    /// the pending target (+0xBC) each frame it has one; with none (-1, the jump at 0x007130CF) the last one stays.
    #[test]
    fn game_mode_explore_update_0x00712f90_stores_the_controlled_creatures_attack_target() {
        let mut world = paragon_core::world::World::default();
        let hero = world.hero();
        paragon_core::game::party::selection::set_selection(&mut world, hero, false);
        world
            .game_mode_controller
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let mut app = App::new();
        app.insert_resource(ScriptWorld(world))
            .init_resource::<PendingTarget>()
            .add_systems(Update, track_pending_target);
        let set = |app: &mut App, target: Option<u32>| {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            w.get_mut(hero)
                .unwrap()
                .creature_data_mut()
                .unwrap()
                .combat
                .set_attack_target(target);
        };
        app.update();
        assert_eq!(app.world().resource::<PendingTarget>().0, None);
        set(&mut app, Some(9));
        app.update();
        assert_eq!(app.world().resource::<PendingTarget>().0, Some(9));
        set(&mut app, Some(12));
        app.update();
        assert_eq!(app.world().resource::<PendingTarget>().0, Some(12));
        set(&mut app, None);
        app.update();
        assert_eq!(
            app.world().resource::<PendingTarget>().0,
            Some(12),
            "no attack target: the last one stays"
        );
    }

    /// `World::ObjectScreenX` (0x007C4EB0) keeps the projection's own x for a place behind the camera (the in-front flag
    /// is never read, 0x007C4F1F): the shared projection answers it, where Bevy's viewport projection refused it.
    #[test]
    fn object_screen_x_0x007c4eb0_projects_a_place_behind_the_camera() {
        /// Fixture: the picture's size in pixels.
        const SIZE: Vec2 = Vec2::new(800.0, 600.0);
        /// Fixture: the camera's vertical field of view in radians.
        const FOV: f32 = 1.0;
        /// Fixture: a place behind the camera (Bevy's camera looks along -z), off to its right.
        const BEHIND: Vec3 = Vec3::new(2.0, 0.0, 5.0);
        /// Fixture: the camera's near plane in metres.
        const NEAR: f32 = 0.1;
        let mut camera = Camera::default();
        #[allow(deprecated)] // Bevy's own camera projection: reversed, infinite.
        let clip_from_view = Mat4::perspective_infinite_reverse_rh(FOV, SIZE.x / SIZE.y, NEAR);
        camera.computed.clip_from_view = clip_from_view;
        let eye = GlobalTransform::IDENTITY;
        // The key is the projection's x whatever the in-front flag says (it isn't read), not the 0 a refused projection gave.
        let (pixel, _) =
            crate::camera::projection::project_to_screen(&camera, &eye, SIZE, BEHIND).expect("it projects");
        assert!(pixel.x.is_finite() && pixel.x as i32 != 0);
    }

    /// The six messages map to a rule and a direction; others are not these handlers'.
    #[test]
    fn the_messages_name_a_rule_and_a_direction() {
        assert_eq!(
            request("SelectNextHostileTargetMessage"),
            Some((TargetRule::Hostile, 1))
        );
        assert_eq!(
            request("SelectPreviousUsableObjectMessage"),
            Some((TargetRule::Usable, -1))
        );
        assert_eq!(
            request("SelectPreviousCreatureTargetMessage"),
            Some((TargetRule::Creature, -1))
        );
        assert_eq!(request("SelectNextCharacterMessage"), None);
    }
}
