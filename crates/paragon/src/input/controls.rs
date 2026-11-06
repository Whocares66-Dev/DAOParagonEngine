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
//!   mouse's x and y motion, summed with their signs (input 11 plus input 12, as whole mickeys into its +0x18, 0x007EDEB7 and 0x007EDEDE), is more
//!   than 30 mickeys either way (`DelayCameraLookOffset`, ClientOptions +0x634 rounded by 0x008E34F0), the motion
//!   before it dropped. While it is latched the cursor is hidden and clipped to the pixel it is on (camera.rs).
//! - **The select button's** release selects the party member under the cursor (`SelectPartyMemberUnderCursorMessage`,
//!   Shift adding, 0x006E63C3) and marks a hostile one (`SelectHostileUnderCursor` 0x00712DE0; hud.rs `pick`); on bare
//!   ground it does nothing.
//!
//! Inferred (#169): a release after the orbit latched does not act (the move is disarmed: 0x00710120 clears the
//! pre-move byte 0x00C35E77 at 0x0071016C while the camera's state is 1, the input context `CursorLookMode`, read by
//! paragon-agent-2's helper; that the context blocks the primary action is not read); a creature met by a capsule in
//! place of its own shapes and selection volume (`object_verdict` and `pick` list the pick's other inferences); Shift's
//! secondary action (a placeable's Action1) not ported; the attack order clearing what each member was doing. The
//! cursor's shapes are cursor.rs's (#338), the glow glow.rs's (#339). The double-click's centring is hud.rs's
//! `double_click`.
//!
//! - **The target under the cursor** (#256) is the engine's: the cursor's ray through the physics scene and the pick's
//!   walk over its hits (`cursor_pick`; DAOLib dev/GUI.md, "The cursor's pick"). UpdateCursor (0x0070F270) lets the
//!   attribute GUITargetedPlayer (0x00C35FF0), when neither 0 nor -1, stand for the pick's answer; it is set with the
//!   cursor over a portrait (gui.rs), where the act button's press is the interface's. The pick runs each frame
//!   (`update_cursor`, [`UnderCursor`]), as the mode's update calls it.

use crate::camera::projection::Segment;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::GameMode;

/// The mouse travel, in mickeys summed over x and y with their signs, that makes a held act button an orbit
/// (`DelayCameraLookOffset`; latched past it either way, 0x007EDF31-0x007EDF43).
const ORBIT_LATCH: f32 = 30.0;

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
/// the other way (+0x330 `InvertXAxis`, +0x340 `InvertYAxis`, 0x007EE482 and 0x007EE4A4); the zoom's
/// (+0x370, `MouseZoomSensitivity`: the wheel's step, `CameraControllerExplore::Update` 0x007714B0, and the zoom keys'
/// rate, 0x007EE1E0); the screen's edge panning the tactical view (+0x1F8, `GameOptions.ScreenEdgePanning`, 0x007EE53D).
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
/// travel passes `DelayCameraLookOffset` (0x007EDF31); with neither held the latch goes (0x007EE00E). Latched, the act
/// button turns the camera and the middle one alone pans the tactical view (camera.rs).
#[derive(Resource, Default)]
pub struct Orbit {
    held: bool,
    /// The mickeys moved since the press, x and y summed with their signs (ReadInput's +0x18).
    travel: f32,
    /// The camera takes the mouse only while this is set (camera.rs).
    pub latched: bool,
}

impl Orbit {
    /// The pre-move byte (0x00C35E77): armed by the act button's press (`PreMoveCharacterToLocationMessage`), cleared
    /// once the orbit latches (0x0071016C).
    pub fn armed(&self) -> bool {
        self.held && !self.latched
    }
}

/// The ground under a click that acted on no object, for the party's group move (walk.rs `click_route`).
#[derive(Resource, Default)]
pub struct GroundClick(pub Option<Clicked>);

/// Where a click on the ground goes.
#[derive(Clone, Copy)]
pub enum Clicked {
    /// The point the cursor's pick met, in the game's axes: `UpdateCursor` (0x0070F270) keeps the pick's ground record
    /// (explore +0xD0) and the move goes to it (`MoveCharacterToLocationMessage` 0x0070C9A0 → `MoveTo` 0x0070BE80;
    /// DAOLib dev/GUI.md).
    At(Vec3),
    /// The cursor, in a level with no collision scene: the walk grid's ground under it stands in.
    Cursor(Vec2),
}

/// What is under the cursor this frame (`GameModeExplore::UpdateCursor` 0x0070F270, ID 16280, each frame from the mode's
/// update 0x00712F90 at 0x0071306A): the cursor object (explore +0xCC), else the ground met (+0xD0) and whether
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
    /// A level with no collision scene: the cursor itself, the walk grid's ground under it standing in; whether the ray
    /// meets the grid.
    Cursor {
        at: Vec2,
        walkable: bool,
    },
}

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MouseButtons>()
            .init_resource::<MouseOptions>()
            .init_resource::<Orbit>()
            .init_resource::<GroundClick>()
            .init_resource::<DragBox>()
            .init_resource::<UnderCursor>()
            .add_systems(Startup, spawn_drag_outline)
            .add_systems(
                PreUpdate,
                (update_cursor.before(act_button), act_button, drag_box).after(bevy::input::InputSystems),
            );
    }
}

