//! The floaty layer's host (#356): the game's `floatylayer.gfx` given what the engine gives it. The layer, its
//! floaties, the frame's lists and who makes the floaties are paragon-core's (`gui/floaty.rs`, with the reading); here
//! are the camera's view, what the layer asks of the frame ([`Frame`]), the system that runs the frame's pass, and the
//! lists' delivery to the movie.

use crate::conversation::dialogue::talks::Talks;
use crate::render::glow::ObjectGlow;
use crate::render::render_path::PathCamera;
use crate::scripting::install_data::InstallData;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use paragon_core::gui::floaty::{Batch, BatchArray, FloatyLayer, FrameScene, edge_crossing};
use paragon_data::tables::Tables;
use paragon_gui::player::ExternalValue;
use std::collections::HashMap;

/// A list of the batch as the bridge takes it.
fn external(array: BatchArray) -> ExternalValue {
    match array {
        BatchArray::Numbers(v) => ExternalValue::List(v.into_iter().map(ExternalValue::Number).collect()),
        // A blank string is marked with a character 1, which the bridge takes off (player.rs `marked`).
        BatchArray::Strings(v) => ExternalValue::List(
            v.into_iter()
                .map(|s| {
                    ExternalValue::String(if s.trim().is_empty() {
                        format!("{}{s}", char::from(1))
                    } else {
                        s
                    })
                })
                .collect(),
        ),
    }
}

/// The batch given to the movie: the action bars' direct calls, the arrays, then `FloatyLayer.ProcessBatchUpdates()`
/// once if any was set (0x0063F96B), and the status lines' calls (0x0063C260: a string and the colour as an unsigned
/// number).
pub(crate) fn deliver(batch: Batch, gui: &mut paragon_gui::player::Gui) {
    for (id, value, held) in &batch.bars {
        gui.invoke(
            "FloatyLayer",
            "UpdateActionBarFloatyData",
            &[
                ExternalValue::Number(f64::from(*id)),
                ExternalValue::Number(f64::from(*value)),
                ExternalValue::Bool(*held),
            ],
        );
    }
    let arrays = batch.arrays();
    let any = !arrays.is_empty();
    for (path, value) in arrays {
        gui.set_variable(path, external(value));
    }
    if any {
        gui.invoke("FloatyLayer", "ProcessBatchUpdates", &[]);
    }
    for (text, colour) in batch.status {
        gui.invoke(
            "FloatyLayer",
            "DisplayStatusMessage",
            &[ExternalValue::String(text), ExternalValue::Number(f64::from(colour))],
        );
    }
}

/// The layer (`GUI::GUIFloatyLayer`), kept between frames by its one system, [`update`].
///
/// Tracks independent PC (`floatylayer.gfx`) and Console (`gp_floatylayer.gfx`) state so hot-swapping between
/// dormant players immediately diffs against the clips actually alive in each movie without tearing it down.
pub(crate) struct Layer {
    pc: FloatyLayer,
    console: FloatyLayer,
    mode: paragon_core::gui::controller::UiMode,
    generation: u64,
    variant_generations: [u64; 2],
}

impl Default for Layer {
    fn default() -> Self {
        let mut pc = FloatyLayer::default();
        pc.set_ui_mode(paragon_core::gui::controller::UiMode::Pc);
        let mut console = FloatyLayer::default();
        console.set_ui_mode(paragon_core::gui::controller::UiMode::Console);
        Self {
            pc,
            console,
            mode: paragon_core::gui::controller::UiMode::Pc,
            generation: 0,
            variant_generations: [0; 2],
        }
    }
}

impl std::ops::Deref for Layer {
    type Target = FloatyLayer;

    fn deref(&self) -> &Self::Target {
        match self.mode {
            paragon_core::gui::controller::UiMode::Pc => &self.pc,
            paragon_core::gui::controller::UiMode::Console => &self.console,
        }
    }
}

impl std::ops::DerefMut for Layer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self.mode {
            paragon_core::gui::controller::UiMode::Pc => &mut self.pc,
            paragon_core::gui::controller::UiMode::Console => &mut self.console,
        }
    }
}

impl Layer {
    /// Resets both variants whenever `floatylayer` was closed and removed (`Tree::floaty_generation` advanced),
    /// ensuring the fresh movie instance recreates all active stats plates, arrows, action bars, plot icons, and barks.
    pub(crate) fn sync_generation(&mut self, generation: u64) -> bool {
        if self.generation == generation {
            false
        } else {
            self.pc = FloatyLayer::default();
            self.pc.set_ui_mode(paragon_core::gui::controller::UiMode::Pc);
            self.console = FloatyLayer::default();
            self.console.set_ui_mode(paragon_core::gui::controller::UiMode::Console);
            self.generation = generation;
            true
        }
    }

