//! The mouse in the world, as the game's (DAOLib dev/CAMERA.md, "The mouse buttons, and a click in the world", and
//! dev/GUI.md, "What the click does by target"; 76318e5, read statically by lib-agent-2):
//!
//! - **The buttons:** the right button acts and the left selects, swapped where the options' `SwapMouseButtons` is set
//!   (ClientOptions +0x350 through 0x00838210, which swaps DirectInput's 0x0C and 0x0D both for events, 0x00880230, and
//!   for the polled query, 0x0087E13B).
//! - **The action** fires on the act button's release (`MoveCharacterToLocationMessage` 0x0070C9A0, armed by the press's
//!   `PreMoveCharacterToLocationMessage` 0x0070AAF0, whose whole work is the byte `s_movePressed`, and
//!   `PerformPrimaryActionOnTargetUnderCursor` 0x007132B0 → 0x00712830): the
//!   kind the object offers is carried out by the selected members (core `interface/explore_actions.rs`, from 0x0070CAD0 and
//!   0x00712830: a hostile creature is attacked by every selected member, one with a conversation talked to outside combat,
//!   a member of the party swapped to outside a fight, an interactive placeable or a corpse's bag used by the first
//!   selected); with Shift the secondary action's (0x0070CC50: a placeable's Action1; target_cycle.rs `perform_actions`);
//!   the ground is walked to by the party's group move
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
//! place of its own shapes and selection volume (`object_verdict` and `pick` list the pick's other inferences). The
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
use paragon_core::input::pick::{Hit, Met, Picked, Verdict, creature_verdict, pick};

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
/// travel passes `DelayCameraLookOffset` (0x007EDF31); with neither held the latch goes (0x007EE00E; the travel
/// of a press that never latched stays, 0x007EE008). Latched, the act
/// button turns the camera and the middle one alone pans the tactical view (camera.rs).
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Orbit {
    held: bool,
    /// The pre-move byte `s_movePressed` (0x00C35E77): set by `PreMoveCharacterToLocationMessage` (0x0070AAF0), which the act button's
    /// press sends where the input context lets it through; cleared by `MoveCharacterToLocationMessage` (0x0070C9CF) and by
    /// `UpdateInputContext` ([`Orbit::disarm`]).
    pre_move: paragon_core::MovePressed,
    /// The latch and its travel (`ReadInput`'s +0x10 and +0x18, core's rule): the camera takes the mouse only while
    /// `latched` is set (camera.rs).
    #[deref]
    pub look: paragon_core::camera::look_latch::LookLatch,
    /// The cursor's context the last update chose delivers the act button's move messages (`PreMoveCharacterToLocationMessage` and
    /// `MoveCharacterToLocationMessage` are allowed by the cursor-over-nothing and cursor-over-ground groups alone: input/tables.rs).
    pub move_context: bool,
}

impl Orbit {
    /// The pre-move byte (0x00C35E77): armed by the act button's press (`PreMoveCharacterToLocationMessage`), cleared
    /// once the orbit latches (0x0071016C).
    pub fn armed(&self) -> bool {
        self.pre_move.armed()
    }

    /// `s_movePressed = 0` (0x00C35E77), as `GameModeExplore::UpdateInputContext` (0x00710120) writes it: while the camera looks
    /// (0x0071016C), a box is dragged (0x00710191), an ability is aimed (0x007101B6), and, at its end, when the pick's ground record
    /// (+0xD0) is not there or not walkable (+0xD4: 0x007108D9).
    pub fn disarm(&mut self) {
        self.pre_move.disarm();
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
}

/// The id the pick keeps from one pick to the next (`GameModeExplore` +0x6E8, -1 for none; core's `pick` says what
/// writes it): of two living creatures whose selection actors the ray meets, the one the last pick took stays picked.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPick(pub Option<u32>);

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
            .add_systems(
                PreUpdate,
                (
                    update_cursor.before(act_button),
                    act_button,
                    // The mode's update reads the inputs `InputSet::Read` filled (GameModeExplore::Update 0x00712F90).
                    drag_box,
                )
                    .after(crate::input::InputSet::Read),
            );
    }
}

