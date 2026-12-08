//! The mouse in the world: the cursor's pick (the engine's, `UpdateCursor` 0x0070F270 over the ray through the physics
//! scene), the camera's hold on the act button, and the select button's drag box. What a click then does is its
//! messages' (input/clicks.rs), which the mapper sends and the cursor's group lets through.
//!
//! - **The buttons:** the right button acts and the left selects, swapped where the options' `SwapMouseButtons` is set
//!   (ClientOptions +0x350 through 0x00838210, which swaps DirectInput's 0x0C and 0x0D both for events, 0x00880230, and
//!   for the polled query, 0x0087E13B): [`MouseButtons`].
//! - **The look** is the act button held: the camera's (`CameraControllerBase::ReadInput` 0x007EDC60) latches once the
//!   mouse's x and y motion, summed with their signs (input 11 plus input 12, as whole mickeys into its +0x18,
//!   0x007EDEB7 and 0x007EDEDE), is more than 30 mickeys either way (`DelayCameraLookOffset`, ClientOptions +0x634
//!   rounded by 0x008E34F0), the motion before it dropped ([`Orbit`]). While it is latched the cursor's group is
//!   `CursorLookMode` (0x00710120), which lets no click through.
//! - **The target under the cursor** (#256) is the engine's: the cursor's ray through the physics scene and the pick's
//!   walk over its hits (`cursor_pick`; DAOLib dev/GUI.md, "The cursor's pick"). UpdateCursor (0x0070F270) lets the
//!   attribute GUITargetedPlayer (0x00C35FF0), when neither 0 nor -1, stand for the pick's answer; it is set with the
//!   cursor over a portrait (gui.rs). The pick runs as the mode's update calls it ([`update_cursor`], [`UnderCursor`]).
//!
//! Inferred (#169): a creature met by a capsule in place of its own shapes and selection volume (`object_verdict` and
//! `pick` list the pick's other inferences). The cursor's shapes are cursor.rs's (#338), the glow glow.rs's (#339).

use crate::camera::projection::Segment;
use crate::scripting::{Draws, rules};
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::gui::Interface;
use paragon_core::input::pick::{Hit, Met, Picked, Verdict, creature_verdict, pick};
use paragon_core::world::state::object::{ObjectType, model_state::ModelState};
use paragon_data::tables::Tables;

/// Which button acts and which selects.
#[derive(Resource, Clone, Copy)]
pub struct MouseButtons {
    pub act: MouseButton,
    pub select: MouseButton,
}

impl Default for MouseButtons {
    fn default() -> Self {
        let swapped = crate::ui::options::load().number("ControlOptions.SwapMouseButtons") != 0.0;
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

/// The mouse's options as the camera's input read takes them (`CameraControllerBase::ReadInput` 0x007EDC60): the
/// sensitivity scaling the orbit's mickeys (ClientOptions +0x360, `MouseSensitivity`), and the turn and the tilt turned
/// the other way (+0x330 `InvertXAxis`, +0x340 `InvertYAxis`, 0x007EE482 and 0x007EE4A4); the zoom's (+0x370,
/// `MouseZoomSensitivity`: the wheel's step, `CameraControllerExplore::Update` 0x007714B0, and the zoom keys' rate,
/// 0x007EE1E0); the screen's edge panning the tactical view (+0x1F8, `GameOptions.ScreenEdgePanning`, 0x007EE53D).
#[derive(Resource, Clone, Copy)]
pub struct MouseOptions {
    pub sensitivity: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub zoom_sensitivity: f32,
    pub edge_panning: bool,
}

impl Default for MouseOptions {
    fn default() -> Self {
        let options = crate::ui::options::load();
        Self {
            sensitivity: options.number("ControlOptions.MouseSensitivity"),
            invert_x: options.number("ControlOptions.InvertXAxis") != 0.0,
            invert_y: options.number("ControlOptions.InvertYAxis") != 0.0,
            zoom_sensitivity: options.number("ControlOptions.MouseZoomSensitivity"),
            edge_panning: options.number("GameOptions.ScreenEdgePanning") != 0.0,
        }
    }
}

/// The mouse's hold on the camera (`CameraControllerBase::ReadInput` 0x007EDC60, its +0x10 latch and +0x18 travel): the
/// act button (input 14, `CameraControlMode`) or the middle button (input 16, `CameraPanMode`) held. The middle button,
/// or both buttons together (input 6, `LookAndRunForward`), latch at once (0x007EDE74); the act button alone once its
/// travel passes `DelayCameraLookOffset` (0x007EDF31); with neither held the latch goes (0x007EE00E; the travel
/// of a press that never latched stays, 0x007EE008). Latched, the act button turns the camera and the middle one alone
/// pans the tactical view (camera.rs).
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Orbit {
    /// The latch and its travel (`ReadInput`'s +0x10 and +0x18, core's rule): the camera takes the mouse only while
    /// `latched` is set (camera.rs).
    #[deref]
    pub look: paragon_core::camera::look_latch::LookLatch,
}

/// The ground under a click that acted on no object, for the party's group move (walk.rs `click_route`): the point the
/// cursor's pick met, in the game's axes. `UpdateCursor` (0x0070F270) keeps the pick's ground record (explore +0xD0)
/// and the move goes to it (`MoveCharacterToLocationMessage` 0x0070C9A0 → `MoveTo` 0x0070BE80; DAOLib dev/GUI.md).
#[derive(Resource, Default)]
pub struct GroundClick(pub Option<Vec3>);

/// What is under the cursor this frame (`GameModeExplore::UpdateCursor` 0x0070F270, ID 16280, each frame from the
/// mode's update 0x00712F90 at 0x0071306A): the cursor object (explore +0xCC), else the ground met (+0xD0) and whether
/// `GameModeExplore::CanMoveTo` (0x0070C840) lets it be walked to (+0xD4). The attribute `GUITargetedPlayer`
/// (0x00C35FF0), a portrait's rollover, stands for the object when neither 0 nor -1 (0x0070F2A2-0x0070F2C0). The pick
/// answers nothing over the interface (0x0070EAAC). Read by the act button's release, the cursor's shape (cursor.rs)
/// and the hover's glow (glow.rs).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub enum UnderCursor {
    #[default]
    Nothing,
    Object(u32),
    /// The ground met, in the game's axes, and whether it is walkable.
    Ground {
        at: Vec3,
        walkable: bool,
    },
}

impl UnderCursor {
    /// The cursor object (explore +0xCC), a portrait's creature among them.
    pub fn object(self) -> Option<u32> {
        match self {
            Self::Object(id) => Some(id),
            _ => None,
        }
    }

    /// Ground met that can be walked to.
    pub fn walkable_ground(self) -> bool {
        matches!(self, Self::Ground { walkable: true, .. })
    }
}

/// The id the pick keeps from one pick to the next (`GameModeExplore` +0x6E8, -1 for none; core's `pick` says what
/// writes it): of two living creatures whose selection actors the ray meets, the one the last pick took stays picked.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPick(pub Option<u32>);

/// The mode's update's pick ([`update_cursor`]), after the frame's click messages (`EclipseGame::Update` 0x00412EB0:
/// the input's dispatch, then `FrameUpdate`, whose mode update calls `UpdateCursor` 0x0070F270): a click acts on the
/// pick the last update made.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pick;

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MouseButtons>()
            .init_resource::<MouseOptions>()
            .init_resource::<Orbit>()
            .init_resource::<GroundClick>()
            .init_resource::<DragBox>()
            .init_resource::<UnderCursor>()
            .init_resource::<LastPick>()
            .add_systems(Startup, spawn_drag_outline)
            // The messages of the frame's clicks are handled as they are dispatched, before the mode's update
            // (`EclipseGame::Update` 0x00412EB0: the dispatch, then `FrameUpdate`).
            .configure_sets(PreUpdate, Pick.after(crate::input::clicks::ClickMessages))
            .add_systems(
                PreUpdate,
                (
                    read_look,
                    update_cursor.in_set(Pick),
                    // The mode's update reads the inputs `InputSet::Read` filled (GameModeExplore::Update 0x00712F90).
                    drag_box.after(update_cursor),
                )
                    .after(crate::input::InputSet::Read),
            );
    }
}