/// The pick each frame (`UpdateCursor` 0x0070F270; [`UnderCursor`]): the controlled creature never picked.
#[allow(clippy::too_many_arguments)]
pub fn update_cursor(
    pointer: Pointer,
    over: Res<crate::ui::hud::PointerOverGui>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures,
    usable: Query<(Entity, &ScriptObject), With<crate::world::interact::Usable>>,
    // A placeable's mesh entities and their boxes (the stand-in where the level has no collision scene).
    meshes: (
        Query<&Children>,
        Query<(&bevy::camera::primitives::Aabb, &GlobalTransform)>,
    ),
    install: Res<crate::world::level::Install>,
    scene: PickScene,
    world: Res<ScriptWorld>,
    mut under: ResMut<UnderCursor>,
) {
    let w = &world.0;
    let found = 'pick: {
        if let Some(id) = over.targeted_player.filter(|id| w.get(*id).is_some()) {
            break 'pick UnderCursor::Object(id);
        }
        // The pick answers nothing with the pointer over the interface (MouseOverInterface, 0x0070EAAC).
        if over.over {
            break 'pick UnderCursor::Nothing;
        }
        let (Some(cursor), Some((camera, eye))) = (pointer.position(), cameras.iter().find(|(c, _)| c.is_active))
        else {
            break 'pick UnderCursor::Nothing;
        };
        let Some(cast) = crate::camera::projection::cursor_segment(camera, eye, cursor, scene.aspect.0) else {
            break 'pick UnderCursor::Nothing;
        };
        let Some(ray) = cast.ray() else {
            break 'pick UnderCursor::Nothing;
        };
        let controlled = paragon_core::controlled(w);
        if let Some(collision) = scene.ground.as_deref() {
            break 'pick match cursor_pick(w, &install.0, cast, controlled, collision, &scene, &creatures) {
                Picked::Object(target) => UnderCursor::Object(target),
                // INFERRED (#169): CanMoveTo (0x0070C840) taken as the record's walkable byte alone, not read.
                Picked::Ground { walkable, at } => UnderCursor::Ground {
                    at: Vec3::from(at),
                    walkable,
                },
                Picked::Nothing => UnderCursor::Nothing,
            };
        }
        // A level with no collision scene (eight of them, ground.rs): the creature's body met before the walk grid's
        // ground, then the nearest of a placeable's meshes' boxes the ray goes into (each mesh's Aabb in its own frame),
        // not beyond the ground. INFERRED (#169): the engine's ray meets the shapes (0x0070EAA0), which such a level has
        // none of; the boxes stand in.
        let ground_at = scene.ground_at(ray);
        if let Some(target) = creature_under_ray(w, &install.0, cast, controlled, &scene, &creatures) {
            break 'pick UnderCursor::Object(target);
        }
        let (children, boxes) = &meshes;
        let placeable = usable
            .iter()
            // An inactive object is not picked, as an inactive creature is not: SetObjectActive's slot +0x140
            // (0x0069A950) hides a deactivated object's model (0x00695C20(0): its shown flag +0x18C and fade).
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
            break 'pick UnderCursor::Object(target);
        }
        UnderCursor::Cursor {
            at: cursor,
            walkable: ground_at.is_some(),
        }
    };
    if *under != found {
        *under = found;
    }
}

/// The act button: its press arms, its travel latches the orbit, its release acts on what is under the cursor
/// ([`UnderCursor`], this frame's pick).
#[allow(clippy::too_many_arguments)]
fn act_button(
    buttons: Res<MouseButtons>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    gui: Res<crate::ui::hud::GuiTaken>,
    mut orbit: ResMut<Orbit>,
    mut ground: ResMut<GroundClick>,
    under: Res<UnderCursor>,
    dialogs: Query<&ScriptObject, With<crate::conversation::dialogue::Dialog>>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    (mut aiming, sounds, camera): (
        ResMut<crate::input::aim::AbilityTargeting>,
        Res<crate::audio::gamesound::InterfaceSounds>,
        Option<Res<crate::camera::GameCamera>>,
    ),
) {
    ground.0 = None;
    if mouse.just_pressed(buttons.act) {
        orbit.held = true;
    }
    // The camera's buttons (CameraControlMode 14, CameraPanMode 16, LookAndRunForward 6) are allowed by the explore and
    // combat modes' groups alone (input/tables.rs): in a conversation or over a screen they latch nothing.
    let camera_mode = world.0.interface.game_mode.is_explore_or_combat();
    let look = camera_mode && mouse.pressed(buttons.act);
    let pan = camera_mode && mouse.pressed(MouseButton::Middle);
    let both = camera_mode && mouse.pressed(MouseButton::Left) && mouse.pressed(MouseButton::Right);
    let was_latched = orbit.latched;
    if !look && !pan {
        orbit.latched = false;
        orbit.travel = 0.0;
    } else if !orbit.latched {
        if pan || both {
            orbit.latched = true;
        } else {
            // In the tactical view the mouse's y adds nothing (ReadInput asks `IsTacticalView` 0x0076EF10 at 0x007EDEBF).
            let tactical = camera.as_ref().is_some_and(|c| c.tactical());
            let y = if tactical { 0.0 } else { motion.delta.y.round() };
            orbit.travel += motion.delta.x.round() + y;
            orbit.latched = orbit.travel.abs() > ORBIT_LATCH;
        }
        if orbit.latched {
            orbit.travel = 0.0;
        }
    }
    if !mouse.just_released(buttons.act) {
        if !mouse.pressed(buttons.act) {
            orbit.held = false;
        }
        return;
    }
    let acts = orbit.held && !was_latched && !orbit.latched && !gui.0 && !gui.took_press(buttons.act);
    orbit.held = false;
    // While an ability is aimed, the targeting contexts bind the act button's release to the cancel (0x006E68BD), over
    // the interface too; the camera's look (`CursorLookMode`) is a context of its own, chosen first (0x00710120), so a
    // release that ends a look does not cancel.
    if aiming.aiming() {
        if !was_latched {
            crate::input::aim::cancel(&mut aiming, &sounds);
        }
        return;
    }
    if !acts {
        return;
    }
    let w = &world.0;
    let controlled = paragon_core::controlled(w);
    if w.get(controlled).is_none() || w.creature_dead(controlled) {
        return;
    }
    match *under {
        UnderCursor::Object(target) => {
            let dialog = dialogs.iter().any(|o| o.0 == target);
            act_on(&mut world, &install.0, target, controlled, dialog);
        }
        UnderCursor::Ground { walkable: true, at } => ground.0 = Some(Clicked::At(at)),
        // UpdateCursor (0x0070F270) has `GameModeExplore::CanMoveTo` (0x0070C840) judge the ground; a click on
        // unwalkable ground leaves the destination where it was (DAOLib dev/LIBRARY.md).
        UnderCursor::Ground { walkable: false, .. } => info!("the ground under the cursor is not walkable"),
        UnderCursor::Cursor { at, .. } => ground.0 = Some(Clicked::Cursor(at)),
        UnderCursor::Nothing => {}
    }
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

#[cfg(feature = "remote")]
#[allow(clippy::type_complexity)]
fn pick_system(
    In(from): In<PickFrom>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures,
    install: Res<crate::world::level::Install>,
    scene: PickScene,
    world: Res<ScriptWorld>,
) -> Result<(&'static str, Option<u32>, bool, Vec<String>), String> {
    let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active).ok_or("no camera")?;
    let cast = match from {
        PickFrom::Cursor(cursor) => crate::camera::projection::cursor_segment(camera, eye, cursor, scene.aspect.0)
            .ok_or("the cursor is off the camera's viewport")?,
        // A ray from the eye: the cast goes from the near plane to the far one along it.
        PickFrom::Ray(ray) => Segment {
            from: ray.origin + *ray.direction * crate::camera::projection::AREA_NEAR,
            to: ray.origin + *ray.direction * crate::camera::projection::AREA_FAR,
        },
    };
    let w = &world.0;
    let collision = scene.ground.as_deref().ok_or("the level has no collision scene")?;
    let mut trace = Vec::new();
    let picked = cursor_pick_traced(
        w,
        &install.0,
        cast,
        paragon_core::controlled(w),
        collision,
        &scene,
        &creatures,
        Some(&mut trace),
    );
    Ok(match picked {
        Picked::Object(id) => ("object", Some(id), true, trace),
        Picked::Ground { walkable, .. } => ("ground", None, walkable, trace),
        Picked::Nothing => ("nothing", None, false, trace),
    })
}

