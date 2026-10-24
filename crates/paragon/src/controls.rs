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
//! taken by a ray against each creature's capsule and each placeable's boxes (the engine picks by geometry, 0x0070EAA0); Shift's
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
            .init_resource::<DragBox>()
            .add_systems(Startup, spawn_drag_outline)
            .add_systems(PreUpdate, (act_button, drag_box).after(bevy::input::InputSystems));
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
    usable: Query<(Entity, &ScriptObject), With<crate::interact::Usable>>,
    // A placeable's mesh entities and their boxes.
    meshes: (
        Query<&Children>,
        Query<(&bevy::camera::primitives::Aabb, &GlobalTransform)>,
    ),
    dialogs: Query<&ScriptObject, With<crate::dialogue::Dialog>>,
    install: Res<crate::level::Install>,
    grid: Option<Res<crate::walk::Grid>>,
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
    let acts = orbit.held && !orbit.latched && !gui.0 && !gui.took_press(buttons.act);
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
    // A creature: its body (`creature_under_ray`), met by the ray before the ground is.
    let ground_at = grid
        .as_ref()
        .and_then(|g| crate::walk::ground_along(&g.0, ray))
        .map(|(_, t)| t);
    let creature = creature_under_ray(w, &install.0, ray, controlled, ground_at, &creatures);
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
    // A placeable: the nearest of its meshes' boxes the ray goes into (each mesh's Aabb in its own frame), not beyond
    // the ground. INFERRED (#169): the engine picks by the model's geometry (0x0070EAA0); the boxes stand in.
    let (children, boxes) = meshes;
    let placeable = usable
        .iter()
        // An inactive object is not picked, as an inactive creature is not (above): SetObjectActive's slot +0x140
        // (0x0069A950) hides a deactivated object's model (0x00695C20(0): its shown flag +0x18C and fade), and the pick
        // (0x0070EAA0) takes only what the cursor's ray met in the drawn scene. Ostagar's tower keeps its closed and open
        // gates in one place, one of them inactive. Of an object hit, the pick then refuses everything, ground included,
        // when the object's interactive byte (+0x42C, slot 0x194) is clear, as `use_object` below does.
        .filter(|(_, o)| w.get(o.0).is_some_and(|p| p.active))
        .filter_map(|(entity, o)| {
            std::iter::once(entity)
                .chain(children.iter_descendants(entity))
                .filter_map(|e| boxes.get(e).ok())
                .filter_map(|(aabb, place)| box_hit(ray, aabb, place))
                .min_by(f32::total_cmp)
                .map(|t| (o.0, t))
        })
        .filter(|(_, t)| ground_at.is_none_or(|g| *t <= g + 0.5))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(o, _)| o);
    if let Some(target) = placeable {
        let _shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        crate::interact::use_object(&mut world, &install.0, target, controlled);
        return;
    }
    ground.0 = Some(cursor);
}

/// The creature the ray meets: its body, a capsule up from its feet of its appearance's PerSpace radius and Height (Height_F
/// for a woman), met by the ray before the ground is (`ground_at`, the ray's distance to it; Bevy is Y up), the nearest
/// but `except` (the controlled creature). INFERRED (#169): the engine picks by the figure's geometry (0x0070EAA0); the
/// capsule stands in for it. Shared by the right button's action and the left button's selection (hud.rs `pick`), which
/// asked for the middle within 0.8 m of the ray and so took a follower for a click on the ground or the wall beside or
/// behind it (#253).
pub fn creature_under_ray(
    w: &paragon_script::World,
    install: &daolib_sys::Index,
    ray: Ray3d,
    except: u32,
    ground_at: Option<f32>,
    creatures: &Query<(&ScriptObject, &GlobalTransform, &Visibility)>,
) -> Option<u32> {
    creature_hit(w, |c| body_size(install, c), ray, except, ground_at, creatures.iter())
}

/// A creature's body: the radius and height of its capsule, from its appearance's PerSpace and Height (Height_F for a woman).
fn body_size(install: &daolib_sys::Index, c: &paragon_script::Object) -> (f32, f32) {
    let number = |column: &str| {
        install
            .worksheet_cell(2, c.appearance, column)
            .ok()
            .and_then(|v| v.number())
            .map(|n| n as f32)
            .filter(|n| *n > 0.0)
    };
    let female = c.state.get("gender").copied() == Some(2);
    let radius = number("PerSpace").unwrap_or(0.4);
    let height = number(if female { "Height_F" } else { "Height" }).unwrap_or(1.8);
    (radius, height.max(2.0 * radius))
}