/// The pick (`UpdateCursor` 0x0070F270; [`UnderCursor`]). At most 15 times a second, as
/// the mode's update's countdown lets it ([`paragon_core::input::cursor::PickCountdown`]: +0x6E4, 0x0071302D..0x007130A6),
/// at every frame while an ability is aimed, and on the frame after one with no pointer in the window. Between runs the last
/// answer stands, and so do the cursor shape's and the look-at hover's (their own dt is the frame's: INFERRED, that
/// `UpdateCursorShape` is called every frame).
pub fn update_cursor(
    time: Res<Time>,
    targeting: Res<crate::input::aim::AbilityTargeting>,
    mut countdown: Local<paragon_core::input::cursor::PickCountdown>,
    pointer: Pointer,
    inputs: Res<crate::input::Inputs>,
    over: Res<crate::ui::hud::PointerOverGui>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures,
    install: Res<crate::world::level::Install>,
    scene: PickScene,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    mut under: ResMut<UnderCursor>,
    mut last: ResMut<LastPick>,
) {
    // `AxisPair(CursorPosition)` (input 0x2B, 0x0071308F): -1 on both with the cursor held or out of the client area.
    let point = inputs.axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition);
    if !countdown.explore_update(time.delta_secs(), targeting.is_in_targeting_mode(), point) {
        return;
    }
    // CanMoveTo's mover: the controlled creature's safe-location probe (its movement parameters' +4 and the other creatures'
    // controllers). Read through the script functions, which borrow the world mutably; nothing in it changes.
    let controlled = paragon_core::controlled(&world.0);
    let probe = crate::scripting::with_functions(world.bypass_change_detection(), &install.0, &mut cache, None, |f| {
        f.safe_probe(controlled, false)
    });
    let w = &world.0;
    let picked = 'pick: {
        // The pick answers nothing with the pointer over the interface (MouseOverInterface, 0x0070EAAC).
        if over.over {
            break 'pick Picked::Nothing;
        }
        // `CastCursorRay` (0x0070B590): the ray is cast from `AxisPair(CursorPosition)` (input 0x2B, 0x00892670), the window's
        // pixels as ints; a negative one casts nothing (core `input::cursor::cast_cursor_ray`). The point is -1 on both with
        // the cursor held or out of the client area (`OnWindowMessage` 0x00414970, `bindings::held_cursor_point`).
        let (x, y) = point;
        let (true, Some((camera, eye))) = (
            pointer.physical().is_some() && paragon_core::input::cursor::cast_cursor_ray(point),
            cameras.iter().find(|(c, _)| c.is_active),
        ) else {
            break 'pick Picked::Nothing;
        };
        let cursor = pointer.logical(x, y);
        let Some(cast) = crate::camera::projection::cursor_segment(camera, eye, cursor, scene.aspect.0, *scene.clip)
        else {
            break 'pick Picked::Nothing;
        };
        // With no scene in reach the pick has no records: no object and no ground (0x0070EB21 -> 0x0070EDF2), so nothing
        // is under the cursor and a click finds nowhere to walk (below, `act_button`). No walk grid, mesh or terrain stands in.
        let Some(collision) = scene.scene() else {
            last.set_if_neq(LastPick(None)); // MOV dword ptr [EBX + 0x6e8], ESI at 0x0070EDF2
            break 'pick Picked::Nothing;
        };
        let mut kept = last.0;
        let picked = cursor_pick(w, &install.0, cast, &mut kept, collision, &scene, &creatures);
        last.set_if_neq(LastPick(kept));
        picked
    };
    // `UpdateCursor`'s rule (core `input::pick::update_cursor`): the portrait's creature over the pick, the pick's ground
    // judged by CanMoveTo. The attribute's id is the object as it stands: the exe does not look it up (0x0070F2C0).
    let mover = w.get(controlled).is_some();
    let grid = scene.grid.as_ref().map(|g| &g.0);
    let found = match paragon_core::input::pick::update_cursor(over.targeted_player, picked, |at, byte| {
        can_move_to(byte, mover, at, &probe, grid)
    }) {
        Picked::Object(target) => UnderCursor::Object(target),
        Picked::Ground { walkable, at } => UnderCursor::Ground {
            at: Vec3::from(at),
            walkable,
        },
        Picked::Nothing => UnderCursor::Nothing,
    };
    if *under != found {
        *under = found;
    }
    // `UpdateHighlightedObject` (0x0070D6E0), called on the pick at 0x00713071 by the explore mode's update (combat's
    // inherits it): the highlight moves to the cursor object. The bytes are read by the floaties' pass each frame, not on a
    // change, so the world is not marked changed at every pick.
    if world.0.interface.game_mode.is_explore_or_combat() {
        let cursor = match found {
            UnderCursor::Object(id) => Some(id),
            _ => None,
        };
        paragon_core::input::pick::update_highlighted_object(&mut world.bypass_change_detection().0, cursor);
    }
}

/// `GameModeExplore::CanMoveTo` (0x0070C840) for the pick's ground record: the record is ground (kind 1) and its walkable byte
/// (+0x18) set, the party and a controlled creature with its area and movement exist, and `CCArea::IsLocationSafe`
/// (0x0073DE70, creatureCheck 0) passes for the controlled creature's movement: the grid's IsFree at the point
/// ([`crate::movement::walk::is_location_safe`], the mover's radius half its movement parameters' +4) and the ray across its
/// footprint over the level's shapes and the other creatures' controllers. A level with no walk grid has no IsFree to fail.
fn can_move_to(
    walkable_byte: bool,
    mover_exists: bool,
    at: [f32; 3],
    probe: &paragon_core::SafeProbe,
    grid: Option<&paragon_core::movement::walkgrid::WalkGrid>,
) -> bool {
    walkable_byte && mover_exists && grid.is_none_or(|g| crate::movement::walk::is_location_safe(g, at, probe))
}