    /// Resets only the variant(s) whose per-mode generation advanced when a fresh `floatylayer` or `gp_floatylayer`
    /// player was created while the other variant stayed dormant.
    pub(crate) fn sync_variant_generations(&mut self, generations: [u64; 2]) {
        if self.variant_generations[0] != generations[0] {
            self.pc = FloatyLayer::default();
            self.pc.set_ui_mode(paragon_core::gui::controller::UiMode::Pc);
            self.variant_generations[0] = generations[0];
        }
        if self.variant_generations[1] != generations[1] {
            self.console = FloatyLayer::default();
            self.console.set_ui_mode(paragon_core::gui::controller::UiMode::Console);
            self.variant_generations[1] = generations[1];
        }
    }

    pub(crate) fn set_active_mode(&mut self, mode: paragon_core::gui::controller::UiMode) {
        self.mode = mode;
        (**self).set_ui_mode(mode);
    }
}

/// The plane through three points, its normal toward the side `inside` lies on.
fn plane(a: Vec3, b: Vec3, c: Vec3, inside: Vec3) -> (Vec3, f32) {
    let n = (b - a).cross(c - a).normalize_or_zero();
    let (n, d) = (n, -n.dot(a));
    if n.dot(inside) + d < 0.0 { (-n, -d) } else { (n, d) }
}

/// The frame's camera, in Bevy's space: the eye, its look, the view's four side planes, the picture's size in pixels.
struct View {
    camera: Camera,
    eye: GlobalTransform,
    planes: Vec<(paragon_core::math::Vec3, f32)>,
    size: Vec2,
    /// The back buffer's size, the window's: what `WorldToStage` divides a pixel by (`GUIManager::GetScreenRect`
    /// 0x00522BB0, called at 0x0063C115), not the camera's viewport, which a pillarbox narrows.
    back_buffer: Vec2,
    /// The game's axes to Bevy's (the level's root).
    level: bevy::math::Affine3A,
    /// The stage's size the movie told (`GUI.UpdateFloatyLayerStageSize`), which places are scaled to (0x0063C0FD).
    stage: Option<(f32, f32)>,
    /// The explore controller's pivot in the game's space: its focus (slot 0x30, `GetFocus` 0x0076EC30) and its pivot
    /// offset (slot 0x34, `GetPivotOffset` 0x0076F640) summed, the point `GetOffscreenIndicatorPosition` draws its line
    /// from (0x006960C0). None with the level viewer's free camera, which has no controller.
    pivot: Option<Vec3>,
}

impl View {
    fn bevy(&self, game: Vec3) -> Vec3 {
        self.level.transform_point3(game)
    }

    /// The camera's projection ([`crate::camera::projection::project_to_screen`]) of a point in Bevy's space.
    fn pixel(&self, at: Vec3) -> Option<(Vec2, bool)> {
        crate::camera::projection::project_to_screen(&self.camera, &self.eye, self.size, at) // CALL 0x0063C0FB
    }

    /// A point in Bevy's space mapped to `floatylayer.gfx` stage coordinates (`WorldToStage`, 0x0063C0A0).
    fn stage_point(&self, at: Vec3) -> Option<(f32, f32, bool)> {
        let (px, on) = self.pixel(at)?;
        Some(paragon_core::gui::floaty::world_to_stage(
            (px.x, px.y),
            on,
            self.stage,
            (self.back_buffer.x, self.back_buffer.y),
        ))
    }

    /// [`paragon_core::camera::is_object_on_screen`] of a game place by the drawn camera, no offset or margins.
    fn on_screen(&self, game: Vec3) -> bool {
        crate::camera::projection::is_object_on_screen(&self.camera, &self.eye, self.size, self.bevy(game), [0.0; 2])
    }

    /// `GetOffscreenIndicatorPosition` (0x006960C0): the place projected, or, where the line to it from a point ahead
    /// of the pivot crosses a side of the view, that crossing projected, scaled to the `floatylayer.gfx` stage so
    /// HiDPI back buffers and UI scaling match `Stage.width`/`Stage.height`. The point is the explore controller's
    /// slots 0x30 and 0x34 summed (0x006960C0 at its `Camera` reads: `GetFocus` and `GetPivotOffset`), [`View::pivot`];
    /// with the free camera, which has none, a metre along the look. (The running game's arrow: x 1681.3 against 1681,
    /// a thug behind the camera at 1.75 m.)
    fn get_offscreen_indicator_position(&self, game: Vec3) -> Option<(f32, f32, bool)> {
        let at = self.bevy(game);
        let from = self
            .pivot
            .map_or(self.eye.translation() + *self.eye.forward(), |p| self.bevy(p));
        let point = edge_crossing(from.core(), at.core(), &self.planes).map_or(at, ToGlam::glam);
        self.stage_point(point)
    }
}

/// The world as the floaties read it this frame: the host's answers to core's [`paragon_core::gui::floaty::Frame`].
struct Frame<'a> {
    w: &'a paragon_core::world::World,
    view: &'a View,
    tactical: bool,
    members: Vec<u32>,
    area: Option<u32>,
    talks: &'a Talks,
    install: &'a paragon_assets::Index,
    data: InstallData<'a>,
    /// The apr_base heights read, by appearance and whether a woman's.
    heights: &'a std::cell::RefCell<HashMap<(i32, bool), Option<f32>>>,
    /// The area is a level of rooms (`CCArea::IsCurrentAreaRoomLevel`, the layout's +0x7C == 2: the camera controller's
    /// +0x9D).
    room_level: bool,
    /// Where the rooms of the objects are cast ([`crate::movement::ground::Ground::room_of`]).
    ground: Option<&'a crate::movement::ground::Ground>,
    /// The rooms' states.
    rooms: &'a crate::world::rooms::RoomVisibility,
}