/// What the cursor's pick needs of the world beside the script objects: the walk grid (a level with no collision scene),
/// the collision scene, the rooms' seen states, and the explore camera and the area's cutoff (the pick's flag B).
#[derive(bevy::ecs::system::SystemParam)]
pub struct PickScene<'w, 's> {
    grid: Option<Res<'w, crate::movement::walk::Grid>>,
    ground: Option<Res<'w, crate::movement::ground::Ground>>,
    rooms: Res<'w, crate::world::rooms::RoomVisibility>,
    cutoff: Option<Res<'w, crate::camera::cutoff::Cutoff>>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    pub(crate) aspect: Res<'w, crate::camera::projection::PixelAspect>,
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
    remote: Option<Res<'w, crate::ui::gui::GuiInput>>,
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
}

/// The creatures the pick looks at: entity, script object, place, visibility.
pub type Creatures<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ScriptObject,
        &'static GlobalTransform,
        &'static Visibility,
    ),
>;

impl PickScene<'_, '_> {
    /// A creature's body capsules in the world's space (creature/body_shapes.rs `BodyShapes`), none until its figure has them.
    fn body_capsules(&self, creature: Entity) -> Vec<(Vec3, Vec3, f32)> {
        self.figures
            .get(creature)
            .ok()
            .and_then(|f| self.shapes.get(f.entity()).ok())
            .map_or_else(Vec::new, |s| s.capsules(&self.globals))
    }

    /// How far along the ray it meets the walk grid's ground.
    fn ground_at(&self, ray: Ray3d) -> Option<f32> {
        self.grid
            .as_ref()
            .and_then(|g| crate::movement::walk::ground_along(&g.0, ray))
            .map(|(_, t)| t)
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
}

/// The creature the cursor's ray picks: the engine's pick (`cursor_pick`) when it answers a creature, but `except` (the
/// controlled creature) never. Shared by the right button's action and the left button's selection (hud.rs `pick`; the
/// engine has one pick for both: UpdateCursor 0x0070F270, SelectPartyMemberUnderCursorMessage 0x0070C0B0 selecting
/// explore+0xCC). In a level with no collision scene, a creature's body met before the walk grid's ground. #253.
pub fn creature_under_ray(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    cast: Segment,
    except: u32,
    scene: &PickScene,
    creatures: &Creatures,
) -> Option<u32> {
    let ray = cast.ray()?;
    let is_creature = |id: u32| w.get(id).is_some_and(|o| o.kind == paragon_core::ObjectType::Creature);
    match scene.ground.as_deref() {
        Some(ground) => match cursor_pick(w, install, cast, except, ground, scene, creatures) {
            Picked::Object(id) if is_creature(id) => Some(id),
            _ => None,
        },
        None => creature_hit(
            w,
            |c| body_size(install, c),
            |e| scene.body_capsules(e),
            ray,
            except,
            scene.ground_at(ray).filter(|t| *t <= cast.length()),
            creatures.iter(),
        ),
    }
}

/// A creature's PerSpace and Height (Height_F for a woman), the appearance's: what its selection capsule is made of.
fn body_size(install: &daolib_sys::Index, c: &paragon_core::Object) -> (f32, f32) {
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
    (radius, height)
}

/// A creature's selection capsule (`CCCreature`'s "CoarseSelectionActor", made by 0x006A1730 and re-posed by 0x006A6FF0;
/// DAOLib dev/GUI.md, "Creatures in the cursor's mask"): a kinematic capsule of radius PerSpace `ps` and cylinder
/// height Height `h`, groups 0x20000, spanning z' to z' + h + 2 ps above the feet at z, with z' = z - 1.8 ps for a
/// living creature with 2 ps > h, z - 1.6 ps for one with 2 ps <= h (0x00B004D8, 0x00B010F0); a dead one's, z - h,
/// does not count, the selection hit being for the living only. As the segment between the hemispheres' centres
/// (Bevy is Y up). INFERRED (#169): that 0x006A6FF0 runs every frame (the pose is taken as current) and that the
/// capsule's matrix is a translation alone.
fn selection_capsule(feet: Vec3, ps: f32, h: f32) -> (Vec3, Vec3, f32) {
    let bottom = feet.y - if 2.0 * ps > h { 1.8 } else { 1.6 } * ps;
    (
        Vec3::new(feet.x, bottom + ps, feet.z),
        Vec3::new(feet.x, bottom + ps + h, feet.z),
        ps,
    )
}

/// The creatures' bodies the ray meets and how far along it, but `except`'s: each creature's selection capsule (the
/// living's only, [`selection_capsule`]) and its body capsules (its model's `.phy` bone shapes under the cursor's mask
/// bit 2, for the living and the dead alike, `body`), the nearer of the two; active and drawn creatures only. Both
/// carry the creature's id.
fn creature_bodies<'a>(
    w: &paragon_core::World,
    size: impl Fn(&paragon_core::Object) -> (f32, f32),
    body: impl Fn(Entity) -> Vec<(Vec3, Vec3, f32)>,
    ray: Ray3d,
    except: u32,
    creatures: impl Iterator<Item = (Entity, &'a ScriptObject, &'a GlobalTransform, &'a Visibility)>,
) -> Vec<(u32, f32)> {
    creatures
        .filter(|(_, o, _, v)| o.0 != except && **v != Visibility::Hidden)
        .filter_map(|(entity, o, at, _)| {
            let c = w
                .get(o.0)
                .filter(|c| c.kind == paragon_core::ObjectType::Creature && c.active)?;
            let (ps, height) = size(c);
            let selection = (!w.creature_dead(o.0)).then(|| selection_capsule(at.translation(), ps, height));
            selection
                .into_iter()
                .chain(body(entity))
                .filter_map(|(a, b, r)| body_hit(ray, a, b, r))
                .min_by(f32::total_cmp)
                .map(|t| (o.0, t))
        })
        .collect()
}

/// The nearest body the ray meets before the ground (`ground_at`, the ray's distance to it).
fn creature_hit<'a>(
    w: &paragon_core::World,
    size: impl Fn(&paragon_core::Object) -> (f32, f32),
    body: impl Fn(Entity) -> Vec<(Vec3, Vec3, f32)>,
    ray: Ray3d,
    except: u32,
    ground_at: Option<f32>,
    creatures: impl Iterator<Item = (Entity, &'a ScriptObject, &'a GlobalTransform, &'a Visibility)>,
) -> Option<u32> {
    creature_bodies(w, size, body, ray, except, creatures)
        .into_iter()
        .filter(|(_, t)| ground_at.is_none_or(|g| *t <= g))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(o, _)| o)
}