/// What the pick reads of the app, and the countdown it keeps between its runs.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CursorFrame<'w, 's> {
    time: Res<'w, Time<crate::frame::Frame>>,
    countdown: Local<'s, paragon_core::input::cursor::PickCountdowns>,
    pointer: Pointer<'w, 's>,
    inputs: Res<'w, crate::input::Inputs>,
    over: Res<'w, crate::ui::hud::PointerOverGui>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures<'w, 's>,
    install: Res<'w, crate::world::level::Install>,
    scene: PickScene<'w, 's>,
    hits: Local<'s, Vec<Hit>>,
}

/// The cursor and highlight writes, after the core pick's read-only world access ends.
#[derive(SystemParam)]
pub struct CursorWrites<'w, 's> {
    under: ResMut<'w, UnderCursor>,
    last: ResMut<'w, LastPick>,
    interface: Option<ResMut<'w, Interface>>,
    models: Query<'w, 's, &'static mut ModelState>,
}

/// The pick (`UpdateCursor` 0x0070F270; [`UnderCursor`]). At most 15 times a second, as the mode's update's countdown
/// lets it ([`paragon_core::input::cursor::PickCountdowns`]: +0x6E4, 0x0071302D..0x007130A6, the explore and combat
/// modes' each their own), by the mode's seconds, which run while the game is paused (the frame clock,
/// [`crate::frame::Frame`]: a paused move order needs the pick, #519), at every frame while an ability is aimed, and on
/// the frame after one with no pointer in the window. Between runs the last answer stands, and so do the cursor shape's
/// and the look-at hover's (their own dt is the frame's: INFERRED, that `UpdateCursorShape` is called every frame).
/// The pick reads the scene in parallel; its resulting cursor and highlight writes are applied together.
pub fn update_cursor(mut frame: Option<CursorFrame>, mut access: ParamSet<(&World, CursorWrites)>) {
    let Some(f) = &mut frame else { return };
    let (found, kept, highlight) = {
        let world = access.p0();
        if !rules::has_rules(world) {
            return;
        }
        let w = rules::rules(world);
        // `AxisPair(CursorPosition)` (input 0x2B, 0x0071308F): -1 on both with the cursor held or out of the client
        // area.
        let point = f
            .inputs
            .axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition);
        let aiming = w.input().aim.is_in_targeting_mode();
        let dt = f.time.delta_secs();
        let mode = w.game_mode_controller().mode();
        if !f.countdown.of(mode).explore_update(dt, aiming, point) {
            return;
        }
        // CanMoveTo's mover: the controlled creature's safe-location probe (its movement parameters' +4 and the other
        // creatures' controllers), read from the world and the install's tables.
        let controlled = paragon_core::game::party::selection::controlled(w.party_state());
        // The id the pick keeps ([`LastPick`]), where this pick set it.
        let mut kept = None;
        let picked = 'pick: {
            // The pick answers nothing with the pointer over the interface (MouseOverInterface, 0x0070EAAC).
            if f.over.over {
                break 'pick Picked::Nothing;
            }
            // `CastCursorRay` (0x0070B590): the ray is cast from `AxisPair(CursorPosition)` (input 0x2B, 0x00892670),
            // the window's pixels as ints; a negative one casts nothing (core `input::cursor::cast_cursor_ray`). The
            // point is -1 on both with the cursor held or out of the client area (`OnWindowMessage` 0x00414970,
            // `bindings::held_cursor_point`).
            let (x, y) = point;
            let (true, Some((camera, eye))) = (
                f.pointer.physical().is_some() && paragon_core::input::cursor::cast_cursor_ray(point),
                f.cameras.iter().find(|(c, _)| c.is_active),
            ) else {
                break 'pick Picked::Nothing;
            };
            let cursor = f.pointer.logical(x, y);
            let Some(cast) =
                crate::camera::projection::cursor_segment(camera, eye, cursor, f.scene.aspect.0, *f.scene.clip)
            else {
                break 'pick Picked::Nothing;
            };
            // With no scene in reach the pick has no records: no object and no ground (0x0070EB21 -> 0x0070EDF2), so
            // nothing is under the cursor and a click finds nowhere to walk (clicks.rs). No walk grid, mesh or terrain
            // is asked in its place.
            let Some(collision) = f.scene.scene() else {
                kept = Some(None); // MOV dword ptr [EBX + 0x6e8], ESI at 0x0070EDF2
                break 'pick Picked::Nothing;
            };
            let mut last = world.resource::<LastPick>().0;
            let picked = cursor_pick(
                w,
                &f.install.0,
                cast,
                &mut last,
                collision,
                &f.scene,
                &f.creatures,
                &mut f.hits,
                None,
            );
            kept = Some(last);
            picked
        };
        // `UpdateCursor`'s rule (core `input::pick::update_cursor`): the portrait's creature over the pick, the pick's
        // ground judged by CanMoveTo. The attribute's id is the object as it stands: the exe does not look it up
        // (0x0070F2C0).
        let mover = w.get(controlled).is_some();
        let grid = crate::movement::walk::current();
        let found = match paragon_core::input::pick::update_cursor(f.over.targeted_player, picked, |at, byte| {
            if !byte || !mover {
                return false;
            }
            let tables = crate::scripting::install_data::InstallData::new(&f.install.0, None);
            let probe = paragon_core::world::placement::safe_probe(w, &tables, controlled, false);
            can_move_to(byte, mover, at, &probe, grid.as_deref())
        }) {
            Picked::Object(target) => UnderCursor::Object(target),
            Picked::Ground { walkable, at } => UnderCursor::Ground {
                at: Vec3::from(at),
                walkable,
            },
            Picked::Nothing => UnderCursor::Nothing,
        };
        // UpdateHighlightedObject (0x0070D6E0) resolves each id first. If both are missing, keep the stored id.
        let highlight = if mode.is_explore_or_combat() {
            let old = w.interface().highlighted_object.filter(|&id| w.get(id).is_some());
            let new = found.object().filter(|&id| w.get(id).is_some());
            (old != new).then(|| {
                (
                    old.map_or([None; 2], |id| highlighted_models(w, id)),
                    new.map_or([None; 2], |id| highlighted_models(w, id)),
                    new,
                )
            })
        } else {
            None
        };
        (found, kept, highlight)
    };
    let mut write = access.p1();
    if let Some(kept) = kept {
        write.last.set_if_neq(LastPick(kept));
    }
    write.under.set_if_neq(found);
    if let Some((old, new, id)) = highlight {
        for (entities, highlighted) in [(old, false), (new, true)] {
            for entity in entities.into_iter().flatten() {
                if let Ok(mut model) = write.models.get_mut(entity) {
                    model.highlighted = highlighted;
                }
            }
        }
        if let Some(interface) = &mut write.interface {
            interface.highlighted_object = id;
        }
    }
}

/// The object's highlight also goes to its recorded body bag if the object has a model and the bag still exists.
fn highlighted_models(w: &paragon_core::world::World, id: u32) -> [Option<Entity>; 2] {
    let entity = w.entity_of(id).filter(|_| w.model_state(id).is_some());
    let bag = entity
        .filter(|_| w.get(id).is_some_and(|o| o.kind == ObjectType::Creature))
        .and_then(|_| w.creature(id))
        .map(|c| {
            c.corpse
                .body_bag
                .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID)
        })
        .filter(|&bag| {
            w.get(bag).is_some_and(|o| o.kind == ObjectType::Placeable)
                && w.placeable(bag).is_some_and(|p| p.container.is_body_bag != 0)
        })
        .and_then(|bag| w.entity_of(bag));
    [entity, bag]
}

/// `GameModeExplore::CanMoveTo` (0x0070C840) for the pick's ground record: the record is ground (kind 1) and its
/// walkable byte (+0x18) set, the party and a controlled creature with its area and movement exist, and
/// `CCArea::IsLocationSafe` (0x0073DE70, creatureCheck 0) passes for the controlled creature's movement: the grid's
/// IsFree at the point ([`crate::movement::walk::is_location_safe`], the mover's radius half its movement parameters'
/// +4) and the ray across its footprint over the level's shapes and the other creatures' controllers. A level with no
/// walk grid has no IsFree to fail.
fn can_move_to(
    walkable_byte: bool,
    mover_exists: bool,
    at: [f32; 3],
    probe: &paragon_core::world::placement::SafeProbe,
    grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
) -> bool {
    walkable_byte
        && mover_exists
        && grid.is_none_or(|g| crate::movement::walk::safe_location::is_location_safe(g, at, probe))
}