impl paragon_core::gui::floaty::Frame for Frame<'_> {
    fn world(&self) -> &paragon_core::world::World {
        self.w
    }

    fn members(&self) -> &[u32] {
        &self.members
    }

    fn area(&self) -> Option<u32> {
        self.area
    }

    fn data(&self) -> &dyn paragon_core::world::game::Data {
        &self.data
    }

    fn tactical(&self) -> bool {
        self.tactical
    }

    fn name(&self, owner: &paragon_core::world::state::object::Object) -> String {
        owner.name.get_text(|id| self.talks.string(id))
    }

    fn project(&self, at: paragon_core::math::Vec3, indicator: bool) -> Option<(f32, f32, bool)> {
        if indicator {
            self.view.get_offscreen_indicator_position(at.glam())
        } else {
            self.view.stage_point(self.view.bevy(at.glam()))
        }
    }

    fn distance(&self, at: paragon_core::math::Vec3) -> f32 {
        self.view.bevy(at.glam()).distance(self.view.eye.translation())
    }

    fn on_screen(&self, at: paragon_core::math::Vec3) -> bool {
        self.view.on_screen(at.glam())
    }

    fn eye(&self) -> paragon_core::math::Vec3 {
        self.view
            .level
            .inverse()
            .transform_point3(self.view.eye.translation())
            .core()
    }

    fn room_level(&self) -> bool {
        self.room_level
    }

    fn room_of(&self, object: u32) -> Option<i32> {
        self.ground?.room_of(self.w, object).filter(|r| *r != -1)
    }

    fn room_state(&self, room: i32) -> Option<paragon_core::world::rooms::RoomSeen> {
        self.rooms.state_of(room)
    }

    fn ray_clear(&self, from: paragon_core::math::Vec3, to: paragon_core::math::Vec3, mask: u32) -> bool {
        self.ground
            .is_some_and(|g| g.ray_clear(from.to_array(), to.to_array(), mask))
    }

    /// The appearance's apr_base row's Height, Height_F for a woman (`CAppearance::SizeFromAprBase` 0x00748A40), read
    /// once. Measured in the running game from the message clips' places and the arrow's: an elf woman 1.55, a human
    /// man 1.75, an ogre 3.03.
    fn apr_base_height(&self, appearance: i32, female: bool) -> Option<f32> {
        *self
            .heights
            .borrow_mut()
            .entry((appearance, female))
            .or_insert_with(|| {
                self.install
                    .table_number(
                        "apr_base.gda",
                        appearance,
                        paragon_core::world::area::height_column(female),
                    )
                    .ok()
                    .map(|h| h as f32)
            })
    }
}

/// The frame's floaties made, before the movies are driven (gui.rs `drive` gives the movie the lists).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FloatyUpdate;

/// The movie is played: the layer and its makers run.
pub(crate) fn register(app: &mut App) {
    app.insert_resource(crate::ui::FloatyLayerPlayed)
        // The markers read what the explore update set (`UpdateSelectedTargetMarker` 0x00712700 at 0x007130B5,
        // before `UpdateInteractionMarkers` 0x0070D340 at 0x007130EC). The floaty layer's update is the interface's
        // (`FloatyLayer::Update` 0x0063E5B0, in `UpdateGUI`). `UpdateGUI` 0x005D5460 runs no floaty pass in the
        // loading mode: the requests wait, nothing is made, removed or batched.
        .add_systems(
            Update,
            take_requests
                .pipe(update)
                .run_if(crate::modes::mode_is(paragon_core::gui::GameMode::floaty_layer_updates))
                .in_set(FloatyUpdate)
                .in_set(crate::frame::InterfacePhase::Views)
                .after(crate::frame::ModeUpdateSet),
        );
}

/// The apr_base heights the stats floaties have read, by appearance and whether a woman's.
#[derive(Default)]
struct Names {
    heights: std::cell::RefCell<HashMap<(i32, bool), Option<f32>>>,
}

/// The scripts' floaty requests taken for [`update`] in a frame it has a camera to make them in (else they wait).
/// Drained every frame, nearly always empty.
fn take_requests(
    mut interface: ResMut<paragon_core::gui::Interface>,
    cameras: Query<&Camera, With<PathCamera>>,
) -> Option<Vec<paragon_core::gui::FloatyRequest>> {
    let camera = cameras.iter().find(|c| c.is_active)?;
    camera.physical_viewport_size()?;
    if interface.floaties.is_empty() {
        return Some(Vec::new());
    }
    Some(std::mem::take(&mut interface.floaties))
}