/// The engine's pick of what is under the cursor (#256): `GameModeExplore::CastCursorRay` (0x0070B590) casts the ray
/// through the physics scene (ground.rs `cursor_hits`: `World::Raycast` 0x006497A0, mask 0x2607 and the selection
/// group, nearest the camera first by `World::CompareHitsByCameraDistance` 0x0070B1A0), the creatures' bodies merged in
/// by distance, and the pick (0x0070EAA0) walks them ([`pick`]). What is drawn plays no part: an invisible area exit
/// (a `.phy` and no mesh) is met, and a ray between an open gate's wings meets the ground behind.
#[allow(clippy::too_many_arguments)]
fn cursor_pick(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    cast: Segment,
    controlled: u32,
    collision: &crate::movement::ground::Ground,
    scene: &PickScene,
    creatures: &Creatures,
) -> Picked {
    cursor_pick_traced(w, install, cast, controlled, collision, scene, creatures, None)
}

/// [`cursor_pick`], each hit it walks (distance, kind, groups, owner) also written to `trace` when given: the remote
/// control's `paragon/pick` shows them, for comparing a pick with the game's.
#[allow(clippy::too_many_arguments)]
fn cursor_pick_traced(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    cast: Segment,
    controlled: u32,
    collision: &crate::movement::ground::Ground,
    scene: &PickScene,
    creatures: &Creatures,
    trace: Option<&mut Vec<String>>,
) -> Picked {
    let game = |v: Vec3| [v.x, -v.z, v.y];
    // The cast is a segment from the camera's near point to its far one (CastCursorRay's slot 0x44 unprojects the pixel to
    // both, `UnprojectScreenPoint` 0x00A262D0): nothing nearer the camera than its near plane or beyond the far one is met.
    let Some(ray) = cast.ray() else {
        return Picked::Nothing;
    };
    let reach = cast.length();
    let mut raw = collision.cursor_hits(game(ray.origin), game(*ray.direction));
    raw.retain(|(h, _)| h.distance <= reach);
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
        for (entity, o, at, v) in creatures.iter() {
            let Some(c) = w
                .get(o.0)
                .filter(|c| c.kind == paragon_core::ObjectType::Creature && c.active)
            else {
                continue;
            };
            let (ps, height) = body_size(install, c);
            let selection =
                (!w.creature_dead(o.0)).then(|| ("selection", selection_capsule(at.translation(), ps, height)));
            let bodies = scene.body_capsules(entity).into_iter().map(|b| ("bone", b));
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
    let mut hits: Vec<(f32, Met)> = raw
        .into_iter()
        .map(|(h, owner)| (h.distance, classify(h.bits0, owner, h.point)))
        .collect();
    hits.extend(
        creature_bodies(
            w,
            |c| body_size(install, c),
            |e| scene.body_capsules(e),
            ray,
            controlled,
            creatures.iter(),
        )
        .into_iter()
        .filter(|(_, t)| *t <= reach)
        .map(|(id, t)| (t, Met::Object(id))),
    );
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    // `CCArea::RoomAt` (0x0067B3A0) of the ground's point: its room's seen state (+0x100) 0, never seen.
    let hidden_room = |at: [f32; 3]| {
        collision.room_at(at).and_then(|r| scene.rooms.state_of(r)) == Some(crate::world::rooms::NEVER_SEEN)
    };
    pick(&hits, scene.flag_b(), hidden_room, |id| {
        object_verdict(w, install, collision, &scene.rooms, controlled, id)
    })
}

/// One thing the cursor's ray met, as World::Raycast's classifier (0x00648B70) kinds it from the shape's groups.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Met {
    /// Kind 1: static geometry (0x20) or a trigger's group (0x8); walkable unless the shape is Nonwalkable (the record's
    /// byte +0x18, `~bit 24`, 0x006498FE).
    Ground { walkable: bool, at: [f32; 3] },
    /// Kind 2: Items, Creatures, Placeables or the selection group (0x1, 0x2, 0x4, 0x20000) on a shape with an owner.
    Object(u32),
    /// Anything else the mask meets, an object's group with no owner among them: the classifier writes no kind, and
    /// the record keeps the one already in the buffer. INFERRED (#169): taken as kind 0, neither.
    Other,
}