/// The camera's read of the mouse buttons (`CameraControllerBase::ReadInput` 0x007EDC60): the latch moved by the act
/// button, the middle button and both together, with the frame's motion. This is the base update's read; the tactical
/// view's second, `TacticalStep`'s (0x00771060), is the camera's frame's (camera/explore.rs). The camera's buttons
/// (`CameraControlMode` 14, `CameraPanMode` 16, `LookAndRunForward` 6) are allowed by the explore and combat modes'
/// groups alone (input/tables.rs): in a conversation or over a screen they latch nothing.
pub(crate) fn read_look(
    buttons: Res<MouseButtons>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut orbit: ResMut<Orbit>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    camera: Option<Res<crate::camera::GameCamera>>,
) {
    let camera_mode = mode.get().is_explore_or_combat();
    let look = camera_mode && mouse.pressed(buttons.act);
    let pan = camera_mode && mouse.pressed(MouseButton::Middle);
    let both = camera_mode && mouse.pressed(MouseButton::Left) && mouse.pressed(MouseButton::Right);
    let tactical = camera.as_ref().is_some_and(|c| c.is_tactical_view());
    orbit.look.read_input(look, pan, both, tactical, motion.delta.into());
}

/// Where a remote pick's ray comes from.
#[cfg(feature = "remote")]
pub enum PickFrom {
    /// A screen point of the camera as it stands.
    Cursor(Vec2),
    /// A ray given outright (Bevy's space): the game's camera's, for a comparison from one eye.
    Ray(Ray3d),
}

/// What the cursor's pick answers at a screen point (or along a ray) from the camera as it stands, for the remote
/// control's `paragon/pick`: "object" with its id, "ground" with whether it is walkable, or "nothing". The pick's
/// flag B is the camera's own either way.
#[cfg(feature = "remote")]
pub fn pick_at(world: &mut World, from: PickFrom) -> Result<(&'static str, Option<u32>, bool, Vec<String>), String> {
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once_with(pick_system, from)
        .map_err(|e| e.to_string())?
}

/// The pick's cast, from the cursor as `CastCursorRay` (0x0070B590) makes it.
#[cfg(feature = "remote")]
fn pick_system(
    In(from): In<PickFrom>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures,
    install: Res<crate::world::level::Install>,
    scene: PickScene,
    world: &World,
    last: Res<LastPick>,
) -> Result<(&'static str, Option<u32>, bool, Vec<String>), String> {
    let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active).ok_or("no camera")?;
    let cast = match from {
        PickFrom::Cursor(cursor) => {
            crate::camera::projection::cursor_segment(camera, eye, cursor, scene.aspect.0, *scene.clip)
                .ok_or("the cursor is off the camera's viewport")?
        }
        // A ray from the eye: the cast goes from the near plane to the far one along it.
        PickFrom::Ray(ray) => Segment {
            from: ray.origin + *ray.direction * scene.clip.near,
            to: ray.origin + *ray.direction * scene.clip.far,
        },
    };
    let w = rules::rules(world);
    let collision = scene.scene().ok_or("the area has no physics scene")?;
    let mut trace = Vec::new();
    let mut hits = Vec::new();
    // A pick beside the cursor's: the id the cursor's pick keeps is read, not written.
    let mut kept = last.0;
    let picked = cursor_pick(
        w,
        &install.0,
        cast,
        &mut kept,
        collision,
        &scene,
        &creatures,
        &mut hits,
        Some(&mut trace),
    );
    Ok(match picked {
        Picked::Object(id) => ("object", Some(id), true, trace),
        Picked::Ground { walkable, .. } => ("ground", None, walkable, trace),
        Picked::Nothing => ("nothing", None, false, trace),
    })
}

/// What the cursor's pick needs of the world beside the script objects: the collision scene, the rooms' seen states,
/// and the explore camera and the area's cutoff (the pick's flag B).
#[derive(bevy::ecs::system::SystemParam)]
pub struct PickScene<'w, 's> {
    ground: Option<Res<'w, crate::movement::ground::Ground>>,
    rooms: Res<'w, crate::world::rooms::RoomVisibility>,
    cutoff: Option<Res<'w, crate::camera::cutoff::Cutoff>>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    near_fade: Option<Res<'w, crate::camera::near_fade::NearFade>>,
    pub(crate) aspect: Res<'w, crate::camera::projection::PixelAspect>,
    pub(crate) clip: Res<'w, crate::camera::projection::SceneClip>,
    figures: Query<'w, 's, &'static crate::creature::figure::HasFigure>,
    shapes: Query<'w, 's, &'static crate::creature::body_shapes::BodyShapes>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

/// The pointer in the window's logical pixels: the remote control's when it has set one (a test's, which must not move
/// the player's mouse, #311), else the window's.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Pointer<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    #[cfg(feature = "gui")]
    remote: Option<Res<'w, crate::ui::gui::remote_hooks::GuiInput>>,
}

impl Pointer<'_, '_> {
    pub fn position(&self) -> Option<Vec2> {
        let window = self.window.single().ok()?;
        #[cfg(feature = "gui")]
        if let Some((x, y)) = self.remote.as_ref().and_then(|r| r.cursor) {
            return Some(Vec2::new(x as f32, y as f32) / window.scale_factor());
        }
        window.cursor_position()
    }

    /// The pointer in the window's physical pixels, the integers the cursor axes answer (`Input::AxisPair` 0x00892670).
    /// A physical pixel as the window's logical position the camera's projection takes.
    pub fn logical(&self, x: i32, y: i32) -> Vec2 {
        let scale = self.window.single().map_or(1.0, Window::scale_factor);
        Vec2::new(x as f32, y as f32) / scale
    }

    /// A logical position's whole physical pixel, each axis truncated toward zero as `ProjectToScreenInt` (0x00465700)
    /// makes the projection's (`_ftol2_sse` 0x008E34F0): the inverse of [`Self::logical`].
    pub fn pixel(&self, logical: Vec2) -> Vec2 {
        let scale = self.window.single().map_or(1.0, Window::scale_factor);
        (logical * scale).trunc()
    }

    pub fn physical(&self) -> Option<IVec2> {
        let window = self.window.single().ok()?;
        #[cfg(feature = "gui")]
        if let Some((x, y)) = self.remote.as_ref().and_then(|r| r.cursor) {
            return Some(IVec2::new(x as i32, y as i32));
        }
        window.physical_cursor_position().map(Vec2::as_ivec2)
    }
}

