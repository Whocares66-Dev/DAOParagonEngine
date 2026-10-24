//! The mouse in the world, as the game's (DAOLib dev/CAMERA.md, "The mouse buttons, and a click in the world", and
//! dev/GUI.md, "What the click does by target"; 76318e5, read statically by lib-agent-2):
//!
//! - **The buttons:** the right button acts and the left selects, swapped where the options' `SwapMouseButtons` is set
//!   (ClientOptions +0x350 through 0x00838210, which swaps DirectInput's 0x0C and 0x0D both for events, 0x00880230, and
//!   for the polled query, 0x0087E13B).
//! - **The action** fires on the act button's release (`MoveCharacterToLocationMessage` 0x0070C9A0, armed by the press's
//!   `PreMoveCharacterToLocationMessage`, and `PerformPrimaryActionOnTargetUnderCursor` 0x007132B0 → 0x00712830): a
//!   hostile creature is attacked by every selected member; another is talked to as 0x0070CAD0 answers (`talks`, #34:
//!   one with a conversation outside combat, a member of the party outside a fight), and an interactive placeable used,
//!   by the first selected (the controlled creature); the ground is walked to by the party's group move
//!   (walk.rs `click_route`). An item is not picked up by a click. Nothing over the interface (`MouseOverInterface`
//!   0x00511420 gates the pick at 0x0070EAAC).
//! - **The orbit** is the act button held: the camera's (`CameraControllerBase::ReadInput` 0x007EDC60) latches once the
//!   mouse's summed x and y motion passes 30 mickeys (`DelayCameraLookOffset`), the motion before it dropped.
//! - **The select button's** release selects the party member under the cursor (`SelectPartyMemberUnderCursorMessage`,
//!   Shift adding, 0x006E63C3) and marks a hostile one (`SelectHostileUnderCursor` 0x00712DE0; hud.rs `pick`); on bare
//!   ground it does nothing.
//!
//! Inferred (#169): a release after the orbit latched does not act (the move is disarmed: 0x00710120 clears the
//! pre-move byte 0x00C35E77 at 0x0071016C while the camera's state is 1, the input context `CursorLookMode`, read by
//! paragon-agent-2's helper; that the context blocks the primary action is not read); the target under the cursor
//! taken by a ray against each creature's middle and each placeable's (the engine picks by geometry, 0x0070EAA0); Shift's
//! secondary action (a placeable's Action1) not ported; the attack order clearing what each member was doing; the
//! drag box (inputs 48, 49), the double-click's centring and the cursor's shapes not ported.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// The mouse travel, in mickeys summed over x and y, that makes a held act button an orbit (`DelayCameraLookOffset`).
const ORBIT_LATCH: f32 = 30.0;

/// Which button acts and which selects.
#[derive(Resource, Clone, Copy)]
pub struct MouseButtons {
    pub act: MouseButton,
    pub select: MouseButton,
}

impl Default for MouseButtons {
    fn default() -> Self {
        let swapped = crate::options::Options::load().number("ControlOptions.SwapMouseButtons") != 0.0;
        if swapped {
            Self {
                act: MouseButton::Left,
                select: MouseButton::Right,
            }
        } else {
            Self {
                act: MouseButton::Right,
                select: MouseButton::Left,
            }
        }
    }
}

/// The act button held: the travel since its press and whether it has become the camera's orbit.
#[derive(Resource, Default)]
pub struct Orbit {
    held: bool,
    travel: f32,
    /// The camera turns with the mouse only while this is set (camera.rs).
    pub latched: bool,
}

/// The ground under a click that acted on no object, for the party's group move (walk.rs `click_route`).
#[derive(Resource, Default)]
pub struct GroundClick(pub Option<Vec2>);

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MouseButtons>()
            .init_resource::<Orbit>()
            .init_resource::<GroundClick>()
            .add_systems(PreUpdate, act_button.after(bevy::input::InputSystems));
    }
}