/// The classifier (0x00648B70): an object by its groups when the shape has an owner, else the ground, else neither.
fn classify(bits0: u32, owner: Option<u32>, at: [f32; 3]) -> Met {
    const OBJECT: u32 = 0x1 | 0x2 | 0x4 | crate::movement::ground::SELECTION;
    const GROUND: u32 = 0x20 | 0x8;
    if bits0 & OBJECT != 0 {
        owner.map_or(Met::Other, Met::Object)
    } else if bits0 & GROUND != 0 {
        Met::Ground {
            walkable: bits0 & crate::movement::ground::NONWALKABLE == 0,
            at,
        }
    } else {
        Met::Other
    }
}

/// What the pick makes of an object met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Passed over: the walk goes on to what is behind.
    Skip,
    /// Picked.
    Take,
    /// The walk ends with nothing picked, ground included.
    Stop,
}

/// What the cursor picks: the ground with the point met (game axes), or an object.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Picked {
    Ground { walkable: bool, at: [f32; 3] },
    Object(u32),
    Nothing,
}

/// The pick (0x0070EAA0, ID 16269; DAOLib dev/GUI.md "The cursor's pick") over the ray's hits, nearest first:
///
/// - **Ground** (kind 1): in a room never seen (`CCArea::RoomAt`, the room's +0x100 at 0), unwalkable ground with flag
///   B is taken and the walk goes on, anything else ends the walk with no ground taken; elsewhere the ground is taken,
///   and the walk goes on only with B and the ground unwalkable. B (`flag_b`) is false with the close camera, when any
///   ground ends the walk. The last ground taken is the answer when no object is.
/// - **Neither** (kind 0) ends the walk with that hit, which is no object and no ground: nothing.
/// - **An object** (kind 2): as [`object_verdict`] says. A creature's selection hit (0x20000), which the engine keeps
///   as a fallback that beats the ground after the walk, does not arise here: the bodies stand in (`creature_bodies`).
fn pick(
    hits: &[(f32, Met)],
    flag_b: bool,
    hidden_room: impl Fn([f32; 3]) -> bool,
    verdict: impl Fn(u32) -> Verdict,
) -> Picked {
    let mut ground = None;
    for (_, met) in hits {
        match *met {
            Met::Ground { walkable, at } => {
                let goes_on = flag_b && !walkable;
                if hidden_room(at) {
                    if !goes_on {
                        break;
                    }
                    ground = Some((walkable, at));
                } else {
                    ground = Some((walkable, at));
                    if !goes_on {
                        break;
                    }
                }
            }
            Met::Other => return Picked::Nothing,
            Met::Object(id) => match verdict(id) {
                Verdict::Skip => {}
                Verdict::Take => return Picked::Object(id),
                Verdict::Stop => return Picked::Nothing,
            },
        }
    }
    ground.map_or(Picked::Nothing, |(walkable, at)| Picked::Ground { walkable, at })
}

/// An object the pick met (0x0070EAA0; DAOLib dev/GUI.md "The slots the pick asks"):
///
/// - none by its id (`GetObjectById`): the walk ends with it, nothing picked;
/// - passed over unless its byte +0x23C is set and its slot 0x190 answers true. A placeable's +0x23C is set by
///   0x0074D8C0 (slot 0x160, through slot 0x134, 0x0074BDC0) when its rooms are seen, and its slot 0x190 (0x00750ED0)
///   is its interactive byte +0x42C with its rooms' state +0x6E4 (0x0074BDE0, the same update) 1, in view. A
///   creature's +0x23C is its own (in a room under 0.7 dark, DAOLib dev/EFFECTS.md), here its being drawn (the bodies),
///   and its slot 0x190 (0x006BA810) `(+0x42C && !stealth +0x7F0) || +0x4F8`. So a placeable that is not interactive
///   is passed over, and the ray goes on through it to what is behind;
/// - a creature: passed over when it is dead (its slot 0x1D0) with no lootable body bag
///   (`CCCreature::HasLootableBodyBag` 0x006AB100); the ability-targeting test (0x0070ABE0's bit 0x20,
///   `GameModeExplore::ValidTarget`) not ported; else picked by its body when slot 0x194 (+0x42C) answers, else
///   nothing at all. The engine passes over the one creature selected when the camera's view flag (0x0076EF50,
///   ctl+0x90 == 1) is clear, outside targeting; INFERRED (#169): here the controlled creature is always left out
///   (`creature_bodies`), and +0x4F8 is taken as clear;
/// - a placeable: picked when slot 0x194 (0x00750F90: +0x42C and not +0x6CC) answers, else nothing at all, ground
///   included. SetPlaceableState (0x0074F9D0) sets +0x6CC when 0x00695390 answers false for the new state's animation
///   and clears it when true; what it marks is not read, and it is not kept here (INFERRED, #169), so a placeable that
///   passes slot 0x190 is picked.
///
/// The rooms of a placeable (0x0074D8C0): its RoomIDs' with +0x610 clear, any in view; with +0x610 set, the room it
/// stands in. +0x610 is set at 0x0074EC9A and cleared by SetLocation (0x00750B10) when the model has a physics
/// object. INFERRED (#169): taken as clear for a placeable with RoomIDs and set for one with none, and a room Paragon
/// does not know (or a placeable over no room) taken as in view.
/// A placeable's rooms' state +0x6E4 is 1, in view (0x0074D8C0; see [`object_verdict`]): any of its RoomIDs in view,
/// or with none the room it stands in; a room Paragon does not know, or a level with no collision scene, in view.
pub fn placeable_in_view(
    w: &paragon_core::World,
    scene: Option<&crate::movement::ground::Ground>,
    rooms: &crate::world::rooms::RoomVisibility,
    id: u32,
) -> bool {
    let Some(o) = w.get(id) else { return false };
    let in_view = |room: i32| rooms.state_of(room).is_none_or(|s| s == crate::world::rooms::IN_VIEW);
    let ids = [crate::world::rooms::ROOM_1, crate::world::rooms::ROOM_2].map(|k| o.state.get(k).copied().unwrap_or(-1));
    if ids.iter().any(|r| *r != -1) {
        ids.iter().filter(|r| **r != -1).any(|r| in_view(*r))
    } else {
        scene.and_then(|s| s.room_of(w, id)).is_none_or(in_view)
    }
}