/// The creatures the pick looks at: entity, the object it draws, place, visibility.
pub type Creatures<'w, 's> = Query<'w, 's, (Entity, &'static Draws, &'static GlobalTransform, &'static Visibility)>;

/// The creatures' shapes in the physics scene, the half of `World::RaycastObjectIds` (0x00648FC0) the level's scene
/// ([`crate::movement::ground::Ground::object_ids`]) does not hold: each creature's selection capsule
/// ([`selection_capsule`], group 0x20000, the living's) and its model's body capsules (group 0x2, the living's and the
/// dead's), active and drawn creatures only, as the cursor's pick takes them ([`creature_bodies`]).
#[derive(bevy::ecs::system::SystemParam)]
pub struct CreatureShapes<'w, 's> {
    creatures: Creatures<'w, 's>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    figures: Query<'w, 's, &'static crate::creature::figure::HasFigure>,
    shapes: Query<'w, 's, &'static crate::creature::body_shapes::BodyShapes>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

/// The group of a creature's model's body shapes: the Creatures bit of the Items and Creatures pair
/// `World::ClassifyHit` tests in a hit's groups (`TEST AL, 0x3` at 0x00648B77; DAOLib dev/COLLISION.md's table: the
/// `.phy` flag "Creatures").
const BODY_GROUP: u32 = 0x2;

impl CreatureShapes<'_, '_> {
    /// The shapes read out of the app's world, for a rule over the whole world that asks them within it (the
    /// projectiles' flight, scripting/abilities.rs): each creature not hidden, its object, its place and its model's
    /// body capsules.
    pub fn held(&self) -> HeldShapes {
        HeldShapes(
            self.creatures
                .iter()
                .filter(|(_, _, _, v)| **v != Visibility::Hidden)
                .filter_map(|(entity, drawn, at, _)| {
                    let id = self.ids.get(drawn.0).ok()?.0;
                    let bodies = body_capsules(&self.figures, &self.shapes, &self.globals, entity).collect();
                    Some((id, at.translation(), bodies))
                })
                .collect(),
        )
    }
}

/// [`CreatureShapes`] as [`CreatureShapes::held`] read them: each creature's object, place and body capsules.
pub struct HeldShapes(Vec<(u32, Vec3, Vec<(Vec3, Vec3, f32)>)>);

impl HeldShapes {
    /// The creatures whose shapes the segment from `from` to `to` (the game's coordinates) meets under `mask`, each
    /// with how far along the segment its nearest shape is met, nearest first;
    pub fn object_ids(
        &self,
        w: &paragon_core::world::World,
        install: &paragon_assets::Index,
        from: [f32; 3],
        to: [f32; 3],
        mask: u32,
    ) -> Vec<(f32, u32)> {
        let bevy = |p: [f32; 3]| crate::coords::to_bevy(Vec3::from_array(p));
        let (origin, end) = (bevy(from), bevy(to));
        let reach = origin.distance(end);
        if reach <= 0.0 {
            return Vec::new();
        }
        let direction = (end - origin) / reach;
        let meets = |(a, b, r): (Vec3, Vec3, f32)| {
            paragon_assets::Geometry::Capsule {
                a: a.to_array(),
                b: b.to_array(),
                radius: r,
            }
            .raycast(origin.to_array(), direction.to_array(), reach)
        };
        let mut found: Vec<(f32, u32)> = self
            .0
            .iter()
            .filter_map(|(id, at, capsules)| {
                w.get(*id)
                    .filter(|c| c.kind == paragon_core::world::state::object::ObjectType::Creature)
                    .filter(|_| w.activity(*id).is_some_and(|a| a.active))?;
                let (ps, height) = body_size(install, w.creature(*id), w.model_state(*id)?);
                // The creature's selection actor, posed by `UpdateCoarseSelectionActor` (0x006A6FF0, called at
                // 0x006AA8CE).
                let selection = (mask & paragon_core::input::pick::SELECTION != 0 && !w.creature_dead(*id))
                    .then(|| selection_capsule(*at, ps, height)); // posed by 0x006A6FF0 at 0x006AA8CE
                let bodies: &[(Vec3, Vec3, f32)] = if mask & BODY_GROUP != 0 { capsules } else { &[] };
                selection
                    .into_iter()
                    .chain(bodies.iter().copied())
                    .filter_map(meets)
                    .min_by(f32::total_cmp)
                    .map(|t| (t, *id))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }
}

impl PickScene<'_, '_> {
    /// `CameraRig::IsFadedObject` (0x006C37A0): the camera is fading the creature (no rig, none faded).
    fn is_faded_object(&self, creature: Entity) -> bool {
        self.near_fade.as_ref().is_some_and(|n| n.is_faded_object(creature))
    }

    fn body_capsules(&self, creature: Entity) -> impl Iterator<Item = (Vec3, Vec3, f32)> + '_ {
        body_capsules(&self.figures, &self.shapes, &self.globals, creature)
    }

    /// The scene the pick is cast through: the area's one scene (`CastCursorRay` 0x0070B590), its placeables' shapes
    /// alone where the level has no static physics.
    fn scene(&self) -> Option<&crate::movement::ground::Ground> {
        self.ground.as_deref()
    }

    /// The pick's flag B (0x0070EAA0, DAOLib dev/GUI.md "The cursor's pick"): true when the GameModeController's +0x60,
    /// the CameraControllerExplore, is null or its slot 0x38 (0x0076F6E0, the cutoff's test, camera/cutoff.rs) answers
    /// true, the camera more than the cutoff height above the orbit's focus. No explore camera here is a null
    /// controller.
    fn flag_b(&self) -> bool {
        match (&self.camera, &self.cutoff) {
            (Some(camera), Some(cutoff)) => cutoff.camera_above(camera),
            _ => true,
        }
    }

    /// The creature the pick passes over (0x0070EC41 to 0x0070EC88, core's `pick_skips`): by the explore camera
    /// controller's `IsTacticalCamera` (slot 0x3C, 0x0076EF50) and the targeting attribute (`g_abilityTargeting`
    /// 0x00C35F60).
    fn skips(&self, w: &paragon_core::world::World) -> u32 {
        let tactical = self.camera.as_ref().is_some_and(|c| c.is_tactical_view());
        paragon_core::gui::system::pick_skips(w, tactical, w.input().aim.is_in_targeting_mode())
    }
}

/// A creature's body capsules in the world's space (creature/body_shapes.rs `BodyShapes`), none until its figure has
/// them.
fn body_capsules<'a>(
    figures: &Query<&crate::creature::figure::HasFigure>,
    shapes: &'a Query<&crate::creature::body_shapes::BodyShapes>,
    globals: &'a Query<&GlobalTransform>,
    creature: Entity,
) -> impl Iterator<Item = (Vec3, Vec3, f32)> + 'a {
    figures
        .get(creature)
        .ok()
        .and_then(|f| shapes.get(f.entity()).ok())
        .into_iter()
        .flat_map(|s| &s.0)
        .filter_map(|(node, local, shape)| {
            let at = globals.get(*node).ok()?.affine() * *local;
            let radius = shape.radius * at.matrix3.y_axis.length();
            match shape.kind {
                paragon_assets::ShapeKind::Capsule => {
                    let half = shape.height * 0.5;
                    Some((
                        at.transform_point3(Vec3::new(0.0, -half, 0.0)),
                        at.transform_point3(Vec3::new(0.0, half, 0.0)),
                        radius,
                    ))
                }
                paragon_assets::ShapeKind::Sphere => {
                    let centre = Vec3::from(at.translation);
                    Some((centre, centre, radius))
                }
                _ => None,
            }
        })
}

/// The script object `drawn` draws where it is an active creature: the only objects the pick's creature shapes are
/// made for.
fn active_creature(
    w: &paragon_core::world::World,
    drawn: Draws,
) -> Option<&paragon_core::world::state::object::Object> {
    w.ecs()
        .get::<paragon_core::world::state::object::Object>(drawn.0)
        .filter(|c| c.kind == paragon_core::world::state::object::ObjectType::Creature)
        .filter(|_| {
            w.ecs()
                .get::<paragon_core::world::state::activity::Activity>(drawn.0)
                .is_some_and(|a| a.active)
        })
}

/// A creature's PerSpace and Height (Height_F for a woman), the appearance's: what its selection capsule is made of.
pub(crate) fn body_size(
    install: &paragon_assets::Index,
    creature: Option<&paragon_core::game::combat::CreatureData>,
    model: &paragon_core::world::state::object::model_state::ModelState,
) -> (f32, f32) {
    let number = |column: &str| {
        install
            .worksheet_cell(2, model.appearance, column)
            .ok()
            .and_then(|v| v.number())
            .map(|n| n as f32)
            .filter(|n| *n > 0.0)
    };
    let female =
        paragon_core::world::creature::appearance::gender(creature) == paragon_core::gui::portrait::GENDER_FEMALE;
    let radius = number("PerSpace").unwrap_or(0.4);
    let height = number(if female { "Height_F" } else { "Height" }).unwrap_or(1.8);
    (radius, height)
}

/// A creature's selection capsule (`CCCreature`'s "CoarseSelectionActor", made by 0x006A1730 and re-posed by
/// 0x006A6FF0; DAOLib dev/GUI.md, "Creatures in the cursor's mask"): a kinematic capsule of radius PerSpace `ps` and
/// cylinder height Height `h`, groups 0x20000, spanning z' to z' + h + 2 ps above the feet at z, with z' = z - 1.8 ps
/// for a living creature with 2 ps > h, z - 1.6 ps for one with 2 ps <= h (0x00B004D8, 0x00B010F0); a dead one's, z -
/// h, does not count, the selection hit being for the living only. As the segment between the hemispheres' centres
/// (Bevy is Y up). INFERRED (#169): that 0x006A6FF0 runs every frame (the pose is taken as current) and that the
/// capsule's matrix is a translation alone.
pub(crate) fn selection_capsule(feet: Vec3, ps: f32, h: f32) -> (Vec3, Vec3, f32) {
    let bottom = feet.y - if 2.0 * ps > h { 1.8 } else { 1.6 } * ps;
    (
        Vec3::new(feet.x, bottom + ps, feet.z),
        Vec3::new(feet.x, bottom + ps + h, feet.z),
        ps,
    )
}

/// The creatures' shapes the ray meets, each with the creature's id, how far along the ray, and whether it is the
/// selection actor's: each creature's selection capsule (the living's only, [`selection_capsule`]; the selection group,
/// whose hit the pick keeps as a fallback, 0x0070ECC7) and the nearest of its body capsules (its model's `.phy` bone
/// shapes under the cursor's mask bit 2, for the living and the dead alike, `body`; a hit that ends the walk); active
/// and drawn creatures only.
fn creature_bodies<'a, B: IntoIterator<Item = (Vec3, Vec3, f32)>>(
    w: &'a paragon_core::world::World,
    size: impl Fn(
        &paragon_core::world::state::object::Object,
        &paragon_core::world::state::object::model_state::ModelState,
    ) -> (f32, f32)
    + 'a,
    body: impl Fn(Entity) -> B + 'a,
    faded: impl Fn(Entity) -> bool + 'a,
    ray: Ray3d,
    creatures: impl Iterator<Item = (Entity, &'a Draws, &'a GlobalTransform, &'a Visibility)> + 'a,
) -> impl Iterator<Item = (u32, f32, bool)> + 'a {
    creatures
        // The pick passes over an object the camera rig is fading (`IsFadedObject`, 0x0070EAA0, the call at
        // 0x0070EBF4).
        .filter(move |(e, _, _, v)| **v != Visibility::Hidden && !faded(*e))
        .filter_map(move |(entity, drawn, at, _)| {
            let c = active_creature(w, *drawn)?;
            let model = w
                .ecs()
                .get::<paragon_core::world::state::object::model_state::ModelState>(drawn.0)?;
            let (ps, height) = size(c, model);
            let id = c.id;
            let met = |(a, b, r): (Vec3, Vec3, f32)| body_hit(ray, a, b, r);
            let selection = (!w.creature_dead(id))
                .then(|| selection_capsule(at.translation(), ps, height))
                .and_then(met)
                .map(|t| (id, t, true));
            let bodies = body(entity)
                .into_iter()
                .filter_map(met)
                .min_by(f32::total_cmp)
                .map(|t| (id, t, false));
            Some(selection.into_iter().chain(bodies))
        })
        .flatten()
}