fn creature_hit<'a>(
    w: &paragon_script::World,
    size: impl Fn(&paragon_script::Object) -> (f32, f32),
    ray: Ray3d,
    except: u32,
    ground_at: Option<f32>,
    creatures: impl Iterator<Item = (&'a ScriptObject, &'a GlobalTransform, &'a Visibility)>,
) -> Option<u32> {
    creatures
        .filter(|(o, _, v)| o.0 != except && **v != Visibility::Hidden)
        .filter_map(|(o, at, _)| {
            let c = w
                .get(o.0)
                .filter(|c| c.kind == paragon_script::ObjectType::Creature && c.active)?;
            let (radius, height) = size(c);
            let feet = at.translation();
            body_hit(ray, feet + Vec3::Y * radius, feet + Vec3::Y * (height - radius), radius).map(|t| (o.0, t))
        })
        .filter(|(_, t)| ground_at.is_none_or(|g| *t <= g))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(o, _)| o)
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

/// The select button's drag box (DAOLib dev/PARTY.md "Box selection", "In detail"; b6602c8, read statically): a drag
/// begins once the pointer has moved 4 pixels across from the press (x only, no time test, in the close view as in the
/// tactical); while it lasts the living members of the active party (+0x234, in its order; no controllable test) whose
/// origin (+0x120), projected by the camera, is in the half-open rectangle are taken, one behind the camera never, and
/// with Shift those already selected are kept, even off the screen. At the release a list that is not empty replaces
/// the selection and control goes to its first member in the party's order; an empty one keeps the selection (a box
/// never deselects). Under 4 pixels it is a click (hud.rs `pick`). The outline is GraphicsStructures::SelectionBox, an
/// opaque gold (0xFF, 0xCC, 0x00) screen-space rectangle. Inferred (#169): the colour's channel order; the gate at slot
/// 0x40 of [[app+0x114]+0x60] not ported.
#[derive(Resource, Default)]
pub struct DragBox {
    from: Option<Vec2>,
    on: bool,
    taken: Vec<u32>,
    /// A drag ended this frame: the select button's release is the box's, not a click.
    pub ended: bool,
}

/// The pixels across the pointer moves before a press is a drag.
const DRAG_FROM: f32 = 4.0;

#[derive(Component)]
struct DragOutline;

fn spawn_drag_outline(mut commands: Commands) {
    commands.spawn((
        DragOutline,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb_u8(0xFF, 0xCC, 0x00)),
        Visibility::Hidden,
    ));
}

#[allow(clippy::too_many_arguments)]
fn drag_box(
    buttons: Res<MouseButtons>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    gui: Res<crate::hud::GuiTaken>,
    mut drag: ResMut<DragBox>,
    window: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render_path::PathCamera>>,
    creatures: Query<(&ScriptObject, &GlobalTransform)>,
    mut outline: Query<(&mut Node, &mut Visibility), With<DragOutline>>,
    mut world: ResMut<ScriptWorld>,
) {
    drag.ended = false;
    let cursor = window.single().ok().and_then(Window::cursor_position);
    if mouse.just_pressed(buttons.select) && !gui.0 {
        *drag = DragBox {
            from: cursor,
            ..DragBox::default()
        };
    }
    // The interface takes a press in the frame's Update, after this system: a drag begun under it ends one frame later (#253).
    if drag.from.is_some() && gui.took_press(buttons.select) {
        *drag = DragBox::default();
        if let Ok((_, mut shown)) = outline.single_mut() {
            *shown = Visibility::Hidden;
        }
        return;
    }
    let Some(from) = drag.from else { return };
    if let Some(at) = cursor
        && mouse.pressed(buttons.select)
    {
        drag.on |= (at.x - from.x).abs() >= DRAG_FROM;
        if drag.on {
            let (low, high) = (from.min(at), from.max(at));
            let w = &world.0;
            let mut taken: Vec<u32> = Vec::new();
            if let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) {
                let inside: Vec<u32> = creatures
                    .iter()
                    .filter_map(|(o, place)| {
                        let p = camera.world_to_viewport(eye, place.translation()).ok()?;
                        (p.x >= low.x && p.x < high.x && p.y >= low.y && p.y < high.y).then_some(o.0)
                    })
                    .collect();
                let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
                let kept = if shift {
                    paragon_script::selection(w)
                } else {
                    Vec::new()
                };
                taken = paragon_script::members_in_order(w)
                    .into_iter()
                    .filter(|m| !w.creature_dead(*m) && (inside.contains(m) || kept.contains(m)))
                    .collect();
            }
            drag.taken = taken;
            if let Ok((mut node, mut shown)) = outline.single_mut() {
                node.left = Val::Px(low.x);
                node.top = Val::Px(low.y);
                node.width = Val::Px(high.x - low.x);
                node.height = Val::Px(high.y - low.y);
                *shown = Visibility::Visible;
            }
        }
        return;
    }
    // Released (or the pointer left the window).
    if drag.on {
        drag.ended = true;
        let taken = std::mem::take(&mut drag.taken);
        if let Some((&first, rest)) = taken.split_first() {
            let w = &mut world.0;
            paragon_script::select(w, first, false);
            for &m in rest {
                paragon_script::select(w, m, true);
            }
        }
    }
    drag.from = None;
    drag.on = false;
    if let Ok((_, mut shown)) = outline.single_mut() {
        *shown = Visibility::Hidden;
    }
}