fn object_verdict(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    scene: &crate::movement::ground::Ground,
    rooms: &crate::world::rooms::RoomVisibility,
    controlled: u32,
    id: u32,
) -> Verdict {
    let Some(o) = w.get(id) else { return Verdict::Stop };
    let interactive = o.state.get("interactive").copied().unwrap_or(1) != 0;
    match o.kind {
        paragon_core::ObjectType::Creature => {
            let stealth = o.state.get("stealth").copied().unwrap_or(0) != 0;
            let passed = id == controlled
                || !interactive
                || stealth
                || (w.creature_dead(id) && crate::scripting::install_data::lootable_body_bag(w, install, id).is_none());
            if passed { Verdict::Skip } else { Verdict::Take }
        }
        paragon_core::ObjectType::Placeable => {
            if interactive && placeable_in_view(w, Some(scene), rooms, id) {
                Verdict::Take
            } else {
                Verdict::Skip
            }
        }
        _ => Verdict::Stop,
    }
}

/// The act button's release on an object (`PerformPrimaryActionOnTargetUnderCursor` 0x007132B0 → 0x00712830).
fn act_on(world: &mut ScriptWorld, install: &daolib_sys::Index, target: u32, controlled: u32, has_dialog: bool) {
    let w = &mut world.0;
    if !w
        .get(target)
        .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature)
    {
        crate::world::interact::use_object(world, install, target, controlled);
        return;
    }
    let kind = creature_kind(w, install, target, has_dialog);
    if w.creature_dead(target) {
        // A corpse's use goes to its bag in its place (GameModeExplore::PerformActionOnTarget 0x00712830, then
        // Orders::UseObject; DAOLib dev/GUI.md, "What the click does by target"). #238: the Wilds' blood vials are taken
        // this way.
        if let Some(bag) = crate::scripting::install_data::lootable_body_bag(w, install, target) {
            crate::world::interact::use_object(world, install, bag, controlled);
        }
        return;
    }
    if kind == KIND_ATTACK {
        // Orders::Attack for each selected member.
        for member in paragon_core::selection(w) {
            if w.creature_dead(member) {
                continue;
            }
            w.clear_all_commands(member);
            let mut order = paragon_core::CommandData {
                kind: paragon_core::ATTACK,
                ints: vec![0],
                objects: vec![target],
                ..paragon_core::CommandData::default()
            };
            order.set_flag(paragon_core::FLAG_PLAYER, true);
            w.add_command(member, order);
        }
        info!("attack {}", w.get(target).map_or("?", |o| o.tag.as_str()));
    } else if kind == KIND_TALK {
        talk_order(w, target);
        info!("talk to {}", w.get(target).map_or("?", |o| o.tag.as_str()));
    } else {
        info!("no action on {}", w.get(target).map_or("?", |o| o.tag.as_str()));
    }
}

/// The primary click's kinds (`GameModeExplore::GetPrimaryActionKind` 0x0070CAD0) a creature is given.
pub const KIND_TALK: i32 = 3;
pub const KIND_ATTACK: i32 = 4;
pub const KIND_USE: i32 = 8;
/// The kind -1: nothing, as 0, but the cursor shows it as invalid (0x0070CDA0).
pub const KIND_NONE: i32 = -1;