/// The frame's floaties: the scripts' requests ([`take_requests`]), the markers, the barks, then the layer's pass and
/// its lists to the tree for the movie (gui.rs `drive`). The rules are read, not written: the layer is this system's
/// own.
fn update(
    In(requests): In<Option<Vec<paragon_core::gui::FloatyRequest>>>,
    time: Res<Time>,
    mut layer: Local<Layer>,
    world: &World,
    tree: Res<SharedTree>,
    install: Res<Install>,
    talks: Res<Talks>,
    glow: Res<ObjectGlow>,
    game_camera: Res<crate::camera::GameCamera>,
    cameras: Query<(&Camera, &GlobalTransform), With<PathCamera>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut barks: MessageReader<crate::conversation::dialogue::barks::BarkText>,
    cutoff: Res<crate::camera::cutoff::Cutoff>,
    (ground, rooms): (
        Option<Res<crate::movement::ground::Ground>>,
        Res<crate::world::rooms::RoomVisibility>,
    ),
    mut names: Local<Names>,
) {
    let (ready, stage, generation, variant_generations, options, scene_up, ui_mode) = {
        let t = tree.lock();
        let options = t.options.floaty_choices();
        (
            t.floaty_ready,
            t.floaty_stage,
            t.floaty_generation,
            t.floaty_variant_generations,
            options,
            t.screen_open("floatylayer"),
            t.controller.ui_mode(),
        )
    };
    layer.sync_generation(generation);
    layer.sync_variant_generations(variant_generations);
    layer.set_active_mode(ui_mode);
    // Taken where the camera below is found: none, and the requests wait.
    let Some(requests) = requests else {
        return;
    };
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let Some(size) = camera.physical_viewport_size() else {
        return;
    };
    let size = size.as_vec2();
    // Without a window the viewport is the back buffer.
    let render_res = world
        .get_resource::<crate::render::render_scale::RenderResolution>()
        .copied();
    let back_buffer = windows.single().map_or(size, |w| {
        let (bw, bh) = render_res.map_or_else(|| (w.physical_width(), w.physical_height()), |r| r.effective_size(w));
        Vec2::new(bw as f32, bh as f32)
    });
    let level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, GlobalTransform::affine);
    // The view's four sides: through the eye and the picture's corners (0x006961D6-0x006963F7).
    let corners: Vec<Vec3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .filter_map(|&(x, y)| camera.ndc_to_world(eye, Vec3::new(x, y, 0.5)))
        .collect();
    let inside = eye.translation() + *eye.forward() * 10.0;
    let planes = if corners.len() == 4 {
        (0..4)
            .map(|i| {
                let (n, d) = plane(eye.translation(), corners[i], corners[(i + 1) % 4], inside);
                (n.core(), d)
            })
            .collect()
    } else {
        Vec::new()
    };
    let view = View {
        camera: camera.clone(),
        eye: *eye,
        planes,
        size,
        back_buffer,
        level,
        stage,
        // The controller's focus and pivot offset, slots 0x30 and 0x34, called at 0x006961F0 and 0x006961E0.
        pivot: game_camera
            .eye_and_focus()
            .map(|(_, focus)| focus + Vec3::Z * game_camera.controller.pivot_height(&game_camera.rig)), // 0x006961E0
    };
    let names = &mut *names;
    let w = rules::rules(world);
    let controlled = paragon_core::game::party::selection::controlled(w.party_state());
    let members = paragon_core::game::party::membership::members(w);
    let area = w.place(controlled).or_else(|| w.place(w.hero())).map(|o| o.area);
    let frame = Frame {
        w,
        view: &view,
        tactical: game_camera.controller.is_tactical_view(),
        members,
        area,
        talks: &talks,
        install: &install.0,
        data: InstallData::new(&install.0, None),
        heights: &names.heights,
        room_level: cutoff.rooms(),
        ground: ground.as_deref(),
        rooms: &rooms,
    };
    let selected_target = world
        .get_resource::<paragon_core::input::InputState>()
        .and_then(|i| i.explore.selected_target);
    layer.set_console_target(selected_target);
    // The layer's scene shown (`ShowScene(0x2F)` by `ShowHud` 0x00606CA0, or its open): its `OnShow` (0x00725200).
    layer.scene_shown(scene_up, &frame, options.plot_assist);
    layer.requests_taken(&frame, &options, requests);
    // The explore update gives every object's marker its call, `UpdateInteractionMarkers` 0x0070D340 at 0x007130EC,
    // with the highlight key's `IsDown`; each reads its highlighted byte (+0x42D), which the pick set (controls.rs
    // `update_cursor`, `UpdateHighlightedObject` 0x0070D6E0 at 0x00713071).
    layer.markers(&frame, glow.key, &options); // 0x0070D340 at 0x007130EC
    // The barks' lines (`CAmbientDialogManager::PlayLine` 0x006FE4A0), each line's end (`Update` 0x006FF570) and the
    // ended barks' (`EndEntry` 0x006FF020), as the barks tell them.
    for told in barks.read() {
        match told {
            crate::conversation::dialogue::barks::BarkText::Show {
                bark,
                speaker,
                has_voice,
                text,
            } => layer.play_line(&frame, bark.to_bits(), *has_voice, options.subtitles, *speaker, text),
            crate::conversation::dialogue::barks::BarkText::Remove(bark) => layer.end_line(bark.to_bits()),
        }
    }
    if !ready {
        return;
    }
    // `FloatyLayer::Update` (0x0063E5B0) advances on `worldTimer->GetDeltaSeconds()`, which freezes whenever the
    // world clocks are stopped (pause or `GameMode::Cutscene`).
    let mut batch = layer.pass(floaty_step_dt(w, time.delta_secs()), &FrameScene(&frame));
    layer.update_console_capsule(selected_target, &frame, &mut batch);
    if !batch.is_empty() {
        tree.lock().floaty_mut(ui_mode).append(batch);
    }
}