/// How far along a ray it enters a mesh's box (its Aabb in the mesh's own frame, placed by its transform): the slab test
/// in the box's frame, the distance measured in the world's.
fn box_hit(ray: Ray3d, aabb: &bevy::camera::primitives::Aabb, place: &GlobalTransform) -> Option<f32> {
    let to_local = place.affine().inverse();
    let origin = to_local.transform_point3(ray.origin);
    let direction = to_local.transform_vector3(*ray.direction);
    let (low, high) = (Vec3::from(aabb.min()), Vec3::from(aabb.max()));
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for axis in 0..3 {
        let (o, d) = (origin[axis], direction[axis]);
        if d.abs() < 1e-8 {
            if o < low[axis] || o > high[axis] {
                return None;
            }
            continue;
        }
        let (a, b) = ((low[axis] - o) / d, (high[axis] - o) / d);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
        if near > far {
            return None;
        }
    }
    // The local parameter scaled back to the world's distance.
    Some(place.affine().transform_vector3(direction * near).length())
}

/// How far along a ray it comes within `radius` of the segment from `a` to `b` (a capsule's spine), at its nearest
/// approach to the spine; none where it passes wider, or behind its start.
fn body_hit(ray: Ray3d, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    let d = *ray.direction;
    let u = b - a;
    let w0 = ray.origin - a;
    let (aa, bb, cc) = (d.dot(d), d.dot(u), u.dot(u));
    let (dd, ee) = (d.dot(w0), u.dot(w0));
    let den = aa * cc - bb * bb;
    let mut s = if den.abs() > 1e-6 {
        ((bb * ee - cc * dd) / den).max(0.0)
    } else {
        0.0
    };
    let mut k = if cc > 1e-6 {
        ((bb * s + ee) / cc).clamp(0.0, 1.0)
    } else {
        0.0
    };
    // With the spine's point clamped, the ray's nearest point to it again.
    s = ((a + u * k - ray.origin).dot(d) / aa).max(0.0);
    if cc > 1e-6 {
        k = ((ray.origin + d * s - a).dot(u) / cc).clamp(0.0, 1.0);
    }
    let gap = (ray.origin + d * s).distance(a + u * k);
    (gap < radius).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_a_body_and_misses_beside_it() {
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let (a, b) = (Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, 1.4, 0.0));
        assert!(body_hit(ray(0.0), a, b, 0.4).is_some_and(|t| (t - 10.0).abs() < 1e-3));
        assert!(body_hit(ray(0.3), a, b, 0.4).is_some());
        assert!(body_hit(ray(0.5), a, b, 0.4).is_none());
        // Above the head.
        let over = Ray3d::new(Vec3::new(0.0, 2.5, 10.0), Dir3::NEG_Z);
        assert!(body_hit(over, a, b, 0.4).is_none());
    }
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

    /// #253: the left button's pick is the capsule before the ground, not a 0.8 m sphere about the middle: a ray passing
    /// 0.7 m beside a follower, or a follower beyond the ground the ray meets, picks nobody; one through it picks it.
    #[test]
    fn a_click_beside_or_behind_the_ground_picks_no_follower() {
        let (mut w, hero, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, [2.0, 0.0, 0.0]);
        let (object, place) = (ScriptObject(friend), GlobalTransform::from(Transform::IDENTITY));
        let size = |_: &paragon_script::Object| (0.4, 1.8);
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let pick = |ray: Ray3d, except: u32, ground: Option<f32>, visible: Visibility| {
            creature_hit(
                &w,
                size,
                ray,
                except,
                ground,
                std::iter::once((&object, &place, &visible)),
            )
        };
        assert_eq!(pick(ray(0.0), hero, None, Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.7), hero, None, Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), hero, Some(5.0), Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), hero, Some(10.5), Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.0), friend, None, Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), hero, None, Visibility::Hidden), None);
    }

    /// #253: the interface's press is the interface's release too, per button.
    #[test]
    fn the_interface_takes_the_press_it_took() {
        let mut gui = crate::hud::GuiTaken::default();
        assert!(!gui.took_press(MouseButton::Left));
        gui.1[0] = true;
        assert!(gui.took_press(MouseButton::Left));
        assert!(!gui.took_press(MouseButton::Right));
    }
}