/// The act button: its press arms, its travel latches the orbit, its release acts on what is under the cursor.
#[allow(clippy::too_many_arguments)]
fn act_button(
    buttons: Res<MouseButtons>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    gui: Res<crate::hud::GuiTaken>,
    mut orbit: ResMut<Orbit>,
    mut ground: ResMut<GroundClick>,
    window: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render_path::PathCamera>>,
    creatures: Query<(&ScriptObject, &GlobalTransform, &Visibility)>,
    usable: Query<(&ScriptObject, &GlobalTransform), With<crate::interact::Usable>>,
    dialogs: Query<&ScriptObject, With<crate::dialogue::Dialog>>,
    install: Res<crate::level::Install>,
    mut world: ResMut<ScriptWorld>,
) {
    ground.0 = None;
    if mouse.just_pressed(buttons.act) {
        *orbit = Orbit {
            held: true,
            ..Orbit::default()
        };
    }
    if orbit.held && !orbit.latched {
        orbit.travel += motion.delta.x.abs() + motion.delta.y.abs();
        orbit.latched = orbit.travel > ORBIT_LATCH;
    }
    if !mouse.just_released(buttons.act) {
        if !mouse.pressed(buttons.act) {
            *orbit = Orbit::default();
        }
        return;
    }
    let acts = orbit.held && !orbit.latched && !gui.0;
    *orbit = Orbit::default();
    if !acts {
        return;
    }
    let (Ok(window), Some((camera, eye))) = (window.single(), cameras.iter().find(|(c, _)| c.is_active)) else {
        return;
    };
    let Some(cursor) = window.cursor_position() else { return };
    let Ok(ray) = camera.viewport_to_world(eye, cursor) else {
        return;
    };
    let w = &mut world.0;
    let controlled = paragon_script::controlled(w);
    if w.get(controlled).is_none() || w.creature_dead(controlled) {
        return;
    }
    let near = |middle: Vec3, reach: f32| {
        let along = (middle - ray.origin).dot(*ray.direction);
        (along > 0.0)
            .then(|| (ray.origin + *ray.direction * along).distance(middle))
            .filter(|d| *d < reach)
    };
    // A creature: its middle a metre up (Bevy is Y up), within 0.8 m of the ray.
    let creature = creatures
        .iter()
        .filter(|(o, _, v)| o.0 != controlled && **v != Visibility::Hidden)
        .filter(|(o, _, _)| {
            w.get(o.0)
                .is_some_and(|c| c.kind == paragon_script::ObjectType::Creature && c.active)
        })
        .filter_map(|(o, at, _)| near(at.translation() + Vec3::Y, 0.8).map(|d| (o.0, d)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(o, _)| o);
    if let Some(target) = creature {
        if w.creature_dead(target) {
            // A corpse: kind 8 (use) when it has a lootable body bag (GameModeExplore::GetPrimaryActionKind 0x0070CAD0,
            // CCCreature::HasLootableBodyBag 0x006AB100), else nothing; the use goes to its bag in its place
            // (GameModeExplore::PerformActionOnTarget 0x00712830, then Orders::UseObject; DAOLib dev/GUI.md, "What the
            // click does by target"). #238: the Wilds' blood vials are taken this way.
            if let Some(bag) = paragon_script::lootable_body_bag(w, target) {
                crate::interact::use_object(&mut world, &install.0, bag, controlled);
            }
            return;
        }
        if paragon_script::hostile_to(w, controlled, target) {
            // Orders::Attack for each selected member.
            for member in paragon_script::selection(w) {
                if w.creature_dead(member) {
                    continue;
                }
                w.clear_all_commands(member);
                let mut order = paragon_script::CommandData {
                    kind: paragon_script::ATTACK,
                    ints: vec![0],
                    objects: vec![target],
                    ..paragon_script::CommandData::default()
                };
                order.set_flag(paragon_script::FLAG_PLAYER, true);
                w.add_command(member, order);
            }
            info!("attack {}", w.get(target).map_or("?", |o| o.tag.as_str()));
        } else if talks(w, target, dialogs.iter().any(|o| o.0 == target)) {
            talk_order(w, target);
            info!("talk to {}", w.get(target).map_or("?", |o| o.tag.as_str()));
        } else {
            info!("no action on {}", w.get(target).map_or("?", |o| o.tag.as_str()));
        }
        return;
    }
    // A placeable: its middle half a metre up, within 1 m of the ray.
    let placeable = usable
        .iter()
        .filter_map(|(o, at)| near(at.translation() + Vec3::Y * 0.5, 1.0).map(|d| (o.0, d)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(o, _)| o);
    if let Some(target) = placeable {
        let _shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        crate::interact::use_object(&mut world, &install.0, target, controlled);
        return;
    }
    ground.0 = Some(cursor);
}

/// script.ldf's GM_COMBAT: 0x0070CAD0 gives no talk in it (`GameModeController::GetGameMode() == 1`).
const GM_COMBAT: i32 = 1;

/// Whether the primary click talks to a living creature that is not hostile: 0x0070CAD0's (ID 16224) answer 3 for an
/// object of type 6, read by paragon-agent-2's helper (2026-10-23, #34). A corpse (kind 8, its body bag) and a hostile
/// creature (kind 4, by its `IsHostile` at +0x4E8, here `hostile_to`) are taken ahead of this in `act_button`.
///
/// - the controlled creature: 0, nothing;
/// - a member of the active party (`CCParty::IsInParty` 0x00631830): 3 while the controlled creature's combat data
///   (+0xC60) word 0 is 0, else -1, nothing; that word taken as its combat state (inferred, as follow.rs takes it);
/// - another with the byte +0x860 set (inferred: a conversation) and the game mode not 1 (combat): 3;
/// - else 0, nothing, and no move either, the ground not being under the cursor.
///
/// The test of +0x7F0 ahead of the last (0 lets it run) is not read and is taken as 0 (inferred).
fn talks(world: &paragon_script::World, object: u32, has_dialog: bool) -> bool {
    let controlled = paragon_script::controlled(world);
    if object == controlled || world.get(object).is_none() {
        return false;
    }
    if paragon_script::members_in_order(world).contains(&object) {
        return world
            .get(controlled)
            .is_some_and(|c| c.state.get("combat_state").copied().unwrap_or(0) == 0);
    }
    has_dialog && world.interface.game_mode != GM_COMBAT
}

/// The primary click's talk (0x00712830 case 3 → `Orders::Talk` 0x007F64C0, ID 21387, read 2026-10-23): the first
/// selected creature (the selection less those whose effects disable input, mask 0x80: not kept, #34) is given, where it
/// and the target are not hostile (IsObjectHostile 0x0064B900), CommandStartConversation (0x0069EE80, ID 14349: type 18,
/// object 0 the target, string 0 the name at 0x00C2BE00, taken as empty (inferred), so the target's own conversation) at
/// the back of its queue (QueueNewCommand 0x0073D000's front argument 0), after the add behaviour's clear: the override -1
/// makes `CCObject::QueueCommand` (0x0073CD10) take commands.gda's (table 94) `AddBehavior` (`AddBehaviorSelf` behind one
/// of its own kind), 2 for row 18 "Initiate Dialog" in both, so `ClearAllCommands(1)` first: a second click does not
/// queue a second conversation (seen in play before this). The target's AI level raised to 1 where it is 0 is the AI
/// master's, not kept.
fn talk_order(world: &mut paragon_script::World, target: u32) {
    let Some(&speaker) = paragon_script::selection(world).first() else {
        return;
    };
    if paragon_script::hostile_to(world, speaker, target) {
        return;
    }
    let mut order = paragon_script::CommandData {
        kind: paragon_script::START_CONVERSATION,
        objects: vec![target],
        strings: vec![String::new()],
        ..paragon_script::CommandData::default()
    };
    order.set_flag(paragon_script::FLAG_PLAYER, true);
    world.clear_all_commands(speaker);
    world.add_command(speaker, order);
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_script::{ObjectType, World};

    fn with_hero() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        paragon_script::restore_selected(&mut w, hero, paragon_script::OBJECT_INVALID);
        let area = w.get(hero).map_or(0, |o| o.area);
        (w, hero, area)
    }

    /// One with a conversation is talked to outside combat; the controlled creature and one without a conversation are
    /// not (0x0070CAD0's creature branch).
    #[test]
    fn who_the_primary_click_talks_to() {
        let (mut w, hero, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, [2.0, 0.0, 0.0]);
        assert!(talks(&w, friend, true));
        assert!(!talks(&w, friend, false));
        assert!(!talks(&w, hero, true));
        w.interface.game_mode = GM_COMBAT;
        assert!(!talks(&w, friend, true));
    }

    /// The talk goes to the first selected as a conversation command on the target, its own conversation, in place of
    /// what it was doing: two clicks give one conversation.
    #[test]
    fn the_talk_order_is_one_conversation_command() {
        let (mut w, hero, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, [2.0, 0.0, 0.0]);
        talk_order(&mut w, friend);
        talk_order(&mut w, friend);
        let h = w.get(hero).unwrap();
        let talks: Vec<_> = h.current.iter().chain(h.commands.iter()).collect();
        assert_eq!(talks.len(), 1);
        assert_eq!(talks[0].kind, paragon_script::START_CONVERSATION);
        assert_eq!(talks[0].objects, vec![friend]);
    }
}