fn floaty_step_dt(world: &paragon_core::world::World, frame_dt: f32) -> f32 {
    if world.world_clocks_stopped() { 0.0 } else { frame_dt }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::floaty::Choices;

    /// 0x006960C0's planes are the view's sides, each through the frustum's apex and two neighbouring corners (the
    /// `Cross` / `SetFromPointNormal` pairs 0x00696287-0x0069639B): the plane holds the three points, and its facing
    /// does not move where a line crosses it.
    #[test]
    fn get_offscreen_indicator_position_0x006960c0_a_side_holds_the_eye_and_two_corners() {
        let (eye, a, b) = (Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, 1.0));
        let (n, d) = plane(eye, a, b, Vec3::new(0.0, 0.0, 10.0));
        for p in [eye, a, b] {
            assert!((n.dot(p) + d).abs() < 1e-6, "{p:?}");
        }
        assert!(n.dot(Vec3::new(0.0, 0.0, 10.0)) + d >= 0.0, "faced toward the inside");
        let flipped = [((-n).core(), -d)];
        let faced = [(n.core(), d)];
        let (from, to) = (
            paragon_core::math::Vec3::new(0.0, 0.0, 1.0),
            paragon_core::math::Vec3::new(0.0, 4.0, 1.0),
        );
        let hit = edge_crossing(from, to, &faced);
        assert!(hit.is_some(), "the line crosses the side y = z");
        assert_eq!(hit, edge_crossing(from, to, &flipped));
    }

    /// 0x006960C0 sums the controller's slots 0x30 and 0x34 (focus and pivot offset): the line starts at the pivot when
    /// there is a controller; without one (the free camera) it starts a metre ahead of the eye.
    #[test]
    fn the_arrow_starts_from_the_controllers_pivot() {
        use bevy::camera::CameraProjection;

        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection {
            fov: 1.0,
            aspect_ratio: 4.0 / 3.0,
            near: 0.1,
            ..default()
        }
        .get_clip_from_view();
        // The eye at the origin looking down -z, the level's axes Bevy's, and one side of the view: x = 1, its inside
        // toward -x.
        let view = |pivot| View {
            camera: camera.clone(),
            eye: GlobalTransform::IDENTITY,
            planes: vec![(paragon_core::math::Vec3::new(-1.0, 0.0, 0.0), 1.0)],
            size: Vec2::new(800.0, 600.0),
            back_buffer: Vec2::new(800.0, 600.0),
            level: bevy::math::Affine3A::IDENTITY,
            stage: None,
            pivot,
        };
        let pixel = |v: &View, at: Vec3| {
            let (p, _) = v.pixel(at).expect("the point projects");
            (p.x as i32, p.y as i32)
        };
        let target = Vec3::new(3.0, 0.0, -10.0);
        // From the pivot (0, 0, -10) the line to the place crosses the side at (1, 0, -10).
        let pivoted = view(Some(Vec3::new(0.0, 0.0, -10.0)));
        assert_eq!(
            pivoted
                .get_offscreen_indicator_position(target)
                .map(|(x, y, _)| (x as i32, y as i32))
                .unwrap(),
            pixel(&pivoted, Vec3::new(1.0, 0.0, -10.0))
        );
        // With no controller, from (0, 0, -1), a metre down the look: it crosses at (1, 0, -4), another pixel.
        let free = view(None);
        assert_eq!(
            free.get_offscreen_indicator_position(target)
                .map(|(x, y, _)| (x as i32, y as i32))
                .unwrap(),
            pixel(&free, Vec3::new(1.0, 0.0, -4.0))
        );
        assert_ne!(
            pixel(&free, Vec3::new(1.0, 0.0, -4.0)),
            pixel(&free, Vec3::new(1.0, 0.0, -10.0))
        );
    }

    /// Offscreen indicator positions are sent to `floatylayer.gfx` in stage coordinates (`WorldToStage`), not raw
    /// physical back-buffer pixels: on a 2x HiDPI window (`2560x1600` back buffer, `1280x800` Flash stage), a party
    /// member in the lower-right quadrant must map inside `0..1280 x 0..800` rather than overflowing the stage.
    #[test]
    fn offscreen_indicator_position_scales_physical_pixels_to_floaty_stage() {
        use bevy::camera::CameraProjection;

        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection {
            fov: 1.0,
            aspect_ratio: 16.0 / 10.0,
            near: 0.1,
            ..default()
        }
        .get_clip_from_view();
        let eye = GlobalTransform::IDENTITY;
        let corners: Vec<Vec3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .filter_map(|&(x, y)| camera.ndc_to_world(&eye, Vec3::new(x, y, 0.5)))
            .collect();
        let inside = Vec3::new(0.0, 0.0, -10.0);
        let planes = (0..4)
            .map(|i| {
                let (n, d) = plane(Vec3::ZERO, corners[i], corners[(i + 1) % 4], inside);
                (n.core(), d)
            })
            .collect();
        let view = View {
            camera,
            eye,
            planes,
            size: Vec2::new(2560.0, 1600.0),
            back_buffer: Vec2::new(2560.0, 1600.0),
            level: bevy::math::Affine3A::IDENTITY,
            stage: Some((1280.0, 800.0)),
            pivot: Some(Vec3::new(0.0, 0.0, -10.0)),
        };

        // On-screen point in the lower-right quadrant (raw physical pixels > 1280x800, stage coords inside 1280x800).
        let on_screen = Vec3::new(2.0, -1.5, -10.0);
        let (raw, front) = view.pixel(on_screen).expect("projects");
        assert!(front);
        assert!(
            raw.x > 1280.0 && raw.y > 800.0,
            "raw physical pixel overflows 1280x800: {raw:?}"
        );
        let (sx, sy, _) = view.get_offscreen_indicator_position(on_screen).unwrap();
        let (sx, sy) = (sx as i32, sy as i32);
        assert_eq!((sx, sy), ((raw.x * 0.5) as i32, (raw.y * 0.5) as i32));
        assert!(
            sx > 640 && sx < 1280 && sy > 400 && sy < 800,
            "stage coords inside viewport: ({sx}, {sy})"
        );

        // Off-screen point far to the right: edge crossing projects to the right edge of the stage (x ≈ 1280), not 2560.
        let off_right = Vec3::new(40.0, 0.0, -10.0);
        let (rx, ry, _) = view.get_offscreen_indicator_position(off_right).unwrap();
        let (rx, ry) = (rx as i32, ry as i32);
        assert!((rx - 1280).abs() <= 1, "right edge in stage coords: rx={rx}");
        assert!((ry - 400).abs() <= 1, "vertical midpoint in stage coords: ry={ry}");
    }

    struct TestFrame {
        w: paragon_core::world::World,
        members: Vec<u32>,
        area: u32,
    }

    impl paragon_core::gui::floaty::Frame for TestFrame {
        fn world(&self) -> &paragon_core::world::World {
            &self.w
        }
        fn members(&self) -> &[u32] {
            &self.members
        }
        fn area(&self) -> Option<u32> {
            Some(self.area)
        }
        fn data(&self) -> &dyn paragon_core::world::game::Data {
            &paragon_core::game::NO_TABLES
        }
        fn tactical(&self) -> bool {
            false
        }
        fn name(&self, owner: &paragon_core::world::state::object::Object) -> String {
            format!("Demon {}", owner.id)
        }
        fn project(&self, at: paragon_core::math::Vec3, indicator: bool) -> Option<(f32, f32, bool)> {
            if indicator {
                Some((100.0, 200.0, true))
            } else {
                Some((at.x * 100.0 + 300.0, at.y * 100.0 + 200.0, true))
            }
        }
        fn distance(&self, _at: paragon_core::math::Vec3) -> f32 {
            10.0
        }
        fn on_screen(&self, _at: paragon_core::math::Vec3) -> bool {
            false
        }
        fn eye(&self) -> paragon_core::math::Vec3 {
            paragon_core::math::Vec3::ZERO
        }
        fn room_level(&self) -> bool {
            false
        }
        fn room_of(&self, _object: u32) -> Option<i32> {
            None
        }
        fn room_state(&self, _room: i32) -> Option<paragon_core::world::rooms::RoomSeen> {
            None
        }
        fn ray_clear(&self, _from: paragon_core::math::Vec3, _to: paragon_core::math::Vec3, _mask: u32) -> bool {
            true
        }
        fn apr_base_height(&self, _appearance: i32, _female: bool) -> Option<f32> {
            Some(1.8)
        }
    }

    fn test_frame_with_hovered_enemy_and_party() -> (TestFrame, u32, u32) {
        use paragon_core::game::cast::SubActionProgress;
        use paragon_core::world::state::object::ObjectType;

        let mut w = paragon_core::world::World::default();
        let hero = w.hero();
        let area = w.add(
            ObjectType::Area,
            "area",
            "",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        w.put_in_area(hero, area);
        *w.layout_origin_mut() = Some(paragon_core::math::Vec3::ZERO);
        let enemy = w.add(
            ObjectType::Creature,
            "bhm600cr_demon",
            "",
            area,
            paragon_core::math::Vec3::new(5.0, 0.0, 0.0),
        );
        for id in [hero, enemy] {
            let mut f = paragon_core::scripting::delivery::functions(&mut w);
            paragon_core::world::objects::scene::set_visible(&mut f.game, id, true, 0.0);
            w.store_property(
                id,
                paragon_core::game::combat::HEALTH,
                paragon_core::world::properties::PropertyValue::Base,
                100.0,
            );
            w.store_property(
                id,
                paragon_core::game::combat::HEALTH,
                paragon_core::world::properties::PropertyValue::Current,
                80.0,
            );
            w.activity_mut(id).unwrap().active = true;
            w.model_state_mut(id).unwrap().shown_in_room = true;
            w.standing_mut(id).unwrap().interaction.interactive = true;
            w.creature_mut(id).unwrap().seen_by_party = true;
        }
        w.slice_mut().set_client_pass([(hero, Some(0.1)), (enemy, Some(0.1))]);
        w.model_state_mut(enemy).unwrap().highlighted = true;
        w.creature_mut(enemy).unwrap().cursor_targeted = true;
        let hero_entity = w.entity_of(hero).unwrap();
        *w.ecs_mut().get_mut::<SubActionProgress>(hero_entity).unwrap() = SubActionProgress {
            kind: 7,
            value: 0.4,
            held: false,
        };

        (
            TestFrame {
                w,
                members: vec![hero],
                area,
            },
            hero,
            enemy,
        )
    }

    /// Root Cause 1: after `CloseHud` drops `floatylayer` (e.g. entering dialogue with the Rage Demon
    /// right before combat), `Tree::floaty_removed` bumps `floaty_generation`; `Layer::sync_generation`
    /// resets the host layer so the recreated movie receives fresh `BatchCreateIDs` for the still-hovered
    /// enemy's `FloatyStats`, party offscreen arrows, and active action bars.
    #[test]
    fn sync_generation_recreates_stats_arrows_and_bars_after_floatylayer_close() {
        let (frame, _hero, _enemy) = test_frame_with_hovered_enemy_and_party();
        let options = Choices::default();
        let mut tree = paragon_core::gui::tree::Tree::default();
        let mut layer = Layer::default();

        // Initial explore frames: create stats + bar + arrow, then send show/update/stats.
        assert!(!layer.sync_generation(tree.floaty_generation));
        layer.markers(&frame, false, &options);
        let first_create = layer.pass(0.016, &FrameScene(&frame));
        let first_arrays = first_create.arrays();
        assert!(
            first_arrays.iter().any(|(p, _)| *p == "FloatyLayer.BatchCreateIDs"),
            "initial frame creates stats/arrow/bar floaties"
        );
        let Some((_, BatchArray::Numbers(symbols))) = first_arrays
            .iter()
            .find(|(p, _)| *p == "FloatyLayer.BatchCreateSymbolIDs")
        else {
            panic!("missing BatchCreateSymbolIDs");
        };
        // Symbols: 0 = Stats, 3 = ActionBar, 4 = Offscreen.
        assert!(symbols.contains(&0.0), "stats floaty created: {symbols:?}");
        assert!(symbols.contains(&3.0), "action bar floaty created: {symbols:?}");
        assert!(symbols.contains(&4.0), "offscreen arrow floaty created: {symbols:?}");

        let first_update = layer.pass(0.016, &FrameScene(&frame));
        assert!(
            first_update
                .arrays()
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchUpdateStatsIDs"),
            "second frame sends stats update"
        );

        // Simulate CloseHud dropping floatylayer.gfx while the enemy stays hovered/targeted.
        tree.floaty_ready = true;
        tree.floaty_stage = Some((1280.0, 720.0));
        tree.floaty_removed();
        assert!(!tree.floaty_ready);
        assert_eq!(tree.floaty_generation, 1);

        // Next update sees the new generation and resets `Layer`.
        assert!(layer.sync_generation(tree.floaty_generation));
        assert!(!layer.sync_generation(tree.floaty_generation));

        // Same hovered/targeted enemy, party member, and action bar are recreated for the fresh movie.
        layer.markers(&frame, false, &options);
        let recreated = layer.pass(0.016, &FrameScene(&frame));
        let recreated_arrays = recreated.arrays();
        let Some((_, BatchArray::Numbers(new_symbols))) = recreated_arrays
            .iter()
            .find(|(p, _)| *p == "FloatyLayer.BatchCreateSymbolIDs")
        else {
            panic!("missing BatchCreateSymbolIDs after floatylayer recreate");
        };
        assert!(new_symbols.contains(&0.0), "stats floaty recreated: {new_symbols:?}");
        assert!(new_symbols.contains(&3.0), "action bar recreated: {new_symbols:?}");
        assert!(new_symbols.contains(&4.0), "offscreen arrow recreated: {new_symbols:?}");

        // And the following frame delivers Show + UpdateStats for the recreated floaty.
        let follow_up = layer.pass(0.016, &FrameScene(&frame));
        let follow_up_arrays = follow_up.arrays();
        assert!(
            follow_up_arrays.iter().any(|(p, _)| *p == "FloatyLayer.BatchShowIDs"),
            "follow-up frame shows recreated floaties"
        );
        assert!(
            follow_up_arrays
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchUpdateStatsIDs"),
            "follow-up frame updates stats for recreated enemy floaty"
        );
    }

    /// Root Cause 1: when `floatylayer` is hidden (`Tree::floaty_hidden`), `floaty_ready` becomes false
    /// so `layer.pass()` pauses until delivery resumes, ensuring `Create` and `UpdateStats` never
    /// collapse into a single merged `Batch` in `tree.floaty`.
    #[test]
    fn hidden_pauses_pass_so_create_and_update_never_collapse() {
        let (frame, _hero, _enemy) = test_frame_with_hovered_enemy_and_party();
        let options = Choices::default();
        let mut tree = paragon_core::gui::tree::Tree {
            floaty_ready: true,
            ..Default::default()
        };
        let mut layer = Layer::default();

        // Hide floatylayer (e.g. Inventory opened).
        tree.floaty_hidden();
        assert!(!tree.floaty_ready);
        assert_eq!(tree.floaty_generation, 0);

        // Multiple frames while hidden: `markers` queues creates in `layer`, but `!ready` skips `layer.pass()`.
        for _ in 0..3 {
            layer.markers(&frame, false, &options);
            if tree.floaty_ready {
                let batch = layer.pass(0.016, &FrameScene(&frame));
                tree.floaty_mut(paragon_core::gui::controller::UiMode::Pc).append(batch);
            }
        }
        assert!(
            tree.floaty_mut(paragon_core::gui::controller::UiMode::Pc).is_empty(),
            "no batches accumulated while hidden"
        );

        // Movie becomes visible again and resumes delivery (`floaty_ready = true`).
        tree.floaty_ready = true;
        layer.markers(&frame, false, &options);
        let frame1 = layer.pass(0.016, &FrameScene(&frame));
        let frame1_arrays = frame1.arrays();
        assert!(
            frame1_arrays.iter().any(|(p, _)| *p == "FloatyLayer.BatchCreateIDs"),
            "first resumed frame sends Create"
        );
        assert!(
            !frame1_arrays
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchUpdateStatsIDs"),
            "first resumed frame must not collapse UpdateStats into the Create batch"
        );

        let frame2 = layer.pass(0.016, &FrameScene(&frame));
        assert!(
            frame2
                .arrays()
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchUpdateStatsIDs"),
            "second resumed frame sends UpdateStats cleanly"
        );
    }

    #[test]
    fn floaty_step_dt_freezes_when_world_clocks_are_stopped() {
        let mut world = paragon_core::world::World::default();
        assert_eq!(floaty_step_dt(&world, 0.05), 0.05);

        world.set_paused(true, false);
        assert_eq!(floaty_step_dt(&world, 0.05), 0.0);
        world.set_paused(false, false);
        assert_eq!(floaty_step_dt(&world, 0.05), 0.05);

        // Cutscene holds world clocks (`GameModeCutscene::Enter` -> `SetWorldClocksStopped(true)`).
        world.clock_mut().set_world_clocks_stopped(true);
        assert_eq!(floaty_step_dt(&world, 0.05), 0.0);
    }

    #[test]
    fn dormant_floaty_variant_reset_isolates_pc_and_console_layers() {
        use paragon_core::gui::controller::UiMode;

        let (frame, _hero, _enemy) = test_frame_with_hovered_enemy_and_party();
        let options = Choices::default();
        let mut tree = paragon_core::gui::tree::Tree::default();
        let mut layer = Layer::default();

        // Populate PC floatylayer.
        layer.set_active_mode(UiMode::Pc);
        layer.markers(&frame, false, &options);
        let pc_create = layer.pass(0.016, &FrameScene(&frame));
        assert!(
            pc_create
                .arrays()
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchCreateIDs")
        );

        // First switch to Console resets only the Console variant while PC stays dormant.
        tree.floaty_variant_reset(UiMode::Console);
        layer.sync_variant_generations(tree.floaty_variant_generations);
        layer.set_active_mode(UiMode::Console);
        layer.markers(&frame, false, &options);
        let console_create = layer.pass(0.016, &FrameScene(&frame));
        assert!(
            console_create
                .arrays()
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchCreateIDs"),
            "fresh console layer creates its own floaties"
        );

        // Switching back to dormant PC resumes with updates (not duplicate creates).
        layer.set_active_mode(UiMode::Pc);
        layer.markers(&frame, false, &options);
        let pc_resume = layer.pass(0.016, &FrameScene(&frame));
        let pc_resume_arrays = pc_resume.arrays();
        assert!(
            !pc_resume_arrays.iter().any(|(p, _)| *p == "FloatyLayer.BatchCreateIDs"),
            "dormant PC layer preserves live clip IDs across console round-trip"
        );
        assert!(
            pc_resume_arrays
                .iter()
                .any(|(p, _)| *p == "FloatyLayer.BatchUpdateStatsIDs"),
            "dormant PC layer immediately updates its existing floaties"
        );
    }
}