/// The engine's pick of what is under the cursor (#256): `GameModeExplore::CastCursorRay` (0x0070B590) casts the ray
/// through the physics scene (ground.rs `cursor_hits`: `World::Raycast` 0x006497A0, mask 0x2607 and the selection
/// group, nearest the camera first by `World::CompareHitsByCameraDistance` 0x0070B1A0), the creatures' selection actors
/// and bodies merged in by distance, and the pick (0x0070EAA0) walks them ([`pick`]), `last` the id it keeps between
/// picks (+0x6E8). What is drawn plays no part: an invisible area exit (a `.phy` and no mesh) is met, and a ray between
/// an open gate's wings meets the ground behind. Each hit it walks (distance, kind, groups, owner) is also written to
/// `trace` when given: the remote control's `paragon/pick` shows them, for comparing a pick with the game's.
fn cursor_pick(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    cast: Segment,
    last: &mut Option<u32>,
    collision: &crate::movement::ground::Ground,
    scene: &PickScene,
    creatures: &Creatures,
    hits: &mut Vec<Hit>,
    trace: Option<&mut Vec<String>>,
) -> Picked {
    let game = |v: Vec3| crate::coords::to_game(v).to_array();
    // The cast starts at the camera's near point and runs on without a length: CastCursorRay (0x0070B590) unprojects
    // the pixel to the near and far points only to find the direction, and World::Raycast gets an origin and that
    // direction (0x0070B683). Nothing nearer than the near plane is met; beyond the far plane is.
    let Some(ray) = cast.ray() else {
        return Picked::Nothing;
    };
    let raw = collision.cursor_hits(game(ray.origin), game(*ray.direction)); // the pick that calls it at 0x0070EB21
    if let Some(trace) = trace {
        let tag = |id: u32| w.get(id).map_or_else(|| id.to_string(), |o| o.tag.clone());
        trace.extend(raw.iter().map(|(h, owner)| {
            format!(
                "{:.2} m bits0 {:#x} owner {} at {:.2},{:.2},{:.2}",
                h.distance,
                h.bits0,
                owner.map_or_else(|| "level".to_owned(), tag),
                h.point[0],
                h.point[1],
                h.point[2]
            )
        }));
        for (entity, drawn, at, v) in creatures.iter() {
            let Some(c) = active_creature(w, *drawn) else {
                continue;
            };
            let Some(model) = w.model_state(c.id) else {
                continue;
            };
            let (ps, height) = body_size(install, w.creature(c.id), model);
            let selection =
                (!w.creature_dead(c.id)).then(|| ("selection", selection_capsule(at.translation(), ps, height)));
            let bodies = scene.body_capsules(entity).map(|b| ("bone", b));
            for (what, (a, b, r)) in selection.into_iter().chain(bodies) {
                if let Some(t) = body_hit(ray, a, b, r) {
                    trace.push(format!(
                        "{t:.2} m {what} capsule of {} r {r:.2} (PS {ps:.2} H {height:.2}, shown {})",
                        c.tag,
                        *v != Visibility::Hidden
                    ));
                }
            }
        }
    }
    hits.clear();
    hits.extend(
        raw.into_iter()
            .map(|(h, owner)| Hit::of(h.distance, h.bits0, owner, h.point)),
    );
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    // Keep the nearest 32 and insert after ties, so scene hits
    // precede creature hits at the same distance and creature hits keep their traversal order.
    for (id, distance, selection) in creature_bodies(
        w,
        |c, model| body_size(install, w.creature(c.id), model),
        |e| scene.body_capsules(e),
        |e| scene.is_faded_object(e),
        ray,
        creatures.iter(),
    ) {
        let index = hits.partition_point(|h| h.distance.total_cmp(&distance).is_le());
        if index == crate::movement::ground::CURSOR_HITS {
            continue;
        }
        if hits.len() == crate::movement::ground::CURSOR_HITS {
            hits.pop();
        }
        hits.insert(
            index,
            Hit {
                distance,
                met: Met::Object(id),
                selection,
            },
        );
    }
    // `CCArea::RoomAt` (0x0067B3A0, the area layout's slot +8 at +0x658: `IAreaLayout::RoomAt` 0x005D1E00, read
    // 2026-11-07) of the ground's point, as `Ground::room_at` has it (placeable shapes skipped, the room list, the
    // layout chunk): its room's seen state (+0x100) 0, never seen.
    let hidden_room = |at: [f32; 3]| {
        scene.rooms.state_of(collision.room_at(at)) == Some(paragon_core::world::rooms::RoomSeen::NeverSeen)
    };
    let (skips, aim_target_type) = (scene.skips(w), w.input().aim.aim_target_type());
    pick(
        hits,
        scene.flag_b(),
        last,
        hidden_room,
        |id| object_verdict(w, install, skips, aim_target_type, id),
        |id| !w.creature_dead(id), // slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) at 0, 0x0070ECDE
    )
}

/// An object the pick met (0x0070EAA0; DAOLib dev/GUI.md "The slots the pick asks"):
///
/// - none by its id (`GetObjectById`): the walk ends with it, nothing picked;
/// - passed over unless its byte +0x23C is set and its slot 0x190 answers true. A placeable's +0x23C is set by
///   0x0074D8C0 (slot 0x160, through slot 0x134, 0x0074BDC0,
///   `paragon_core::world::objects::placeables::placeable_ai_update`) when its rooms are seen, and its slot 0x190
///   (0x00750ED0) is its interactive byte +0x42C with its rooms' state +0x6E4 (0x0074BDE0, the same update) 1, in view
///   (`paragon_core::world::objects::placeables::is_pickable`). A creature's +0x23C is its own (in a room under 0.7
///   dark, DAOLib dev/EFFECTS.md), here its being drawn (the bodies), and its slot 0x190 (0x006BA810) `(+0x42C &&
///   !stealth +0x7F0) || +0x4F8`. So a placeable that is not interactive is passed over, and the ray goes on through it
///   to what is behind;
/// - a creature: core's `creature_verdict` (the one selected creature passed over outside the tactical camera and an
///   aim, a dead one with no lootable body bag, one the aim at the ground refuses; else as its slot 0x194, its
///   interactive byte, answers);
/// - a placeable: picked when slot 0x194 (0x00750F90: +0x42C and not +0x6CC) answers, else nothing at all, ground
///   included. SetPlaceableState (0x0074F9D0) sets +0x6CC when 0x00695390 answers false for the new state's animation
///   and clears it when true, and the animation-done handler (0x0074D200) clears it: `Placeable::transition_playing`,
///   kept in the core and read through `paragon_core::world::objects::placeable::is_usable_now`.
fn object_verdict(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    skips: u32,
    aim_target_type: i32,
    id: u32,
) -> Verdict {
    let (Some(o), Some(standing)) = (w.get(id), w.standing(id)) else {
        return Verdict::Stop;
    };
    match o.kind {
        paragon_core::world::state::object::ObjectType::Creature => {
            creature_verdict(w, id, skips, aim_target_type, || {
                // CALL 0x006ab100 at 0x0070eca1
                crate::scripting::install_data::lootable_body_bag(w, install, id).is_some()
            })
        }
        paragon_core::world::state::object::ObjectType::Placeable => {
            // Slot 0x190 (`IsPickable` 0x00750ED0).
            if w.model_state(id).is_some_and(|m| m.shown_in_room)
                && paragon_core::world::objects::placeables::is_pickable(w.placeable(id), standing)
            {
                // Slot 0x194 (`IsUsableNow` 0x00750F90) after slot 0x190: with the transition byte (+0x6CC) set it
                // answers false and the walk ends with nothing picked.
                let usable = paragon_core::world::objects::placeable::is_usable_now(w.placeable(id), standing); // 0x00750F90, called at 0x0070ED90
                if usable { Verdict::Take } else { Verdict::Stop }
            } else {
                Verdict::Skip
            }
        }
        _ => Verdict::Stop,
    }
}