/// The primary click's kind for a creature (0x0070CAD0, ID 16224; DAOLib dev/GUI.md "What the click does by target"):
/// a corpse 8 (use) when it has a lootable body bag (`CCCreature::HasLootableBodyBag` 0x006AB100), else 0; a hostile
/// one 4 (attack, by its `IsHostile` at +0x4E8, here `hostile_to`); one it talks to 3 ([`talks`]); another member of
/// the active party in a fight -1; else 0.
pub fn creature_kind(w: &paragon_core::World, install: &daolib_sys::Index, target: u32, has_dialog: bool) -> i32 {
    let controlled = paragon_core::controlled(w);
    if w.creature_dead(target) {
        return if crate::scripting::install_data::lootable_body_bag(w, install, target).is_some() {
            KIND_USE
        } else {
            0
        };
    }
    if paragon_core::hostile_to(w, controlled, target) {
        KIND_ATTACK
    } else if talks(w, target, has_dialog) {
        KIND_TALK
    } else if target != controlled && paragon_core::members_in_order(w).contains(&target) {
        KIND_NONE
    } else {
        0
    }
}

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
fn talks(world: &paragon_core::World, object: u32, has_dialog: bool) -> bool {
    let controlled = paragon_core::controlled(world);
    if object == controlled || world.get(object).is_none() {
        return false;
    }
    if paragon_core::members_in_order(world).contains(&object) {
        return world
            .get(controlled)
            .is_some_and(|c| c.state.get("combat_state").copied().unwrap_or(0) == 0);
    }
    // 0x0070CAD0 gives no talk in combat (`GameModeController::GetGameMode() == 1`).
    has_dialog && world.interface.game_mode != GameMode::Combat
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
fn talk_order(world: &mut paragon_core::World, target: u32) {
    let Some(&speaker) = paragon_core::selection(world).first() else {
        return;
    };
    if paragon_core::hostile_to(world, speaker, target) {
        return;
    }
    let mut order = paragon_core::CommandData {
        kind: paragon_core::START_CONVERSATION,
        objects: vec![target],
        strings: vec![String::new()],
        ..paragon_core::CommandData::default()
    };
    order.set_flag(paragon_core::FLAG_PLAYER, true);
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
/// opaque gold (0xFF, 0xCC, 0x00) screen-space rectangle (the GUI system keeps it at +0xDC, made by its constructor 0x00524240
/// with the arguments 255, 204, 0, 255 and given out by `GUISystem::GetSelectionBox` 0x00524650). The list is the core's `rebuild_drag_selection`
/// (`RebuildDragSelection` 0x007121E0); the press arms the drag as `BeginDragSelect` (0x0070BDB0) does (the dragging flag
/// and the moved flag cleared, the box's corners both at the press). Inferred (#169): the colour's channel order; the gate at slot
/// 0x40 of [[app+0x114]+0x60] not ported.
#[derive(Resource, Default)]
pub struct DragBox {
    from: Option<Vec2>,
    on: bool,
    taken: Vec<u32>,
    /// A drag ended this frame: the select button's release is the box's, not a click.
    pub ended: bool,
}

impl DragBox {
    /// The members inside the box while the drag lasts (the list 0x00712450 keeps at 0x00C36018 and marks with each
    /// creature's +0x430 through 0x0070C900, for the glow: glow.rs).
    pub fn inside(&self) -> &[u32] {
        if self.on { &self.taken } else { &[] }
    }

    /// A box being dragged (the dragging flag 0x00C35E75): the input's `DragSelectMode` (contexts.rs).
    pub fn dragging(&self) -> bool {
        self.on
    }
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
    inputs: Res<crate::input::Inputs>,
    gui: Res<crate::ui::hud::GuiTaken>,
    mut drag: ResMut<DragBox>,
    pointer: Pointer,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Query<(&ScriptObject, &GlobalTransform)>,
    mut outline: Query<(&mut Node, &mut Visibility), With<DragOutline>>,
    mut world: ResMut<ScriptWorld>,
    aiming: Res<crate::input::aim::AbilityTargeting>,
) {
    drag.ended = false;
    // The drag is the explore mode's update (0x00712450, from 0x00712F90), and its leave hides the box (0x0071160B: the box's
    // visible byte +0x78 cleared): in another mode no press begins one.
    if !world.0.interface.game_mode.is_explore_or_combat() {
        if drag.from.is_some() {
            *drag = DragBox::default();
            if let Ok((_, mut shown)) = outline.single_mut() {
                *shown = Visibility::Hidden;
            }
        }
        return;
    }
    let cursor = pointer.position();
    // The targeting contexts bind no drag (0x00710120 chooses them while an ability is aimed).
    if mouse.just_pressed(buttons.select) && !gui.0 && !aiming.aiming() {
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
                // `InclusiveDragSelect` (input 49, `IsDown` at 0x0071220F), the numbered input and not the Shift key itself.
                let inclusive = inputs.down(crate::input::tables::NumberedInput::InclusiveDragSelect);
                taken = paragon_core::rebuild_drag_selection(w, |m| inside.contains(&m), inclusive);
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
        // `CCParty::SetSelection(list, clearFirst)` (0x00635630): the whole selection replaced, control its first; an empty
        // list changes nothing, and no ON_SELECT is raised.
        let taken = std::mem::take(&mut drag.taken);
        paragon_core::set_selection_list(&mut world.0, &taken, true);
    }
    drag.from = None;
    drag.on = false;
    if let Ok((_, mut shown)) = outline.single_mut() {
        *shown = Visibility::Hidden;
    }
}

/// PhysX entry into a mesh's local Aabb; the ray transformed to preserve affine scaling and world distance.
/// This remains the existing inferred fallback for levels without collision assets (#169).
fn box_hit(ray: Ray3d, aabb: &bevy::camera::primitives::Aabb, place: &GlobalTransform) -> Option<f32> {
    let to_local = place.affine().inverse();
    let origin = to_local.transform_point3(ray.origin);
    let direction = to_local.transform_vector3(*ray.direction);
    let length = direction.length();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let box_shape = daolib_sys::Geometry::Box {
        centre: Vec3::from(aabb.center).to_array(),
        rotation: Quat::IDENTITY.to_array(),
        half_extents: Vec3::from(aabb.half_extents).to_array(),
    };
    box_shape
        .raycast(origin.to_array(), direction.to_array(), f32::MAX)
        .map(|local_distance| local_distance / length)
}

/// PhysX surface-entry distance into a posed capsule, including its hemispherical caps (#306, #309).
/// Uses the same surface distances as the static scene, so merging hits preserves depth order.
fn body_hit(ray: Ray3d, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    daolib_sys::Geometry::Capsule {
        a: a.to_array(),
        b: b.to_array(),
        radius,
    }
    .raycast(ray.origin.to_array(), ray.direction.to_array(), f32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over another member's portrait the cursor is the "converse" one and over the controlled creature's own it is
    /// "standard": the primary action on a member of the party is a talk (3) and on the controlled creature none (0)
    /// (`GetPrimaryActionKind` 0x0070CAD0), and cursor.rs names 3 "converse" and 0 "standard" (0x0070CDA0).
    #[test]
    fn another_member_is_talked_to_and_the_controlled_creature_is_not() {
        let mut w = paragon_core::World::default();
        let hero = w.hero();
        let member = w.add(paragon_core::ObjectType::Creature, "member", "", w.module(), [0.0; 3]);
        paragon_core::set_follower_state(&mut w, member, 1);
        assert_eq!(paragon_core::controlled(&w), hero);
        assert!(talks(&w, member, false));
        assert!(!talks(&w, hero, false));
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

    #[test]
    fn fallback_box_picking_preserves_transformed_distance() {
        let bounds = bevy::camera::primitives::Aabb::from_min_max(-Vec3::ONE, Vec3::ONE);
        let at = GlobalTransform::from(
            Transform::from_xyz(3.0, 0.0, 0.0)
                .with_scale(Vec3::new(2.0, 1.0, 0.5))
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        );
        let hit = box_hit(Ray3d::new(Vec3::new(3.0, 0.0, 10.0), Dir3::NEG_Z), &bounds, &at).unwrap();
        assert!((hit - 8.0).abs() < 1e-3, "scaled and rotated entry: {hit}");
        assert!(box_hit(Ray3d::new(Vec3::new(4.0, 0.0, 10.0), Dir3::NEG_Z), &bounds, &at).is_none());
        assert_eq!(
            box_hit(Ray3d::new(Vec3::new(3.0, 0.0, 0.0), Dir3::NEG_Z), &bounds, &at),
            Some(0.0)
        );
    }
    use paragon_core::{ObjectType, World};

    fn with_hero() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        paragon_core::restore_selected(&mut w, hero, paragon_core::OBJECT_INVALID);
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
        w.interface.game_mode = GameMode::Combat;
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
        assert_eq!(talks[0].kind, paragon_core::START_CONVERSATION);
        assert_eq!(talks[0].objects, vec![friend]);
    }

    /// #253: the left button's pick is the capsule before the ground, not a 0.8 m sphere about the middle: a ray passing
    /// 0.7 m beside a follower, or a follower beyond the ground the ray meets, picks nobody; one through it picks it.
    #[test]
    fn a_click_beside_or_behind_the_ground_picks_no_follower() {
        let (mut w, hero, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, [2.0, 0.0, 0.0]);
        let (object, place) = (ScriptObject(friend), GlobalTransform::from(Transform::IDENTITY));
        let size = |_: &paragon_core::Object| (0.4, 1.8);
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let pick = |ray: Ray3d, except: u32, ground: Option<f32>, visible: Visibility| {
            creature_hit(
                &w,
                size,
                |_| Vec::new(),
                ray,
                except,
                ground,
                std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
            )
        };
        assert_eq!(pick(ray(0.0), hero, None, Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.7), hero, None, Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), hero, Some(5.0), Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), hero, Some(9.8), Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.0), hero, Some(10.5), Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.0), friend, None, Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), hero, None, Visibility::Hidden), None);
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

    /// #256: the pick walks the ray's hits nearest first (0x0070EAA0).
    #[test]
    fn the_pick_walks_the_hits_nearest_first() {
        let ground = |walkable| Met::Ground { walkable, at: [0.0; 3] };
        let seen = |_: [f32; 3]| false;
        let take = |_: u32| Verdict::Take;
        let walk = Picked::Ground {
            walkable: true,
            at: [0.0; 3],
        };
        let exit_then_floor = [(3.0, Met::Object(7)), (5.0, ground(true))];
        // An exit with nothing drawn, met before the floor.
        assert_eq!(pick(&exit_then_floor, true, seen, take), Picked::Object(7));
        // The floor first: what is behind it is not reached.
        assert_eq!(
            pick(&[(3.0, ground(true)), (5.0, Met::Object(7))], true, seen, take),
            walk
        );
        // An object passed over (a placeable not interactive, or its rooms not in view): the ground behind it.
        assert_eq!(pick(&exit_then_floor, true, seen, |_| Verdict::Skip), walk);
        // With flag B, unwalkable ground does not end the walk: the object behind it is picked; with none, that
        // ground, which no move takes. Without B (the close camera), any ground ends it.
        let wall_then_exit = [(3.0, ground(false)), (5.0, Met::Object(7))];
        assert_eq!(pick(&wall_then_exit, true, seen, take), Picked::Object(7));
        assert_eq!(
            pick(&wall_then_exit, false, seen, take),
            Picked::Ground {
                walkable: false,
                at: [0.0; 3]
            }
        );
        assert_eq!(
            pick(&[(3.0, ground(false))], true, seen, take),
            Picked::Ground {
                walkable: false,
                at: [0.0; 3]
            }
        );
        // Walkable ground in a room never seen ends the walk with nothing; unwalkable ground there, with B, is kept.
        assert_eq!(
            pick(&[(3.0, ground(true)), (5.0, Met::Object(7))], true, |_| true, take),
            Picked::Nothing
        );
        assert_eq!(
            pick(&[(3.0, ground(false))], true, |_| true, take),
            Picked::Ground {
                walkable: false,
                at: [0.0; 3]
            }
        );
        // A hit of neither kind ends it with nothing; so does an object with no id, or one refused.
        assert_eq!(
            pick(&[(3.0, Met::Other), (5.0, ground(true))], true, seen, take),
            Picked::Nothing
        );
        assert_eq!(pick(&exit_then_floor, true, seen, |_| Verdict::Stop), Picked::Nothing);
        assert_eq!(pick(&[], true, seen, take), Picked::Nothing);
    }

    /// The classifier (0x00648B70): an object's groups with an owner are the object, with none neither; static
    /// geometry is the ground, walkable unless Nonwalkable.
    #[test]
    fn the_classifier_kinds_a_hit_by_its_groups() {
        let at = [0.0; 3];
        assert_eq!(classify(0x8100_0004, Some(7), at), Met::Object(7));
        // An open door's leaf (SetCollisionBlocking's mask 1).
        assert_eq!(classify(0x1, Some(7), at), Met::Object(7));
        assert_eq!(classify(0x8100_0004, None, at), Met::Other);
        assert_eq!(classify(0x8200_2020, None, at), Met::Ground { walkable: true, at });
        assert_eq!(classify(0x8100_2020, None, at), Met::Ground { walkable: false, at });
        assert_eq!(classify(0x200, None, at), Met::Other);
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
}