/// The act button: its press arms, its travel latches the orbit, its release acts on what is under the cursor
/// ([`UnderCursor`], this frame's pick).
pub(crate) fn act_button(
    buttons: Res<MouseButtons>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    gui: Res<crate::ui::hud::GuiTaken>,
    mut orbit: ResMut<Orbit>,
    mut ground: ResMut<GroundClick>,
    under: Res<UnderCursor>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    (mut aiming, sounds, camera, mut cache, talks): (
        ResMut<crate::input::aim::AbilityTargeting>,
        Res<crate::audio::gamesound::InterfaceSounds>,
        Option<Res<crate::camera::GameCamera>>,
        ResMut<crate::scripting::ScriptCache>,
        Option<Res<crate::conversation::dialogue::Talks>>,
    ),
) {
    ground.0 = None;
    if mouse.just_pressed(buttons.act) {
        orbit.held = true;
        // `PreMoveCharacterToLocationMessage` (0x0070AAF0: `s_movePressed = 1`) is sent on the press (and on a double-click) where the
        // context gate lets it through (the cursor over nothing or bare ground).
        if orbit.move_context {
            orbit.pre_move.press();
        }
    }
    // The camera's buttons (CameraControlMode 14, CameraPanMode 16, LookAndRunForward 6) are allowed by the explore and
    // combat modes' groups alone (input/tables.rs): in a conversation or over a screen they latch nothing.
    let camera_mode = world.0.interface.game_mode.is_explore_or_combat();
    let look = camera_mode && mouse.pressed(buttons.act);
    let pan = camera_mode && mouse.pressed(MouseButton::Middle);
    let both = camera_mode && mouse.pressed(MouseButton::Left) && mouse.pressed(MouseButton::Right);
    let was_latched = orbit.latched;
    let tactical = camera.as_ref().is_some_and(|c| c.is_tactical_view());
    orbit.look.read_input(look, pan, both, tactical, motion.delta.into());
    if !mouse.just_released(buttons.act) {
        if !mouse.pressed(buttons.act) {
            orbit.held = false;
        }
        return;
    }
    // The context the last frame's `UpdateInputContext` chose delivers the release's messages: `MoveCharacterToLocationMessage` is
    // bound to the act button's release in the cursor-over-nothing and over-ground contexts alone (input/tables.rs).
    let move_message = orbit.move_context;
    let acts = orbit.held && !was_latched && !orbit.latched && !gui.0 && !gui.took_press(buttons.act);
    orbit.held = false;
    // While an ability is aimed, the targeting contexts bind the act button's release to the cancel (0x006E68BD), over
    // the interface too; the camera's look (`CursorLookMode`) is a context of its own, chosen first (0x00710120), so a
    // release that ends a look does not cancel.
    if aiming.is_in_targeting_mode() {
        if !was_latched {
            crate::input::aim::cancel(&mut aiming, &sounds);
        }
        return;
    }
    // `MoveCharacterToLocationMessage` (0x0070C9A0): with `s_movePressed` clear the handler plays the interface's "Click" and stops;
    // else it clears the byte and goes on to the move (core's `MovePressed::release`).
    if move_message && !orbit.pre_move.release() {
        sounds.push(paragon_core::CLICK_SOUND_INDEX, paragon_core::CLICK_SOUND);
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
        // The primary action is bound to the act button with no modifier held (`PerformPrimaryAction`'s key, 0x2000000D); with
        // Shift the same release is the secondary action's (target_cycle.rs `perform_actions`).
        UnderCursor::Object(target) => {
            let modified = keys.any_pressed([
                KeyCode::ShiftLeft,
                KeyCode::ShiftRight,
                KeyCode::ControlLeft,
                KeyCode::ControlRight,
                KeyCode::AltLeft,
                KeyCode::AltRight,
            ]);
            if !modified {
                let talkers = paragon_core::conversation::with_conversation(&world.0);
                act_on(&mut world, &install.0, &mut cache, talks.as_deref(), target, talkers);
            }
        }
        // UpdateCursor (0x0070F270) has `GameModeExplore::CanMoveTo` (0x0070C840) judge the ground; a click on
        // unwalkable ground leaves the destination where it was (core's `move_destination`, 0x0070CA50).
        UnderCursor::Ground { walkable, at } => match paragon_core::move_destination(at, walkable) {
            Some(at) => ground.0 = Some(Clicked::At(at)),
            None => info!("the ground under the cursor is not walkable"),
        },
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

/// The pick's cast, from the cursor as `CastCursorRay` (0x0070B590) makes it.
#[cfg(feature = "remote")]
fn pick_system(
    In(from): In<PickFrom>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures,
    install: Res<crate::world::level::Install>,
    scene: PickScene,
    world: Res<ScriptWorld>,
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
    let w = &world.0;
    let collision = scene.scene().ok_or("the area has no physics scene")?;
    let mut trace = Vec::new();
    // A pick beside the cursor's: the id the cursor's pick keeps is read, not written.
    let mut kept = last.0;
    let picked = cursor_pick_traced(
        w,
        &install.0,
        cast,
        &mut kept,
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
    ground: crate::movement::ground::RayScene<'w>,
    rooms: Res<'w, crate::world::rooms::RoomVisibility>,
    cutoff: Option<Res<'w, crate::camera::cutoff::Cutoff>>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    near_fade: Option<Res<'w, crate::camera::near_fade::NearFade>>,
    aim: Option<Res<'w, crate::input::aim::AbilityTargeting>>,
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

    /// The pointer in the window's physical pixels, the integers the cursor axes answer (`Input::AxisPair` 0x00892670).
    /// A physical pixel as the window's logical position the camera's projection takes.
    pub fn logical(&self, x: i32, y: i32) -> Vec2 {
        let scale = self.window.single().map_or(1.0, |w| w.scale_factor());
        Vec2::new(x as f32, y as f32) / scale
    }

    /// A logical position's whole physical pixel, each axis truncated toward zero as `ProjectToScreenInt` (0x00465700)
    /// makes the projection's (`_ftol2_sse` 0x008E34F0): the inverse of [`Self::logical`].
    pub fn pixel(&self, logical: Vec2) -> Vec2 {
        let scale = self.window.single().map_or(1.0, |w| w.scale_factor());
        (logical * scale).trunc()
    }

    pub fn physical(&self) -> Option<IVec2> {
        let window = self.window.single().ok()?;
        #[cfg(feature = "gui")]
        if let Some((x, y)) = self.remote.as_ref().and_then(|r| r.cursor) {
            return Some(IVec2::new(x as i32, y as i32));
        }
        window.physical_cursor_position().map(|p| p.as_ivec2())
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

/// The creatures' shapes in the physics scene, the half of `World::RaycastObjectIds` (0x00648FC0) the level's scene
/// ([`crate::movement::ground::Ground::object_ids`]) does not hold: each creature's selection capsule ([`selection_capsule`],
/// group 0x20000, the living's) and its model's body capsules (group 0x2, the living's and the dead's), active and drawn
/// creatures only, as the cursor's pick takes them ([`creature_bodies`]).
#[derive(bevy::ecs::system::SystemParam)]
pub struct CreatureShapes<'w, 's> {
    creatures: Creatures<'w, 's>,
    figures: Query<'w, 's, &'static crate::creature::figure::HasFigure>,
    shapes: Query<'w, 's, &'static crate::creature::body_shapes::BodyShapes>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

/// The group of a creature's model's body shapes: the Creatures bit of the Items and Creatures pair `World::ClassifyHit` tests
/// in a hit's groups (`TEST AL, 0x3` at 0x00648B77; DAOLib dev/COLLISION.md's table: the `.phy` flag "Creatures").
const BODY_GROUP: u32 = 0x2;

impl CreatureShapes<'_, '_> {
    /// The creatures whose shapes the segment from `from` to `to` (the game's coordinates) meets under `mask`, each with how
    /// far along the segment its nearest shape is met, nearest first;
    pub fn object_ids(
        &self,
        w: &paragon_core::World,
        install: &daolib_sys::Index,
        from: [f32; 3],
        to: [f32; 3],
        mask: u32,
    ) -> Vec<(f32, u32)> {
        let bevy = |[x, y, z]: [f32; 3]| Vec3::new(x, z, -y);
        let (origin, end) = (bevy(from), bevy(to));
        let reach = origin.distance(end);
        if reach <= 0.0 {
            return Vec::new();
        }
        let direction = (end - origin) / reach;
        let meets = |(a, b, r): (Vec3, Vec3, f32)| {
            daolib_sys::Geometry::Capsule {
                a: a.to_array(),
                b: b.to_array(),
                radius: r,
            }
            .raycast(origin.to_array(), direction.to_array(), reach)
        };
        let mut found: Vec<(f32, u32)> = self
            .creatures
            .iter()
            .filter(|(_, _, _, v)| **v != Visibility::Hidden)
            .filter_map(|(entity, o, at, _)| {
                let c = w
                    .get(o.0)
                    .filter(|c| c.kind == paragon_core::ObjectType::Creature && c.active)?;
                let (ps, height) = body_size(install, c);
                // The creature's selection actor, posed by `UpdateCoarseSelectionActor` (0x006A6FF0, called at 0x006AA8CE).
                let selection = (mask & paragon_core::input::pick::SELECTION != 0 && !w.creature_dead(o.0))
                    .then(|| selection_capsule(at.translation(), ps, height)); // posed by 0x006A6FF0 at 0x006AA8CE
                let bodies = if mask & BODY_GROUP != 0 {
                    self.figures
                        .get(entity)
                        .ok()
                        .and_then(|f| self.shapes.get(f.entity()).ok())
                        .map_or_else(Vec::new, |s| s.capsules(&self.globals))
                } else {
                    Vec::new()
                };
                selection
                    .into_iter()
                    .chain(bodies)
                    .filter_map(meets)
                    .min_by(f32::total_cmp)
                    .map(|t| (t, o.0))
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

    /// A creature's body capsules in the world's space (creature/body_shapes.rs `BodyShapes`), none until its figure has them.
    fn body_capsules(&self, creature: Entity) -> Vec<(Vec3, Vec3, f32)> {
        self.figures
            .get(creature)
            .ok()
            .and_then(|f| self.shapes.get(f.entity()).ok())
            .map_or_else(Vec::new, |s| s.capsules(&self.globals))
    }

    /// The scene the pick is cast through (ground.rs `RayScene`).
    fn scene(&self) -> Option<&crate::movement::ground::Ground> {
        self.ground.get()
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
    /// controller's `IsTacticalCamera` (slot 0x3C, 0x0076EF50) and the targeting attribute (`g_abilityTargeting` 0x00C35F60).
    fn skips(&self, w: &paragon_core::World) -> u32 {
        let tactical = self.camera.as_ref().is_some_and(|c| c.is_tactical_view());
        let aiming = self.aim.as_ref().is_some_and(|a| a.is_in_targeting_mode());
        paragon_core::gui_rules::pick_skips(w, tactical, aiming)
    }

    /// `GameModeExplore::GetAimTargetType` (0x0070ABE0, aim.rs `AbilityTargeting::aim_target_type`); 0 with no aim resource.
    fn aim_target_type(&self) -> i32 {
        self.aim.as_ref().map_or(0, |a| a.aim_target_type())
    }
}

/// The creature the cursor's ray picks: the engine's pick (`cursor_pick`) when it answers a creature, with `last` the id
/// the cursor's pick keeps ([`LastPick`], read and not written). Shared by the right button's action and the left
/// button's selection (hud.rs `pick`; the engine has one pick for both: UpdateCursor 0x0070F270,
/// SelectPartyMemberUnderCursorMessage 0x0070C0B0 selecting explore+0xCC). With no scene in reach the pick has no
/// records and answers nobody.
pub fn creature_under_ray(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    cast: Segment,
    mut last: Option<u32>,
    scene: &PickScene,
    creatures: &Creatures,
) -> Option<u32> {
    let is_creature = |id: u32| w.get(id).is_some_and(|o| o.kind == paragon_core::ObjectType::Creature);
    match cursor_pick(w, install, cast, &mut last, scene.scene()?, scene, creatures) {
        Picked::Object(id) if is_creature(id) => Some(id),
        _ => None,
    }
}

/// A creature's PerSpace and Height (Height_F for a woman), the appearance's: what its selection capsule is made of.
pub(crate) fn body_size(install: &daolib_sys::Index, c: &paragon_core::Object) -> (f32, f32) {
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
fn creature_bodies<'a>(
    w: &paragon_core::World,
    size: impl Fn(&paragon_core::Object) -> (f32, f32),
    body: impl Fn(Entity) -> Vec<(Vec3, Vec3, f32)>,
    faded: impl Fn(Entity) -> bool,
    ray: Ray3d,
    creatures: impl Iterator<Item = (Entity, &'a ScriptObject, &'a GlobalTransform, &'a Visibility)>,
) -> Vec<(u32, f32, bool)> {
    creatures
        // The pick passes over an object the camera rig is fading (`IsFadedObject`, 0x0070EAA0, the call at 0x0070EBF4).
        .filter(|(e, _, _, v)| **v != Visibility::Hidden && !faded(*e))
        .filter_map(|(entity, o, at, _)| {
            let c = w
                .get(o.0)
                .filter(|c| c.kind == paragon_core::ObjectType::Creature && c.active)?;
            let (ps, height) = size(c);
            let met = |(a, b, r): (Vec3, Vec3, f32)| body_hit(ray, a, b, r);
            let selection = (!w.creature_dead(o.0))
                .then(|| selection_capsule(at.translation(), ps, height))
                .and_then(met)
                .map(|t| (o.0, t, true));
            let bodies = body(entity)
                .into_iter()
                .filter_map(met)
                .min_by(f32::total_cmp)
                .map(|t| (o.0, t, false));
            Some(selection.into_iter().chain(bodies))
        })
        .flatten()
        .collect()
}

/// The engine's pick of what is under the cursor (#256): `GameModeExplore::CastCursorRay` (0x0070B590) casts the ray
/// through the physics scene (ground.rs `cursor_hits`: `World::Raycast` 0x006497A0, mask 0x2607 and the selection
/// group, nearest the camera first by `World::CompareHitsByCameraDistance` 0x0070B1A0), the creatures' selection actors
/// and bodies merged in by distance, and the pick (0x0070EAA0) walks them ([`pick`]), `last` the id it keeps between
/// picks (+0x6E8). What is drawn plays no part: an invisible area exit (a `.phy` and no mesh) is met, and a ray between
/// an open gate's wings meets the ground behind.
fn cursor_pick(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    cast: Segment,
    last: &mut Option<u32>,
    collision: &crate::movement::ground::Ground,
    scene: &PickScene,
    creatures: &Creatures,
) -> Picked {
    cursor_pick_traced(w, install, cast, last, collision, scene, creatures, None)
}

/// [`cursor_pick`], each hit it walks (distance, kind, groups, owner) also written to `trace` when given: the remote
/// control's `paragon/pick` shows them, for comparing a pick with the game's.
fn cursor_pick_traced(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    cast: Segment,
    last: &mut Option<u32>,
    collision: &crate::movement::ground::Ground,
    scene: &PickScene,
    creatures: &Creatures,
    trace: Option<&mut Vec<String>>,
) -> Picked {
    let game = |v: Vec3| [v.x, -v.z, v.y];
    // The cast starts at the camera's near point and runs on without a length: CastCursorRay (0x0070B590) unprojects the
    // pixel to the near and far points only to find the direction, and World::Raycast
    // gets an origin and that direction (0x0070B683). Nothing nearer than the near plane is met; beyond the far plane is.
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
    let mut hits: Vec<Hit> = raw
        .into_iter()
        .map(|(h, owner)| Hit::of(h.distance, h.bits0, owner, h.point))
        .collect();
    hits.extend(
        creature_bodies(
            w,
            |c| body_size(install, c),
            |e| scene.body_capsules(e),
            |e| scene.is_faded_object(e), // CALL 0x006c37a0 at 0x0070ebf4
            ray,
            creatures.iter(),
        )
        .into_iter()
        .map(|(id, distance, selection)| Hit {
            distance,
            met: Met::Object(id),
            selection,
        }),
    );
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    // `CCArea::RoomAt` (0x0067B3A0, the area layout's slot +8 at +0x658: `IAreaLayout::RoomAt` 0x005D1E00, read
    // 2026-11-07) of the ground's point, as `Ground::room_at` has it (placeable shapes skipped, the room list, the layout chunk):
    // its room's seen state (+0x100) 0, never seen.
    let hidden_room = |at: [f32; 3]| {
        collision.room_at(at).and_then(|r| scene.rooms.state_of(r)) == Some(paragon_core::room_rules::NEVER_SEEN)
    };
    let (skips, aim_target_type) = (scene.skips(w), scene.aim_target_type());
    pick(
        &hits,
        scene.flag_b(),
        last,
        hidden_room,
        |id| object_verdict(w, install, collision, &scene.rooms, skips, aim_target_type, id),
        |id| !w.creature_dead(id), // slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) at 0, 0x0070ECDE
    )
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
/// - a creature: core's `creature_verdict` (the one selected creature passed over outside the tactical camera and an
///   aim, a dead one with no lootable body bag, one the aim at the ground refuses; else as its slot 0x194, its
///   interactive byte, answers);
/// - a placeable: picked when slot 0x194 (0x00750F90: +0x42C and not +0x6CC) answers, else nothing at all, ground
///   included. SetPlaceableState (0x0074F9D0) sets +0x6CC when 0x00695390 answers false for the new state's animation
///   and clears it when true, and the animation-done handler (0x0074D200) clears it: `PLACEABLE_TRANSITION`, kept in the
///   core and read through `paragon_core::is_usable_now`.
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
    let in_view = |room: i32| {
        rooms
            .state_of(room)
            .is_none_or(paragon_core::room_rules::is_room_in_view)
    };
    let ids = [paragon_core::room_rules::ROOM_1, paragon_core::room_rules::ROOM_2]
        .map(|k| o.state.get(k).copied().unwrap_or(-1));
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
    skips: u32,
    aim_target_type: i32,
    id: u32,
) -> Verdict {
    let Some(o) = w.get(id) else { return Verdict::Stop };
    match o.kind {
        paragon_core::ObjectType::Creature => creature_verdict(w, id, skips, aim_target_type, || {
            // CALL 0x006ab100 at 0x0070eca1
            crate::scripting::install_data::lootable_body_bag(w, install, id).is_some()
        }),
        paragon_core::ObjectType::Placeable => {
            let interactive = o.state.get("interactive").copied().unwrap_or(1) != 0;
            if interactive && placeable_in_view(w, Some(scene), rooms, id) {
                // Slot 0x194 (`IsUsableNow` 0x00750F90) after slot 0x190: with the transition byte (+0x6CC) set it answers
                // false and the walk ends with nothing picked.
                let usable = paragon_core::is_usable_now(o); // 0x00750F90, called at 0x0070ED90
                if usable { Verdict::Take } else { Verdict::Stop }
            } else {
                Verdict::Skip
            }
        }
        _ => Verdict::Stop,
    }
}

/// What the core's action rules ask of the app (`paragon_core::ActionHost`): the install's game data, and which creatures have
/// a conversation (the dialogue marks).
pub struct ClickHost<'a> {
    data: crate::scripting::install_data::InstallData<'a>,
    talkers: Vec<u32>,
}

impl<'a> ClickHost<'a> {
    pub fn new(install: &'a daolib_sys::Index, talkers: Vec<u32>) -> Self {
        Self {
            data: crate::scripting::install_data::InstallData::new(install, None),
            talkers,
        }
    }
}

impl paragon_core::ActionHost for ClickHost<'_> {
    fn data(&self) -> Option<&dyn paragon_core::Data> {
        Some(&self.data)
    }

    fn has_conversation(&self, creature: u32) -> bool {
        self.talkers.contains(&creature)
    }
}

/// The act button's release on an object (`PerformPrimaryActionOnTargetUnderCursor` 0x007132B0 → 0x00712830), the core's
/// rules (core `interface/explore_actions.rs`): the kind the object offers, carried out by the selected members, the orders'
/// events run at once on the scripts ([`order_functions`]).
fn act_on(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    target: u32,
    talkers: Vec<u32>,
) {
    let host = ClickHost::new(install, talkers);
    let kind = paragon_core::get_primary_action_kind(&world.0, &host, target);
    info!(
        "primary action {kind} on {}",
        world.0.get(target).map_or("?", |o| o.tag.as_str())
    );
    order_functions(world, install, cache, talks, |f| {
        paragon_core::perform_action_on_target(f, target, kind, false)
    });
}

/// The one way the player's orders reach the core (`Orders::Attack`, `Talk`, `UseObject`, `OrderReceived`, the move click):
/// through the script functions with the install's scripts and data, so their events run at once on the scripts, as
/// `CCObject::RunEventScript` (0x00698960) runs them, and commands.gda's add behaviours are read.
pub fn order_functions<T>(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    call: impl FnOnce(&mut paragon_core::Functions<'_>) -> T,
) -> T {
    crate::scripting::with_functions(world, install, cache, talks, call)
}

/// The primary click's kind for a creature (0x0070CAD0, ID 16224): the core's [`paragon_core::primary_kind`], with `has_dialog`
/// the target's conversation.
pub fn creature_kind(w: &paragon_core::World, install: &daolib_sys::Index, target: u32, has_dialog: bool) -> i32 {
    let host = ClickHost::new(install, if has_dialog { vec![target] } else { Vec::new() });
    paragon_core::get_primary_action_kind(w, &host, target)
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
    /// The drag's start, in the window's pixels as `AxisPair(CursorPosition)` gives them (`s_dragSelectStart`, 0x00C36010).
    from: Option<IVec2>,
    on: bool,
    taken: Vec<u32>,
    /// The interface took the press this hold began with, so the game's input never saw it: the hold is not a drag's until
    /// the button is up (the exe's GUI input context keeps the press from the explore mode's `IsDown`, #253).
    interface_hold: bool,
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

pub(crate) fn drag_box(
    buttons: Res<MouseButtons>,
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
    // The box's points are `AxisPair(CursorPosition)` (input 0x2B, 0x00892670), ints in the window's pixels (`UpdateDragSelect`
    // 0x00712450 reads it for the start, the test and the corners). It is read whether or not the pointer is in the window: the
    // exe has no test of it (0x00712677, corners always from AxisPair), so a drag goes on past the window's edge.
    let (x, y) = inputs.axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition);
    let cursor = Some(IVec2::new(x, y));
    // The interface takes a press in the frame's Update, after this system (#253): the hold that press began is not the game's
    // input, so the mode never sees `DragSelect` down for it (the exe's GUI context), and a drag begun under it ends.
    if gui.took_press(buttons.select) {
        drag.interface_hold = true;
    }
    // The drag is held while `DragSelect` (input 48, 0x30) or `InclusiveDragSelect` (49, 0x31) is down (0x00712450, to 0x007124D9).
    let mut held = inputs.is_down(paragon_core::input::tables::NumberedInput::DragSelect)
        || inputs.is_down(paragon_core::input::tables::NumberedInput::InclusiveDragSelect);
    if !held {
        drag.interface_hold = false;
    }
    held &= !drag.interface_hold;
    if drag.interface_hold && drag.from.is_some() {
        let hold = drag.interface_hold;
        *drag = DragBox {
            interface_hold: hold,
            ..DragBox::default()
        };
        if let Ok((_, mut shown)) = outline.single_mut() {
            *shown = Visibility::Hidden;
        }
        return;
    }
    // The start is taken on the first frame the input is down with no start (the no-start sentinel, 0x00712521..0x00712536 ->
    // AxisPair(0x2B)), with no press-edge test. The targeting contexts bind no drag while an ability is aimed, and the
    // interface's own press is not the game's input.
    let aimed = aiming.is_in_targeting_mode(); // the targeting contexts 0x00710120 chooses
    if held && drag.from.is_none() && !gui.0 && !aimed {
        drag.from = cursor;
    }
    let Some(from) = drag.from else { return };
    if let Some(at) = cursor
        && held
    {
        // 0x00712450: begun when twice the horizontal distance exceeds 7 (4 pixels), the vertical not read.
        drag.on |= (at.x - from.x).abs() * 2 > 7;
        if drag.on {
            // The box's corners are the min and the max of the two points (0x00712450), ints; the outline and
            // the projection take the window's logical pixels.
            let (low, high) = (
                pointer.logical(from.x.min(at.x), from.y.min(at.y)),
                pointer.logical(from.x.max(at.x), from.y.max(at.y)),
            );
            let w = &world.0;
            let mut taken: Vec<u32> = Vec::new();
            if let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) {
                // The creature's origin projected to the window's whole physical pixel, as the exe's test takes it
                // (0x007123B4, all ints); none behind the camera.
                let project = |m: u32| {
                    let (_, place) = creatures.iter().find(|(o, _)| o.0 == m)?;
                    let p = camera.world_to_viewport(eye, place.translation()).ok()?;
                    Some(pointer.pixel(p).as_ivec2().to_array())
                };
                // `InclusiveDragSelect` (input 49, `IsDown` at 0x0071220F), the numbered input and not the Shift key itself.
                let inclusive = inputs.is_down(paragon_core::input::tables::NumberedInput::InclusiveDragSelect);
                taken = paragon_core::rebuild_drag_selection(w, from.to_array(), at.to_array(), project, inclusive);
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

/// PhysX surface-entry distance into a posed capsule, including its hemispherical caps (#306, #309).
/// Uses the same surface distances as the static scene, so merging hits preserves depth order.
pub(crate) fn body_hit(ray: Ray3d, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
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
    use crate::vector::ToCore;

    /// `GUISystem::GUISystem` 0x00524240 makes the selection box with 0xFF, 0xCC, 0, 0xFF (0x005243CD-0x005243DF): the drag
    /// box's outline is an opaque gold, and is hidden until a drag.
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

    use paragon_core::{ObjectType, World};

    /// A 10 by 10 grid with one blocked cell (kind 9), a free spot, the blocked cell's spot, and a mover's probe of half 0.35.
    fn can_move_to_fixture() -> (
        paragon_core::movement::walkgrid::WalkGrid,
        [f32; 3],
        [f32; 3],
        paragon_core::SafeProbe,
    ) {
        let mut bytes = vec![0u8; 100];
        bytes[5 * 10 + 5] = 9;
        let grid = crate::movement::walkgrid::tests::test_grid(bytes, 10);
        let probe = paragon_core::SafeProbe {
            half: 0.35,
            ..Default::default()
        };
        (grid, [1.25, 1.25, 0.0], [2.75, 2.75, 0.0], probe)
    }

    /// 0x0070C859 -> 0x0070C8ED: a ground record with its walkable byte (+0x18) clear is refused, though the spot is free.
    #[test]
    fn can_move_to_0x0070c840_refuses_a_record_without_its_walkable_byte() {
        let (grid, free, _, probe) = can_move_to_fixture();
        assert!(!can_move_to(false, true, free, &probe, Some(&grid)));
    }

    /// 0x0070C89F -> 0x0070C8ED: with no controlled creature the ground is refused, though the byte is set and the spot free.
    #[test]
    fn can_move_to_0x0070c840_refuses_without_a_controlled_creature() {
        let (grid, free, _, probe) = can_move_to_fixture();
        assert!(!can_move_to(true, false, free, &probe, Some(&grid)));
    }

    /// 0x0070C8D5, 0x0070C8E3: IsLocationSafe answering 0 refuses: a spot on a blocked cell fails IsFree though the record's
    /// byte is set and the mover exists.
    #[test]
    fn can_move_to_0x0070c840_refuses_a_spot_is_location_safe_refuses() {
        let (grid, _, blocked, probe) = can_move_to_fixture();
        assert!(!can_move_to(true, true, blocked, &probe, Some(&grid)));
    }

    /// 0x0070C8E6: the byte set, a mover, and a free spot with a clear ray answer 1.
    #[test]
    fn can_move_to_0x0070c840_takes_a_safe_spot_with_its_byte_and_a_mover() {
        let (grid, free, _, probe) = can_move_to_fixture();
        assert!(can_move_to(true, true, free, &probe, Some(&grid)));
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
        w.get_mut(other).unwrap().active = true;
        assert!(
            paragon_core::Functions::new(&mut w)
                .safe_probe(hero, false)
                .discs
                .is_empty()
        );
        assert!(can_move_to(true, true, free, &probe, Some(&grid)));
        let with_disc = paragon_core::SafeProbe {
            discs: vec![paragon_core::Disc {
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
        paragon_core::restore_selected(&mut w, hero, paragon_core::OBJECT_INVALID);
        let area = w.get(hero).map_or(0, |o| o.area);
        (w, hero, area)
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
        let (object, place) = (ScriptObject(friend), GlobalTransform::from(Transform::IDENTITY));
        let size = |_: &paragon_core::Object| (0.4, 1.8);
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
            .first()
            .map(|(id, _, _)| *id)
        };
        assert_eq!(pick(ray(0.0), Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.7), Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), Visibility::Hidden), None);
        // A creature the camera rig is fading is passed over (`IsFadedObject`, 0x0070EBF4).
        let (inherited, none) = (Visibility::Inherited, |_: Entity| Vec::new());
        let faded_one = creature_bodies(
            &w,
            size,
            none,
            |e| e == faded,
            ray(0.0),
            std::iter::once((faded, &object, &place, &inherited)),
        );
        assert!(faded_one.is_empty());
    }

    /// 0x0070EC41: the one selected creature is passed over by the pick's verdict, not left out of the ray's hits: its
    /// shapes are met like any other's (with the tactical camera or an aim it is picked).
    #[test]
    fn pick_under_cursor_0x0070eaa0_the_selected_creatures_shapes_are_met() {
        let (w, hero, _) = with_hero();
        let (object, place, visible) = (
            ScriptObject(hero),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let met = creature_bodies(
            &w,
            |_| (0.4, 1.8),
            |_| Vec::new(),
            |_| false,
            Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z),
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
        assert_eq!(met.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(), vec![hero]);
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

    /// `CCCreature::CreateCoarseSelectionActor` (0x006A1730): MakeCapsuleBody's first float is the appearance's PerSpace
    /// (+0x60, 0x006A1803): the capsule's radius is PerSpace, whatever the height.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_the_radius_is_per_space() {
        for (ps, h) in [(0.35, 1.75), (0.85, 2.0), (0.5, 0.5)] {
            let (_, _, r) = selection_capsule(Vec3::ZERO, ps, h);
            assert_eq!(r, ps);
        }
    }

    /// Its second float is GetHeight(0), the appearance's Height (+0x64, 0x006A1A6B): the cylinder between the
    /// hemispheres' centres is Height long, upright.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_the_cylinder_is_the_height() {
        for (ps, h) in [(0.35, 1.75), (0.85, 2.0), (0.5, 0.5)] {
            let (a, b, _) = selection_capsule(Vec3::ZERO, ps, h);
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

    /// It carries the creature's id (SetActorObjectId at 0x006A196B): with its group, ClassifyHit (0x00648B70) makes a hit
    /// on it that creature, and a ray meeting the capsule alone (no body shapes) meets the creature, as a selection hit.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_a_hit_on_it_is_the_creature() {
        use paragon_core::input::pick::{Met, SELECTION, classify};
        assert_eq!(classify(SELECTION, Some(7), [0.0; 3]), Met::Object(7));
        let (mut w, _, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, Vec3::ZERO.core());
        let (object, place, visible) = (
            ScriptObject(friend),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let ray = Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z);
        let met = creature_bodies(
            &w,
            |_| (0.4, 1.8),
            |_| Vec::new(),
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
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
        let (mut w, _, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, Vec3::ZERO.core());
        let (object, place, visible) = (
            ScriptObject(friend),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let ray = Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z);
        let body = (Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, 1.5, 0.0), 0.2);
        let met = creature_bodies(
            &w,
            |_| (0.4, 1.8),
            |_| vec![body, body],
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
        assert_eq!(met.len(), 2);
        assert_eq!((met[0].0, met[0].2), (friend, true));
        assert_eq!((met[1].0, met[1].2), (friend, false));
        // The selection capsule (radius 0.4) is met before the body (0.2).
        assert!((met[0].1 - 9.6).abs() < 1e-3);
        assert!((met[1].1 - 9.8).abs() < 1e-3);
    }

    /// Once made it is posed by UpdateCoarseSelectionActor (0x006A6FF0 at 0x006A19C3), not left where MakeCapsuleBody put
    /// it: it stands over the creature's feet wherever they are, its bottom 1.8 PS below them for 2 PS > H.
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