/// What the core's action rules ask of the app (`paragon_core::gui::explore_actions::ActionHost`): the install's game
/// data, and which creatures have a conversation (the dialogue marks).
pub struct ClickHost<'a> {
    data: crate::scripting::install_data::InstallData<'a>,
    talkers: std::borrow::Cow<'a, [u32]>,
}

impl<'a> ClickHost<'a> {
    pub fn new(install: &'a paragon_assets::Index, talkers: Vec<u32>) -> Self {
        Self {
            data: crate::scripting::install_data::InstallData::new(install, None),
            talkers: talkers.into(),
        }
    }
}

impl paragon_core::gui::explore_actions::ActionHost for ClickHost<'_> {
    fn data(&self) -> Option<&dyn paragon_core::world::game::Data> {
        Some(&self.data)
    }

    fn has_conversation(&self, creature: u32) -> bool {
        self.talkers.contains(&creature)
    }
}

/// The act button's release on an object (`PerformPrimaryActionOnTargetUnderCursor` 0x007132B0 → 0x00712830), the
/// core's rules (core `gui/explore_actions.rs`): the kind the object offers, carried out by the selected members, the
/// orders' events run at once on the scripts ([`crate::scripting::with_world_functions`]).
pub(crate) fn act_on(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    talkers: Vec<u32>,
) {
    let host = ClickHost::new(install, talkers);
    let kind = paragon_core::gui::explore_actions::get_primary_action_kind(world, &host, target);
    info!(
        "primary action {kind} on {}",
        world.get(target).map_or("?", |o| o.tag.as_str())
    );
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        paragon_core::gui::explore_actions::perform_action_on_target(f, target, kind, false);
    });
}

/// The primary click's kind for a creature (0x0070CAD0, ID 16224): the core's [`paragon_core::primary_kind`], with
/// `has_dialog` the target's conversation.
pub fn creature_kind(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    target: u32,
    has_dialog: bool,
) -> i32 {
    let talker = [target];
    let host = ClickHost {
        data: crate::scripting::install_data::InstallData::new(install, None),
        talkers: std::borrow::Cow::Borrowed(if has_dialog { &talker } else { &[] }),
    };
    paragon_core::gui::explore_actions::get_primary_action_kind(w, &host, target)
}

/// The select button's drag box (DAOLib dev/PARTY.md "Box selection", "In detail"; b6602c8, read statically): a drag
/// begins once the pointer has moved 4 pixels across from the press (x only, no time test, in the close view as in the
/// tactical); while it lasts the living members of the active party (+0x234, in its order; no controllable test) whose
/// origin (+0x120), projected by the camera, is in the half-open rectangle are taken, one behind the camera never, and
/// with Shift those already selected are kept, even off the screen. At the release a list that is not empty replaces
/// the selection and control goes to its first member in the party's order; an empty one keeps the selection (a box
/// never deselects). Under 4 pixels it is a click (hud.rs `pick`). The outline is GraphicsStructures::SelectionBox, an
/// opaque gold (0xFF, 0xCC, 0x00) screen-space rectangle (the GUI system keeps it at +0xDC, made by its constructor
/// 0x00524240 with the arguments 255, 204, 0, 255 and given out by `GUISystem::GetSelectionBox` 0x00524650). The rule
/// is the core's `DragSelect::update_drag_select` (`UpdateDragSelect` 0x00712450). Inferred (#169): the colour's
/// channel order. The gate at slot 0x40 of the camera controller ([[app+0x114]+0x60], 0x0071248A) is not ported: the
/// explore controller's answers true, and `drag_box` runs in the explore and combat modes alone.
#[derive(Resource, Default)]
pub struct DragBox {
    /// The box select's state, its points in the window's pixels as `AxisPair(CursorPosition)` gives them.
    select: paragon_core::gui::explore_drag_select::DragSelect,
    /// The interface took the press this hold began with, so the game's input never saw it: the hold is not a drag's
    /// until the button is up (the exe's GUI input context keeps the press from the explore mode's `IsDown`, #253).
    interface_hold: bool,
    projected: bevy::platform::collections::HashMap<u32, [i32; 2]>,
}

impl DragBox {
    /// The members inside the box while the drag lasts (the list 0x00712450 keeps at 0x00C36018 and marks with each
    /// creature's +0x430 through 0x0070C900, for the glow: glow.rs).
    pub fn inside(&self) -> &[u32] {
        self.select.inside()
    }

    /// A box being dragged (the dragging flag 0x00C35E75): the input's `DragSelectMode` (contexts.rs).
    pub fn dragging(&self) -> bool {
        self.select.dragging()
    }
}

#[derive(Component)]
pub(crate) struct DragOutline;

/// The drag box's outline colour, red, green, blue: the arguments `GUISystem::GUISystem` 0x00524240 gives
/// `SelectionBox::SelectionBox` 0x005551B0 (0xFF at 0x005243D8, 0xCC at 0x005243D3, 0 at 0x005243D2; the alpha 0xFF at
/// 0x005243CD, opaque).
pub const SELECTION_BOX_COLOUR: [u8; 3] = [0xFF, 0xCC, 0x00];

fn spawn_drag_outline(mut commands: Commands) {
    let [red, green, blue] = SELECTION_BOX_COLOUR;
    commands.spawn((
        DragOutline,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb_u8(red, green, blue)),
        Visibility::Hidden,
    ));
}

/// What the drag box reads of the app: the buttons and inputs, the camera, and the drawn objects' places.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct DragFrame<'w, 's> {
    buttons: Res<'w, MouseButtons>,
    inputs: Res<'w, crate::input::Inputs>,
    gui: Res<'w, crate::ui::hud::GuiTaken>,
    pointer: Pointer<'w, 's>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Query<'w, 's, (&'static Draws, &'static GlobalTransform)>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

/// The drag box's outline on the screen.
pub(crate) type DragOutlines<'w, 's> =
    Query<'w, 's, (Entity, &'static mut Node, &'static mut Visibility), With<DragOutline>>;

/// The box's input and projections. Core owns the drag state and applies its selection on release.
pub(crate) fn drag_box(
    frame: Option<DragFrame>,
    state: Option<Res<paragon_core::world::WorldState>>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    input: Option<Res<paragon_core::input::InputState>>,
    mut drag: Option<ResMut<DragBox>>,
    mut outlines: DragOutlines,
    mut commands: Commands,
) {
    use paragon_core::input::tables::NumberedInput;

    let (Some(_), Some(mode), Some(input), Some(drag)) = (state, mode, input, &mut drag) else {
        return;
    };
    // The mode's leave hides the box (0x0071160B). Only explore and combat can start one.
    if !mode.mode().is_explore_or_combat() {
        if drag.select.has_start() {
            drag.select = Default::default();
            drag.interface_hold = false;
            drag.projected.clear();
            if let Ok((_, _, mut shown)) = outlines.single_mut() {
                *shown = Visibility::Hidden;
            }
        }
        return;
    }
    let Some(f) = frame else {
        return;
    };
    // The numbered cursor axes keep reporting in whole physical pixels while the drag is outside the window.
    let (x, y) = f.inputs.axis_pair(NumberedInput::CursorPosition);
    let cursor = [x, y];
    let inclusive = f.inputs.is_down(NumberedInput::InclusiveDragSelect);
    let down = inclusive || f.inputs.is_down(NumberedInput::DragSelect);
    if !down {
        drag.interface_hold = false;
    } else if f.gui.took_press(f.buttons.select) {
        drag.interface_hold = true;
    }
    // A hold taken by the interface never becomes the game's drag. Aiming only prevents a new start.
    let held =
        down && !drag.interface_hold && (drag.select.has_start() || (!f.gui.0 && !input.aim.is_in_targeting_mode()));
    if !held && !drag.select.has_start() && !drag.select.dragging() {
        if let Ok((_, _, mut shown)) = outlines.single_mut() {
            *shown = Visibility::Hidden;
        }
        return;
    }

    drag.projected.clear();
    if held
        && drag.select.dragging()
        && let Some((camera, eye)) = f.cameras.iter().find(|(c, _)| c.is_active)
    {
        drag.projected.extend(f.creatures.iter().filter_map(|(drawn, _)| {
            let id = drawn.id_in(&f.ids)?;
            let (_, place) = f.creatures.get(f.objects.entity(id)?).ok()?;
            let point = camera.world_to_viewport(eye, place.translation()).ok()?;
            Some((id, f.pointer.pixel(point).as_ivec2().to_array()))
        }));
    }
    let outline = outlines.single().ok().map(|(entity, _, _)| entity);
    let scale = f.pointer.window.single().map_or(1.0, Window::scale_factor);
    commands.queue(move |world: &mut World| {
        let corners = world.resource_scope(|world, mut drag: Mut<DragBox>| {
            let DragBox { select, projected, .. } = &mut *drag;
            select.update_drag_select(rules::rules_mut(world), held, cursor, inclusive, |id| {
                projected.get(&id).copied()
            })
        });
        let Some(outline) = outline else {
            return;
        };
        if let Some(([lx, ly], [hx, hy])) = corners {
            let low = Vec2::new(lx as f32, ly as f32) / scale;
            let high = Vec2::new(hx as f32, hy as f32) / scale;
            if let Some(mut node) = world.get_mut::<Node>(outline) {
                node.left = Val::Px(low.x);
                node.top = Val::Px(low.y);
                node.width = Val::Px(high.x - low.x);
                node.height = Val::Px(high.y - low.y);
            }
        }
        if let Some(mut visibility) = world.get_mut::<Visibility>(outline) {
            *visibility = if corners.is_some() {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
    });
}

/// PhysX surface-entry distance into a posed capsule, including its hemispherical caps (#306, #309).
/// Uses the same surface distances as the static scene, so merging hits preserves depth order.
pub(crate) fn body_hit(ray: Ray3d, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    paragon_assets::Geometry::Capsule {
        a: a.to_array(),
        b: b.to_array(),
        radius,
    }
    .raycast(ray.origin.to_array(), ray.direction.to_array(), f32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// `GUISystem::GUISystem` 0x00524240 makes the selection box with 0xFF, 0xCC, 0, 0xFF (0x005243CD-0x005243DF): the
    /// drag box's outline is an opaque gold, and is hidden until a drag.
    #[test]
    fn gui_system_0x00524240_makes_the_selection_box_opaque_gold() {
        use bevy::ecs::system::RunSystemOnce;
        assert_eq!(SELECTION_BOX_COLOUR, [255, 204, 0]);
        let mut world = bevy::ecs::world::World::new();
        world.run_system_once(spawn_drag_outline).unwrap();
        let mut outlines = world.query_filtered::<(&BorderColor, &Visibility), With<DragOutline>>();
        let (border, visibility) = outlines.single(&world).unwrap();
        assert_eq!(border.top, Color::srgba_u8(255, 204, 0, 255));
        assert_eq!(border.left, Color::srgba_u8(255, 204, 0, 255));
        assert_eq!(*visibility, Visibility::Hidden);
    }

    #[test]
    fn a_ray_meets_a_body_and_misses_beside_it() {
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let (a, b) = (Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, 1.4, 0.0));
        assert!(body_hit(ray(0.0), a, b, 0.4).is_some_and(|t| (t - 9.6).abs() < 1e-3));
        assert!(body_hit(ray(0.3), a, b, 0.4).is_some());
        assert!(body_hit(ray(0.5), a, b, 0.4).is_none());
        // Above the head.
        let over = Ray3d::new(Vec3::new(0.0, 2.5, 10.0), Dir3::NEG_Z);
        assert!(body_hit(over, a, b, 0.4).is_none());
    }

    /// #309: parallel rays hit the cap, and ground between entry and spine must not hide a creature.
    #[test]
    fn a_capsule_is_picked_at_its_surface_including_along_its_axis() {
        let (a, b) = (Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, 1.4, 0.0));
        let above = Ray3d::new(Vec3::new(0.0, 5.0, 0.0), Dir3::NEG_Y);
        assert!(body_hit(above, a, b, 0.4).is_some_and(|t| (t - 3.2).abs() < 1e-3));
        let sideways = Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z);
        let entry = body_hit(sideways, a, b, 0.4).unwrap();
        assert!(
            entry < 9.8,
            "surface {entry} precedes ground at 9.8, even though spine is at 10"
        );
    }

    use paragon_core::world::World;
    use paragon_core::world::state::object::ObjectType;

    /// A 10 by 10 grid with one blocked cell (kind 9), a free spot, the blocked cell's spot, and a mover's probe of
    /// half 0.35.
    fn can_move_to_fixture() -> (
        paragon_core::ai::pathfinding::grid::WalkGrid,
        [f32; 3],
        [f32; 3],
        paragon_core::world::placement::SafeProbe,
    ) {
        let mut bytes = vec![0u8; 100];
        bytes[5 * 10 + 5] = 9;
        let grid = crate::movement::walkgrid::tests::test_grid(bytes, 10);
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.35,
            ..Default::default()
        };
        (grid, [1.25, 1.25, 0.0], [2.75, 2.75, 0.0], probe)
    }

    /// `GameModeExplore::CanMoveTo` 0x0070C840, row by row.
    #[test]
    fn can_move_to_0x0070c840_takes_a_safe_spot_with_its_byte_and_a_mover() {
        let (grid, free, blocked, probe) = can_move_to_fixture();
        let rows = [
            // 0x0070C859 -> 0x0070C8ED: a ground record with its walkable byte (+0x18) clear is refused, though the
            // spot is free.
            (false, true, free, false),
            // 0x0070C89F -> 0x0070C8ED: with no controlled creature the ground is refused, though the byte is set and
            // the spot free.
            (true, false, free, false),
            // 0x0070C8D5, 0x0070C8E3: IsLocationSafe answering 0 refuses: a spot on a blocked cell fails IsFree though
            // the record's byte is set and the mover exists.
            (true, true, blocked, false),
            // 0x0070C8E6: the byte set, a mover, and a free spot with a clear ray answer 1.
            (true, true, free, true),
        ];
        for (byte, mover, at, expected) in rows {
            assert_eq!(
                can_move_to(byte, mover, at, &probe, Some(&grid)),
                expected,
                "{byte} {mover} {at:?}"
            );
        }
    }

    /// PUSH 0 at 0x0070C8CB: IsLocationSafe is asked with creatureCheck 0. The controlled creature's probe carries no
    /// creature discs though another creature stands at the spot, and so the spot is taken; a disc there, which
    /// creatureCheck 1 would test (0x0073D780), would refuse it.
    #[test]
    fn can_move_to_0x0070c840_asks_is_location_safe_without_the_creature_check() {
        let (grid, free, _, probe) = can_move_to_fixture();
        let (mut w, hero, area) = with_hero();
        let other = w.add(
            ObjectType::Creature,
            "other",
            "other",
            area,
            Vec3::from_array(free).core(),
        );
        w.activity_mut(other).unwrap().active = true;
        assert!(
            paragon_core::world::placement::safe_probe(&w, &paragon_core::game::NoTables, hero, false)
                .discs
                .is_empty()
        );
        assert!(can_move_to(true, true, free, &probe, Some(&grid)));
        let with_disc = paragon_core::world::placement::SafeProbe {
            discs: vec![paragon_core::world::placement::Disc {
                id: other,
                centre: paragon_core::math::Vec2::new(free[0], free[1]),
                radius: 0.5,
            }],
            ..probe
        };
        assert!(!can_move_to(true, true, free, &with_disc, Some(&grid)));
    }

    fn with_hero() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        paragon_core::game::party::selection::restore_selected(
            &mut w,
            hero,
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        let area = w.place(hero).map_or(0, |o| o.area);
        (w, hero, area)
    }

    /// What a drawing of the object of id `id` holds: the object's entity in `w`.
    fn drawing(w: &World, id: u32) -> Draws {
        Draws(
            w.ecs()
                .resource::<paragon_core::world::state::object_table::Objects>()
                .entity(id)
                .expect("the object's entity"),
        )
    }

    /// Fixture: the entity index of a creature the camera is fading.
    const FADED_CREATURE: u32 = 99;

    /// #253: the pick's creature shapes are the capsules of the active, drawn creatures: a ray passing 0.7 m beside a
    /// follower meets nobody, one through it meets it, a hidden one (its +0x23C clear, 0x0070EC01) never.
    #[test]
    fn a_ray_beside_a_follower_or_through_a_hidden_or_faded_one_meets_nobody() {
        let (mut w, _, area) = with_hero();
        let friend = w.add(
            ObjectType::Creature,
            "friend",
            "friend",
            area,
            Vec3::new(2.0, 0.0, 0.0).core(),
        );
        let (object, place) = (drawing(&w, friend), GlobalTransform::from(Transform::IDENTITY));
        let size = |_: &paragon_core::world::state::object::Object,
                    _: &paragon_core::world::state::object::model_state::ModelState| (0.4, 1.8);
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let faded = Entity::from_raw_u32(FADED_CREATURE).unwrap();
        let pick = |ray: Ray3d, visible: Visibility| {
            creature_bodies(
                &w,
                size,
                |_| Vec::new(),
                |e| e == faded,
                ray,
                std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
            )
            .next()
            .map(|(id, _, _)| id)
        };
        assert_eq!(pick(ray(0.0), Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.7), Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), Visibility::Hidden), None);
        // A creature the camera rig is fading is passed over (`IsFadedObject`, 0x0070EBF4).
        let (inherited, none) = (Visibility::Inherited, |_: Entity| Vec::new());
        let mut faded_one = creature_bodies(
            &w,
            size,
            none,
            |e| e == faded,
            ray(0.0),
            std::iter::once((faded, &object, &place, &inherited)),
        );
        assert!(faded_one.next().is_none());
    }

    /// 0x0070EC41: the one selected creature is passed over by the pick's verdict, not left out of the ray's hits: its
    /// shapes are met like any other's (with the tactical camera or an aim it is picked).
    #[test]
    fn pick_under_cursor_0x0070eaa0_the_selected_creatures_shapes_are_met() {
        let (w, hero, _) = with_hero();
        let (object, place, visible) = (
            drawing(&w, hero),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let met = creature_bodies(
            &w,
            |_, _| (0.4, 1.8),
            |_| Vec::new(),
            |_| false,
            Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z),
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
        assert_eq!(met.map(|(id, _, _)| id).collect::<Vec<_>>(), vec![hero]);
    }

    /// #253: the interface's press is the interface's release too, per button.
    #[test]
    fn the_interface_takes_the_press_it_took() {
        let mut gui = crate::ui::hud::GuiTaken::default();
        assert!(!gui.took_press(MouseButton::Left));
        gui.1[0] = true;
        assert!(gui.took_press(MouseButton::Left));
        assert!(!gui.took_press(MouseButton::Right));
    }

    /// #289: a living creature's selection capsule tops at z + H + 0.4 PS (2 PS <= H) or z + H + 0.2 PS (2 PS > H):
    /// 1.89 for a human (PS 0.35, H 1.75), 2.34 for a stone golem (PS 0.85, H 2.0).
    #[test]
    fn the_selection_capsule_reaches_the_games_top() {
        let top = |ps: f32, h: f32| {
            let (_, b, r) = selection_capsule(Vec3::ZERO, ps, h);
            b.y + r
        };
        assert!((top(0.35, 1.75) - 1.89).abs() < 1e-4);
        assert!((top(0.85, 2.0) - 2.34).abs() < 1e-4);
    }

    /// `CCCreature::CreateCoarseSelectionActor` (0x006A1730): MakeCapsuleBody's first float is the appearance's
    /// PerSpace (+0x60, 0x006A1803): the capsule's radius is PerSpace, whatever the height. Its second float is
    /// GetHeight(0), the appearance's Height (+0x64, 0x006A1A6B): the cylinder between the hemispheres' centres is
    /// Height long, upright.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_the_radius_is_per_space_and_the_cylinder_the_height() {
        for (ps, h) in [(0.35, 1.75), (0.85, 2.0), (0.5, 0.5)] {
            let (a, b, r) = selection_capsule(Vec3::ZERO, ps, h);
            assert_eq!(r, ps);
            assert!(((b - a).length() - h).abs() < 1e-5);
            assert_eq!((b - a).normalize(), Vec3::Y);
        }
    }

    /// Its groups are the selection group alone (0x20000, slot +0x60 at 0x006A1978): in the cursor's mask, and not the
    /// Creatures group 0x2 the bodies are in.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_its_group_is_the_selection_group() {
        use paragon_core::input::pick::SELECTION;
        assert_eq!(SELECTION, 0x2_0000);
        assert_ne!(crate::movement::ground::CURSOR_MASK & SELECTION, 0);
        assert_eq!(SELECTION & BODY_GROUP, 0);
    }

    /// A creature `friend` at the origin, drawn and shown, met by a ray through it at the height of 1 with the body
    /// capsules given: the friend and what met it.
    fn friend_met(bodies: Vec<(Vec3, Vec3, f32)>) -> (u32, Vec<(u32, f32, bool)>) {
        let (mut w, _, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, Vec3::ZERO.core());
        let (object, place, visible) = (
            drawing(&w, friend),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let ray = Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z);
        let met = creature_bodies(
            &w,
            |_, _| (0.4, 1.8),
            |_| bodies.clone(),
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
        (friend, met.collect())
    }

    /// It carries the creature's id (SetActorObjectId at 0x006A196B): with its group, ClassifyHit (0x00648B70) makes a
    /// hit on it that creature, and a ray meeting the capsule alone (no body shapes) meets the creature, as a selection
    /// hit.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_a_hit_on_it_is_the_creature() {
        use paragon_core::input::pick::{Met, SELECTION, classify};
        assert_eq!(classify(SELECTION, Some(7), [0.0; 3]), Met::Object(7));
        let (friend, met) = friend_met(Vec::new());
        assert_eq!(
            met.iter()
                .map(|(id, _, selection)| (*id, *selection))
                .collect::<Vec<_>>(),
            vec![(friend, true)]
        );
    }

    /// One actor a creature (the name's lookup at 0x006A17D5 makes none where one is): a ray through both the selection
    /// capsule and a body capsule meets one selection hit and, apart from it, the body's (the pick tells the two apart
    /// by the record's groups, 0x0070ECC7).
    #[test]
    fn create_coarse_selection_actor_0x006a1730_a_creature_has_one_selection_actor() {
        let body = (Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, 1.5, 0.0), 0.2);
        let (friend, met) = friend_met(vec![body, body]);
        assert_eq!(met.len(), 2);
        assert_eq!((met[0].0, met[0].2), (friend, true));
        assert_eq!((met[1].0, met[1].2), (friend, false));
        // The selection capsule (radius 0.4) is met before the body (0.2).
        assert!((met[0].1 - 9.6).abs() < 1e-3);
        assert!((met[1].1 - 9.8).abs() < 1e-3);
    }

    /// Once made it is posed by UpdateCoarseSelectionActor (0x006A6FF0 at 0x006A19C3), not left where MakeCapsuleBody
    /// put it: it stands over the creature's feet wherever they are, its bottom 1.8 PS below them for 2 PS > H.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_it_is_posed_over_the_feet() {
        let feet = Vec3::new(3.0, 2.0, -4.0);
        let (ps, h) = (0.5, 0.8);
        let (a, b, r) = selection_capsule(feet, ps, h);
        assert_eq!((a.x, a.z), (feet.x, feet.z));
        assert_eq!((b.x, b.z), (feet.x, feet.z));
        assert!(((a.y - r) - (feet.y - 1.8 * ps)).abs() < 1e-5);
    }
}
