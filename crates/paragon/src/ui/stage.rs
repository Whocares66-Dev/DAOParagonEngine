//! The stage behind character creation's movies (issue #17): a real area, `char_stage` (layout oth999d, the module's
//! SharedCharacterStage, which the party picker shares), seen by the game camera while the creation screen is up, with the
//! hero's figure on it. lib-agent-2's reading of GUIPaperdoll in its chargen mode (the paperdoll is put in mode 1, which
//! drives the game camera over that area instead of a scene of its own; notes cgstage-scene and cgstage-figure, DAOLib
//! dev/CHARGEN.md and dev/GUI.md):
//!
//! - The camera has two presets (UpdateCamera, 0x007B38A0): 0, the whole body, for every page but the appearance one, and 1,
//!   the head, for that page (`Paperdoll.SetCameraPreset`). Vertical field of view 45 degrees, looking along -y and 10 degrees
//!   down. Preset 0 is 2.52 m from the figure's middle (1.9 m high) and 0.7 m to the right of it, so the figure stands left of
//!   the middle (the panel is on the right); preset 1 is the head bone's place and (-0.19, +0.640, +0.063). The first is set
//!   at once; a switch is the paperdoll's own blend, not the rig's eased one (`PaperdollCamera`): UpdateCamera gives the rig
//!   its place and orientation with 0 seconds, and `Update` (0x007B4BB0) moves the current place to the target each frame
//!   by `Vector3::Lerp` and `Quaternion::Slerp` at the fraction elapsed / (`cameraBlendExtraSeconds` + 4.0), the extra being
//!   0 (0x00C38AEC, read twice, never written), into 0x170/0x1A0, which it hands to `CameraRig::SetPosition` and
//!   `SetOrientation` (0 seconds each, `paragon_core::camera_rig::Rig`). The lerp is from the current place, not the start,
//!   so the camera speeds up (its own curve, kept), and past 4 s it snaps to the target. In the head preset the drag's second
//!   number pitches the camera about the head (0x007B2430).
//! - The figure is a creature of its own (tag "paperdoll"), made as the hero's looks stand (race, gender, class and
//!   background rebuild it whole: the scripts' events change the hero, `character::hero_look` reads it), at the waypoint
//!   `char_chargen`. Its turn at first is `Quaternion::FromYawPitchRoll` (0x004EE200: about +z, then +x, then +y, each
//!   axis-angle by 0x004CBC40, multiplied by 0x004CB640) of the waypoint's +0x130, +0x134 and +0x138 taken as degrees
//!   (Setup 0x007BB890, at 0x007BB9D6). Those are the object's orientation, its facing as a vector (DAOLib
//!   dev/ANIMATION.md: ToAngle of +0x130 is a creature's facing), (-0.5, 0.866, 0) for the waypoint's turn of 30 degrees:
//!   so the figure stands turned half a degree, not 30, and faces the camera. The turn buttons turn it 25 degrees a
//!   second, a drag by 0.8 of a pixel a degree, each after that first turn (`Rc = Rc * YPR(...)`); the camera stays. It stands in its pause (animation 1), with a twitch (640 to 644) each 10 to 49 seconds,
//!   none in the head preset, and no look-at.
//! - The intro cutscene `sp_module_start` plays before creation is not played here: creation opens at New Game and the cutscene
//!   is ended as it opens (the game plays it first; the end of it is what opens the screen there).
//!
//! The directions are the exe's: the buttons' (0x007B2310, 0x007B23A0), the drag's yaw (negated first float) and the pitch (the second
//! float added as it comes, about the camera's x axis; `Quaternion::FromAxisAngle` 0x004CBC40 is the usual half-angle form), and the
//! movies send the mouse's change times -0.8 for both. A waypoint's +0x130 is its orientation quaternion's y axis
//! (`CCObject::ReadFields` 0x0069AAD0 at 0x0069AC72: `Quaternion::GetYAxis` 0x004CBD30 into `SetOrientation`), its turn applied to +y
//! (checked against the picture: vanilla's figure faces the camera at first, and `Paperdoll.RotatePaperdollCamera -60` turns it 60
//! degrees to face the screen's right).

use crate::creature::clipset::ClipSet;
use crate::scripting::ScriptWorld;
use crate::scripting::performer::Performer;
use crate::ui::gui::SharedTree;
use crate::world::level::{AreaToShow, Paperdoll};
use bevy::animation::AnimationPlayer;
use bevy::prelude::*;
use std::time::Duration;

/// The camera's field of view (vertical, degrees) and pitch in character creation (0xC0FD7C, 0xC0FD80).
const FOV: f32 = 45.0;
const PITCH: f32 = -10.0;
/// The whole-body view: the figure's height taken, the factor over the distance that fits it, and the shift to the right.
const HEIGHT: f32 = 1.9;
const FIT: f32 = 1.1;
const SHIFT: f32 = 0.7;
/// The head view's offsets, from the head's place: along the camera's way back, to the right, and up.
const HEAD_BACK: f32 = 0.65;
const HEAD_RIGHT: f32 = 0.19;
const HEAD_UP: f32 = -0.05;
/// A switch of preset blends over `cameraBlendExtraSeconds` (0x00C38AEC: 0, never written) + 4.0 seconds (0x007B4BB0).
const BLEND: f32 = 4.0;
/// The camera's pitch limits in the drag, degrees (0x007B2430).
const PITCH_MIN: f32 = -60.0;
const PITCH_MAX: f32 = 10.0;
/// The turn buttons' speed, degrees a second, and a drag's degrees per pixel of the movie.
const TURN_SPEED: f32 = 25.0;
const DRAG: f32 = 0.8;
/// The waypoint `char_chargen`: the figure's mark and its turn (the area's own are read where they can be).
const MARK: Vec3 = Vec3::new(-2.363824, -2.653543, 0.900991);
const MARK_TURN: Quat = Quat::from_xyzw(0.0, 0.0, 0.258819, 0.965926);

/// The paperdoll's first turn from its waypoint's (Setup, 0x007BB9D6): `Quaternion::FromYawPitchRoll` (0x004EE200) of the
/// waypoint's orientation, its facing as a vector (+0x130, the model's +y turned), taken as yaw, pitch and roll in degrees.
pub fn first_turn(waypoint: Quat) -> Quat {
    let [yaw, pitch, roll] = (waypoint * Vec3::Y).to_array().map(f32::to_radians);
    Quat::from_euler(EulerRot::ZXY, yaw, pitch, roll)
}

/// The camera's orientation for a pitch (degrees): yaw 180 about z, then the pitch about x (`yawDegrees` 0xC0FD84,
/// `pitchDegrees` 0xC0FD80; `Quaternion::FromYawPitchRoll` 0x004EE200). It looks along (0, -cos, sin) in the game's frame.
fn camera_orientation(pitch: f32) -> Quat {
    Quat::from_rotation_z(180f32.to_radians()) * Quat::from_rotation_x(pitch.to_radians())
}

/// What `UpdateCamera` (0x007B38A0) works out for a preset: the place and the orientation the camera is going to
/// (this+0x180, 0x1B0), and the point it turns about in the drag (this+0x190: the head's place in preset 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    place: Vec3,
    orientation: Quat,
    pivot: Vec3,
}

/// The targets of a preset (`UpdateCamera`): preset 0 is the figure's middle (half `HEIGHT` up) drawn back by the distance that
/// fits the height (`FIT` over the fit, from the field of view) and shifted `SHIFT` to the right; preset 1 is the head's
/// place, `HEAD_UP` up, `HEAD_BACK` back and `HEAD_RIGHT` to the right. The pitch is `PITCH` at each call.
fn target_of(mark: Vec3, preset: u8, head: Option<Vec3>) -> Target {
    let orientation = camera_orientation(PITCH);
    let forward = orientation * Vec3::Y;
    let right = orientation * Vec3::X;
    if preset == 0 {
        let middle = mark + Vec3::Z * (HEIGHT / 2.0);
        let distance = FIT * (HEIGHT / 2.0) / (FOV.to_radians() / 2.0).tan();
        Target {
            place: middle - forward * distance + right * SHIFT,
            orientation,
            pivot: middle,
        }
    } else {
        let head = head.unwrap_or(mark + Vec3::Z * 1.6);
        Target {
            place: head + Vec3::Z * HEAD_UP - forward * HEAD_BACK + right * HEAD_RIGHT,
            orientation,
            pivot: head,
        }
    }
}

/// The paperdoll's camera: the rig (`CameraRig`, DAOLib core's `camera_rig`) given the place and orientation the paperdoll
/// computes, and the paperdoll's own blend of them (GUIPaperdoll's fields +0x170/+0x1A0 current, +0x180/+0x1B0 target,
/// +0x1C0 blending, +0x1C8 seconds, +0x164 pitch).
#[derive(Clone, Debug, Default)]
struct PaperdollCamera {
    rig: paragon_core::camera_rig::Rig,
    /// The current place and orientation (what the paperdoll hands to the rig), once the first `UpdateCamera` has run.
    current: Option<(Vec3, Quat)>,
    target: Option<Target>,
    /// The seconds of the blend under way (None: not blending).
    blending: Option<f32>,
    /// The camera's pitch (degrees), `PITCH` at each `UpdateCamera`.
    pitch: f32,
}

impl PaperdollCamera {
    /// The rig is given a place and an orientation at once, as the paperdoll does (`SetPosition`, `SetOrientation` with 0 seconds).
    fn put(&mut self, place: Vec3, orientation: Quat) {
        self.rig.set_position([place.x, place.y, place.z, 0.0], 0.0, 0);
        let q = orientation;
        self.rig.set_orientation(
            paragon_core::animation::quat::Quat::from_xyzw(q.x, q.y, q.z, q.w),
            0.0,
            true,
        );
    }

    /// The place the rig holds, and the direction it looks along, in the game's frame.
    fn view(&self) -> (Vec3, Vec3) {
        let (p, q) = (self.rig.place, self.rig.orientation);
        let forward = Quat::from_xyzw(q.x, q.y, q.z, q.w) * Vec3::Y;
        (Vec3::new(p[0], p[1], p[2]), forward)
    }

    /// Part of `GUI::GUIPaperdoll::UpdateCamera`: `UpdateCamera`'s end in the paperdoll's mode 1 (0x007B38A0): the field of view at once; the first call puts the camera
    /// at its target, a later one begins the blend to it (the current place stays); the pitch is back at `PITCH`.
    fn set_camera_target(&mut self, target: Target) {
        self.pitch = PITCH;
        self.rig.set_fov(FOV, 0.0, 0);
        self.target = Some(target);
        if self.current.is_none() {
            self.current = Some((target.place, target.orientation));
            self.blending = None;
            self.put(target.place, target.orientation);
        } else {
            self.blending = Some(0.0);
        }
    }

    /// The first call's state again, as the creation screen opens.
    fn reset(&mut self) {
        *self = Self::default();
    }

    /// The blend's step (`Update`, 0x007B4BB0): nothing when the current place is within 1e-3 m of the target; else the seconds
    /// gain `dt`, and up to `BLEND` the current place and orientation go to the fraction elapsed / `BLEND` of the way to the
    /// target from where they are; past it they are the target and the blend ends.
    fn update(&mut self, dt: f32) {
        let (Some(target), Some(elapsed), Some((place, orientation))) = (self.target, self.blending, self.current)
        else {
            return;
        };
        if place.distance_squared(target.place) < 1e-6 {
            return;
        }
        let elapsed = elapsed + dt;
        let next = if elapsed <= BLEND {
            let fraction = elapsed / BLEND;
            self.blending = Some(elapsed);
            (
                place.lerp(target.place, fraction),
                orientation.slerp(target.orientation, fraction),
            )
        } else {
            self.blending = None;
            (target.place, target.orientation)
        };
        self.current = Some(next);
        self.put(next.0, next.1);
    }

    /// The drag's pitch (`HandleMessage_RotatePaperdollCamera`, 0x007B2430): a blend under way ends and the rig is given the
    /// target; in the head preset (and only there) the pitch changes by `delta` degrees held between `PITCH_MIN` and
    /// `PITCH_MAX`, and the current orientation turns by it about its own right, the current place about the head, and the
    /// rig is given those.
    fn rotate(&mut self, preset: u8, delta: f32) {
        if self.blending.take().is_some()
            && let Some(target) = self.target
        {
            self.put(target.place, target.orientation);
        }
        let (Some((place, orientation)), 1) = (self.current, preset) else {
            return;
        };
        let delta = delta.clamp(PITCH_MIN - self.pitch, PITCH_MAX - self.pitch);
        self.pitch += delta;
        let turn = Quat::from_axis_angle((orientation * Vec3::X).normalize(), delta.to_radians());
        let pivot = self.target.map_or(place, |t| t.pivot);
        let next = (pivot + turn * (place - pivot), turn * orientation);
        self.current = Some(next);
        self.put(next.0, next.1);
    }
}

/// The stage's state: the camera's preset and its blend, the figure's turn, its twitch.
#[derive(Resource)]
pub struct Stage {
    /// 0 the whole body, 1 the head (`Paperdoll.CameraMode`).
    pub preset: u8,
    /// The camera over the stage.
    camera: PaperdollCamera,
    /// `UpdateCamera` is due: a `Paperdoll.SetCameraPreset` came, or the screen has just opened.
    recamera: bool,
    /// A `Paperdoll.UpdatePortrait` came (0x007BC6C0) and the portrait studio has not answered it yet.
    pub(crate) reportrait: bool,
    /// The figure's turn about the vertical by the buttons and the drag, degrees, after its first turn.
    pub yaw: f32,
    mark: Vec3,
    /// Its first turn (`first_turn`).
    first: Quat,
    /// The creation screen was up last frame.
    was_open: bool,
    /// The seconds to the next twitch.
    twitch_in: f32,
    /// The twitch under way: the seconds left of it.
    twitching: Option<f32>,
    rng: u32,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            preset: 0,
            camera: PaperdollCamera::default(),
            recamera: true,
            reportrait: false,
            yaw: 0.0,
            mark: MARK,
            first: first_turn(MARK_TURN),
            was_open: false,
            twitch_in: 10.0,
            twitching: None,
            rng: 0x2545_F491,
        }
    }
}

impl Stage {
    /// The figure's turn: its first, then the buttons' and the drag's about the vertical.
    pub fn turn(&self) -> Quat {
        self.first * Quat::from_rotation_z(self.yaw.to_radians())
    }

    fn random(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    /// A `Paperdoll.*` message of the movies: the camera's preset, the figure turned by the buttons (a message each frame
    /// they are held, a frame's turn each) or by a drag.
    pub fn message(&mut self, message: &str, dt: f32) -> bool {
        let Some(rest) = message.strip_prefix("Paperdoll.") else {
            return false;
        };
        let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
        let numbers: Vec<f32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
        match name {
            // HandleMessage_SetCameraPresetMessage (0x007B49B0) is `UpdateCamera(preset)` and nothing else.
            "SetCameraPreset" => {
                self.preset = numbers.first().map_or(0.0, |n| *n) as u8;
                self.recamera = true;
            }
            // The handlers 0x007B2310 and 0x007B23A0 turn the orientation by the frame's time x 25 x 0.001 about the vertical, the
            // right one's angle negated, and SetOrientation (0x007B22A0) gives it to the figure's node.
            // `RotatePaperdollLeftMessage` (0x007B2310) turns by the speed (+0x11C, 25) x the frame's time x 0.001 about the
            // vertical, `Right` (0x007B23A0) by the negation: the Left button is the positive turn.
            "RotatePaperdollLeft" => self.yaw += TURN_SPEED * dt,
            "RotatePaperdollRight" => self.yaw -= TURN_SPEED * dt,
            // The movies (inventory, character record and creation: `onMouseDrag`, read from their ActionScript) send the mouse's
            // change in x and then in y, each times -0.8; the engine turns by the negation of the first about the vertical, and
            // the second is the camera's pitch change in degrees (0x007B2430 reads the message's floats at +4 and +8).
            "RotatePaperdollCamera" => {
                self.yaw += -numbers.first().copied().unwrap_or(0.0) * (DRAG / 0.8);
                let pitch = numbers.get(1).copied().unwrap_or(0.0);
                self.camera.rotate(self.preset, pitch);
            }
            // `HandleMessage_UpdatePortraitMessage` (0x007BC6C0) renders the paper creature's portrait again: portrait.rs's
            // studio answers it (`chargen::handle_message_update_portrait_message`).
            "UpdatePortrait" => self.reportrait = true,
            _ => return false,
        }
        true
    }
}

pub struct StagePlugin;

impl Plugin for StagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stage>()
            .add_systems(
                Update,
                (
                    switch_stage,
                    end_intro,
                    keep_figure,
                    hide_wielded,
                    turn_figure,
                    twitch_figure,
                    tell_tree,
                )
                    .chain(),
            )
            .add_systems(PostUpdate, camera.in_set(crate::camera::CameraSystems::Write));
    }
}

fn open(tree: &SharedTree) -> bool {
    tree.0.lock().unwrap().front_end == 1
}

/// The module's shared character stage is switched to while creation or the party picker is up (`0x00707040` sets its byte +0x45C, and
/// leaving clears it), which `CCModule::CurrentArea` (0x005FE470) answers before the controlled creature's area.
fn switch_stage(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>) {
    let up = {
        let tree = tree.0.lock().unwrap();
        tree.front_end == 1 || tree.picker.is_some()
    };
    let area = up
        .then(|| world.0.by_tag("char_stage", 0))
        .flatten()
        .filter(|&a| world.0.get(a).is_some_and(|o| o.kind == paragon_core::ObjectType::Area));
    if world.0.stage_area != area {
        world.0.stage_area = area;
    }
}

/// The intro cutscene ended as creation opens (the game's own ends in the screen's opening).
fn end_intro(tree: Res<SharedTree>, mut cutscenes: ResMut<crate::conversation::cutscene::Cutscenes>) {
    if open(&tree)
        && let Some(playing) = cutscenes.playing.as_mut()
        && !playing.is_line_cut()
        && !playing.clock.ended
    {
        playing.clock.ended = true;
        info!("character creation: the intro cutscene {} ended", playing.name);
    }
}

/// The hero given default_player.utc's race, gender, appearance and equipment, as `CCPlayer::LoadCreatureFromTemplate` gives
/// them (creation's opening, and the reset that makes the hero again, `ResetForCharGen` 0x0069E120).
pub(crate) fn dress_as_default_player(world: &mut paragon_core::World, install: &daolib_sys::Index, hero: u32) {
    let Ok(bytes) = install.read("default_player.utc") else {
        return;
    };
    let gff = daolib_sys::Creature::parse(&bytes).ok();
    let resolved = daolib_sys::Resolved::resolve(install, &bytes).ok();
    // No script runs: the creation screen's figure is dressed, not equipped through the scripts.
    crate::scripting::install_data::with_install_data(world, install, |f| {
        paragon_core::give_template_items(f, hero, "default_player");
        // `CCPlayer::LoadCreatureFromTemplate` ends in `RestoreState` (0x006A8AC0).
        paragon_core::restore_state(f.world, hero);
    });
    if let Some(h) = world.get_mut(hero) {
        if let Some(r) = resolved {
            h.appearance = r.appearance;
            h.state.insert("gender", r.gender);
        }
        if let Some(race) = gff.and_then(|g| g.int(daolib_sys::CreatureInt::Race)) {
            h.state.insert("race", race as i32);
        }
        info!(
            "character creation: the hero as default_player has it: appearance {}, {:?}",
            h.appearance, h.equipped
        );
    }
}

/// The figure as the hero's looks stand: made when they first are, made again when they change.
#[allow(clippy::too_many_arguments)]
fn keep_figure(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::conversation::dialogue::Talks>,
    shown: Res<AreaToShow>,
    mut stage: ResMut<Stage>,
    figures: Query<(Entity, &Paperdoll)>,
    mut commands: Commands,
) {
    let open = open(&tree);
    if open && !stage.was_open {
        // Creation opens: the camera placed at once, the figure at its mark as the waypoint has it.
        stage.camera.reset();
        stage.recamera = true;
        stage.preset = 0;
        let waypoint = shown
            .0
            .as_ref()
            .and_then(|a| a.waypoints.iter().find(|w| w.tag.eq_ignore_ascii_case("char_chargen")));
        if let Some(w) = waypoint {
            stage.mark = w.at;
            stage.yaw = 0.0;
            stage.first = first_turn(w.turn);
        }
        // The creature the screen is given is default_player's: a human man in the common clothes, which the game shows
        // from the first page (the template's race, gender, appearance and equipment).
        let hero = world.0.hero();
        dress_as_default_player(&mut world.0, &install.0, hero);
        // CHARGEN_START, as the screen raises it on opening; each choice after is run as it is made (gui.rs), the
        // scripts changing the hero the paperdoll is made from.
        if let Err(e) = crate::scripting::chargen::chargen_event(
            &mut world,
            &install.0,
            &mut cache,
            Some(&talks),
            crate::scripting::chargen::CHARGEN_START,
            vec![0],
            Vec::new(),
        ) {
            warn!("character creation: {e}");
        }
    }
    stage.was_open = open;
    if !open {
        for (old, _) in &figures {
            commands.entity(old).despawn();
        }
        return;
    }
    let look = crate::creature::character::hero_look(&world.0);
    if figures.iter().next().is_some_and(|(_, f)| f.look == look) {
        return;
    }
    if let Some((old, _)) = figures.iter().next() {
        commands.entity(old).despawn();
    }
    let (appearance, gender) = match &look {
        Some(l) => (l.appearance, l.gender),
        None => install
            .0
            .read("default_player.utc")
            .and_then(|b| daolib_sys::Resolved::resolve(&install.0, &b))
            .map_or((0, 1), |r| (r.appearance, r.gender)),
    };
    info!("character creation: the paperdoll made (appearance {appearance}, gender {gender})");
    // The hero's visual effects the table marks for the paperdoll, worn by the figure (CopyEquipmentToPaperCreature 0x007B8950).
    let held: Vec<i64> = world
        .0
        .get(world.0.hero())
        .map(|h| h.effects.iter().filter_map(crate::render::vfx::visual_of).collect())
        .unwrap_or_default();
    let rows = paragon_core::paperdoll_effect_rows(
        &held,
        |row| install.0.effect_row(row).is_ok_and(|r| r.show_in_paper_doll),
        appearance,
    );
    commands.spawn((
        Paperdoll {
            look,
            appearance,
            gender,
            at: stage.mark,
            turn: stage.turn(),
            drawn: false,
        },
        crate::render::vfx::PaperEffects(rows),
    ));
}

/// The appearance slots whose weapons `SetModelParts3And4Flag` (0x007B2D80) walks: from 3 (`MOV ESI,0x3` at 0x007B2DA7)
/// while below 5 (`CMP ESI,0x5` at 0x007B2DD9).
const HIDDEN_SLOTS: std::ops::Range<i32> = 3..5;

/// `GUIPaperdoll::SetModelParts3And4Flag(false)` (0x007B2D80): the object flag bit 0 cleared of the models wielded in
/// appearance slots 3 and 4, and `Object::OnFlagsChanged` (0x005489A0) then sets every renderable node's hidden flag 0x200
/// (paragon-core's `scene_object`). The exe tests the creature's animation-base flag 2 first (`AnimBaseWield`'s constructor
/// 0x00A66880 sets it, as the head and parts kinds' do; the creation figure is a hero, a parts-kind model, so it is always
/// set). Nothing calls it with true: the weapons are shown again only by the figure made anew.
fn set_model_parts_3_and_4_hidden(wielded: &crate::world::level::Weapons, commands: &mut Commands) {
    for w in wielded.0.iter().filter(|w| HIDDEN_SLOTS.contains(&w.slot)) {
        commands.entity(w.holder).insert(Visibility::Hidden);
    }
}

/// The weapons of a figure just drawn are hidden where the paperdoll's camera mode is the head's, and left shown in the
/// whole body's: `CommandApplyMorph::Execute` (0x007C1390, [`paragon_core::chargen::command_apply_morph_execute`]) calls
/// `SetModelParts3And4Flag(false)` at 0x007C14B5 once the figure is made again, in that mode alone. The command that first
/// makes the creature (0x007C0BF0) comes to the same: in creation it runs `UpdateCamera(1)` in that mode and nothing in
/// the other. A figure standing as the head's preset is taken has them hidden by `UpdateCamera` itself (`camera`).
fn hide_wielded(
    stage: Res<Stage>,
    weapons: Query<
        (&crate::world::level::Weapons, &crate::creature::figure::FigureOf),
        Added<crate::world::level::Weapons>,
    >,
    figures: Query<(), With<Paperdoll>>,
    mut commands: Commands,
) {
    if !paragon_core::chargen::command_apply_morph_execute(i32::from(stage.preset)) {
        return;
    }
    for (wielded, of) in &weapons {
        if figures.get(of.0).is_err() {
            continue;
        }
        set_model_parts_3_and_4_hidden(wielded, &mut commands);
    }
}

/// The figure turned as the buttons and the drag have it.
fn turn_figure(
    stage: Res<Stage>,
    mut figures: Query<(&mut Transform, Option<&mut crate::world::level::Walker>), With<Paperdoll>>,
) {
    for (mut at, walker) in &mut figures {
        at.rotation = stage.turn();
        if let Some(mut walker) = walker {
            walker.facing = at.rotation.to_euler(EulerRot::ZYX).0;
        }
    }
}

/// The idle twitch: row 640 + rand % 5 each 10 to 49 seconds, the pause back at its end; none in the head preset
/// (the paperdoll's update, 0x007B4BB0).
fn twitch_figure(
    time: Res<Time>,
    mut stage: ResMut<Stage>,
    mut figures: Query<(&Performer, &mut AnimationPlayer, &mut ClipSet), With<Paperdoll>>,
) {
    let Ok((performer, mut player, mut transitions)) = figures.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    if let Some(left) = stage.twitching {
        if left - dt <= 0.0 {
            stage.twitching = None;
            transitions
                .play(
                    &mut player,
                    crate::creature::clipset::PAUSE_ROW,
                    performer.pause,
                    crate::creature::clipset::DONE_BLEND,
                )
                .repeat();
        } else {
            stage.twitching = Some(left - dt);
        }
        return;
    }
    if stage.preset == 1 {
        return;
    }
    stage.twitch_in -= dt;
    if stage.twitch_in > 0.0 {
        return;
    }
    stage.twitch_in = 10.0 + (stage.random() % 40) as f32;
    let row = crate::scripting::performer::TWITCHES[(stage.random() % 5) as usize];
    if let Some(&(node, seconds)) = performer.clips.get(&row) {
        // Played with the blend code -2.0 (0x00AFF63C, loaded at 0x007B4C16): a fade over a fifth of the clip.
        let step_ms = i32::try_from(Duration::from_secs_f32(seconds).as_millis()).unwrap_or(i32::MAX);
        let fade_ms = paragon_core::performing::blend_length(step_ms, paragon_core::performing::BLEND_CODE_FIFTH);
        let fade = Duration::from_millis(u64::try_from(fade_ms).unwrap_or(0));
        transitions.play(&mut player, row, node, fade); // 0x007B4C35
        stage.twitching = Some((seconds - 0.2).max(0.1));
    }
}

/// What the movies read of the paperdoll: its camera mode, and the portrait of its creature.
fn tell_tree(
    stage: Res<Stage>,
    tree: Res<SharedTree>,
    names: Res<crate::ui::portrait::PortraitNames>,
    install: Res<crate::world::level::Install>,
    mut tint: Local<Option<i32>>,
) {
    let mut tree = tree.0.lock().unwrap();
    tree.paperdoll.camera_mode = i32::from(stage.preset);
    tree.paperdoll.portrait = names.0.get(&crate::ui::portrait::PAPERDOLL).cloned();
    // The backdrop's frame is the paper creature's PortraitTint, which the Background slider (0x38) writes
    // (SetPortraitBackground 0x007FF450, read back by 0x007FE9A0).
    let own = *tint.get_or_insert_with(|| crate::ui::portrait::tint_of(&install.0, "paperdoll"));
    let moved = crate::ui::portrait::paper_moves(&tree);
    let mut pose = crate::ui::portrait::Pose::DEFAULT;
    pose.tint = own;
    crate::ui::portrait::apply_moves(&mut pose, &moved);
    tree.paperdoll.tint = pose.tint;
}

/// The camera over the stage: `UpdateCamera`'s targets when due, then the paperdoll's blend, given to the rig and the rig's
/// place to the game camera.
#[allow(clippy::too_many_arguments)]
fn camera(
    time: Res<Time>,
    tree: Res<SharedTree>,
    mut stage: ResMut<Stage>,
    figures: Query<Entity, With<Paperdoll>>,
    children: Query<&Children>,
    named: Query<(&Name, &GlobalTransform)>,
    rig: Res<crate::camera::CameraRig>,
    mut pose: ResMut<crate::camera::CameraPose>,
    weapons: Query<(&crate::world::level::Weapons, &crate::creature::figure::FigureOf)>,
    mut commands: Commands,
) {
    if !open(&tree) {
        return;
    }
    if stage.recamera {
        stage.recamera = false;
        // `UpdateCamera` for a preset other than the whole body's ends in `SetModelParts3And4Flag(false)` (0x007B38A0's
        // `preset == 0` else branch): the figure's weapons as they stand are hidden.
        if stage.preset != 0 {
            for (wielded, of) in &weapons {
                if figures.contains(of.0) {
                    set_model_parts_3_and_4_hidden(wielded, &mut commands);
                }
            }
        }
        // The head bone's place in the game's frame (Bevy's (x, y, z) is the game's (x, z, -y)).
        let head = figures.iter().find_map(|figure| {
            children.iter_descendants(figure).find_map(|d| {
                named
                    .get(d)
                    .ok()
                    .filter(|(n, _)| n.as_str().eq_ignore_ascii_case("head"))
                    .map(|(_, t)| {
                        let b = t.translation();
                        Vec3::new(b.x, -b.z, b.y)
                    })
            })
        });
        let target = target_of(stage.mark, stage.preset, head);
        stage.camera.set_camera_target(target);
    }
    stage.camera.update(time.delta_secs());
    if *rig == crate::camera::CameraRig::Creation {
        let (place, forward) = stage.camera.view();
        pose.set(
            Transform::from_translation(crate::coords::to_bevy(place))
                .looking_to(crate::coords::to_bevy(forward), Vec3::Y),
            stage.camera.rig.fov.to_radians(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waypoints_facing_taken_as_degrees_leaves_the_figure_facing_the_camera() {
        // char_chargen's turn of 30 degrees faces (-0.5, 0.866, 0): FromYawPitchRoll(-0.5, 0.866, 0) in degrees.
        let turn = first_turn(MARK_TURN);
        let (yaw, _, _) = turn.to_euler(EulerRot::ZXY);
        assert!((yaw.to_degrees() + 0.5).abs() < 1e-3);
        assert!((turn * Vec3::Y).angle_between(Vec3::Y).to_degrees() < 1.1);
    }

    /// `HandleMessage_RotatePaperdollLeftMessage` 0x007B2310 turns by +angle, `Right` 0x007B23A0 by -angle, about the vertical.
    #[test]
    fn the_left_button_is_the_positive_turn() {
        let mut stage = Stage::default();
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1.0));
        assert!(stage.yaw > 0.0);
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1.0));
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1.0));
        assert!(stage.yaw < 0.0);
    }

    /// `HandleMessage_SetCameraPresetMessage` 0x007B49B0 calls `UpdateCamera` with the message's preset (+4): the preset
    /// is the stage's, and the camera is retargeted for it.
    #[test]
    fn a_set_camera_preset_message_retargets_the_camera_to_its_preset() {
        let mut stage = Stage {
            recamera: false,
            ..Default::default()
        };
        stage.message("Paperdoll.SetCameraPreset 1", 0.0);
        assert_eq!(stage.preset, 1);
        assert!(stage.recamera, "UpdateCamera is due");
        stage.recamera = false;
        stage.message("Paperdoll.SetCameraPreset 0", 0.0);
        assert_eq!(stage.preset, 0);
        assert!(stage.recamera, "a preset back to the body is retargeted as well");
    }

    /// 0x007B49BD: `MOV AL, 1`, the message is handled, whichever preset it names.
    #[test]
    fn a_set_camera_preset_message_is_handled() {
        let mut stage = Stage::default();
        assert!(stage.message("Paperdoll.SetCameraPreset 1", 0.0));
        assert!(stage.message("Paperdoll.SetCameraPreset 0", 0.0));
    }

    /// `HandleMessage_UpdatePortraitMessage` 0x007BC6C0: `MOV AL,1` at 0x007BC792 on every path, and the render asked for
    /// (0x007BC74C) is the studio's to answer.
    #[test]
    fn an_update_portrait_message_is_always_handled() {
        let mut stage = Stage::default();
        assert!(!stage.reportrait);
        assert!(stage.message("Paperdoll.UpdatePortrait", 0.0));
        assert!(stage.reportrait, "the portrait is asked for");
        assert!(
            stage.message("Paperdoll.UpdatePortrait", 0.0),
            "again, with one already asked for"
        );
        assert!(stage.reportrait);
    }

    /// `GUIPaperdoll::RegisterTokens` (0x007BD030) registers the SetCameraPresetMessage factory (0x007BBD40 at 0x007BD269),
    /// so the movie's `Paperdoll.SetCameraPreset <n>` is taken and its handler (0x007B49B0) puts the camera in preset n:
    /// the head's, then the body's again.
    #[test]
    fn register_tokens_0x007bd030_set_camera_preset_is_taken() {
        let mut stage = Stage::default();
        assert_eq!(stage.preset, 0);
        assert!(stage.message("Paperdoll.SetCameraPreset 1", 0.0));
        assert_eq!(stage.preset, 1);
        assert!(stage.message("Paperdoll.SetCameraPreset 0", 0.0));
        assert_eq!(stage.preset, 0);
        assert!(!stage.message("Paperdoll.SetCameraPresetNot 1", 0.0));
    }

    fn mark() -> Vec3 {
        Vec3::new(1.0, 2.0, 0.5)
    }

    #[test]
    fn the_body_preset_fits_the_figure_and_stands_it_left_of_the_middle() {
        // UpdateCamera 0x007B38A0: 1.1 x half the height over tan(half the field of view), 0.7 to the right.
        let t = target_of(mark(), 0, None);
        let forward = t.orientation * Vec3::Y;
        assert!((forward - Vec3::new(0.0, -PITCH.to_radians().cos(), PITCH.to_radians().sin())).length() < 1e-5);
        let right = t.orientation * Vec3::X;
        assert!((right - Vec3::NEG_X).length() < 1e-5);
        let middle = mark() + Vec3::Z * 0.95;
        let back = (middle + right * SHIFT - t.place).dot(forward);
        assert!((back - 2.52).abs() < 0.01, "{back}");
        assert_eq!(t.pivot, middle);
    }

    #[test]
    fn the_head_preset_is_at_the_head_by_the_read_offsets() {
        let head = Vec3::new(1.0, 2.0, 2.4);
        let t = target_of(mark(), 1, Some(head));
        let forward = t.orientation * Vec3::Y;
        let right = t.orientation * Vec3::X;
        let expect = head + Vec3::Z * -0.05 - forward * 0.65 + right * 0.19;
        assert!((t.place - expect).length() < 1e-6);
        assert_eq!(t.pivot, head);
    }

    #[test]
    fn the_first_camera_is_put_at_once_and_a_later_one_blends_from_the_current_place() {
        let mut cam = PaperdollCamera::default();
        let body = target_of(mark(), 0, None);
        cam.set_camera_target(body);
        assert_eq!(cam.view().0, body.place);
        assert!((cam.rig.fov - FOV).abs() < 1e-6);
        let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4)));
        cam.set_camera_target(head);
        assert_eq!(cam.view().0, body.place, "a new preset leaves the camera where it is");
        // Update 0x007B4BB0: the first step's fraction is dt / 4, from the current place.
        cam.update(1.0);
        let expect = body.place.lerp(head.place, 0.25);
        assert!((cam.view().0 - expect).length() < 1e-5);
        // The next step lerps from there at 2 / 4: faster than a lerp from the start would be.
        cam.update(1.0);
        let expect = expect.lerp(head.place, 0.5);
        assert!((cam.view().0 - expect).length() < 1e-5);
        // Past 4 seconds it is the target and the blend is over.
        cam.update(2.5);
        assert_eq!(cam.view().0, head.place);
        assert!(cam.blending.is_none());
    }

    #[test]
    fn a_drag_ends_a_blend_and_pitches_the_head_view_within_its_limits() {
        let mut cam = PaperdollCamera::default();
        cam.set_camera_target(target_of(mark(), 0, None));
        let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4)));
        cam.set_camera_target(head);
        cam.update(1.0);
        // In the body preset a drag only ends the blend.
        let mut body = cam.clone();
        body.rotate(0, 5.0);
        assert!(body.blending.is_none());
        assert_eq!(body.view().0, head.place);
        cam.update(5.0);
        // In the head preset the pitch is clamped to -60..10 from -10: 20 degrees up asks 10, 60 down asks -50.
        cam.rotate(1, 20.0);
        assert!((cam.pitch - 10.0).abs() < 1e-4);
        cam.rotate(1, -100.0);
        assert!((cam.pitch + 60.0).abs() < 1e-4);
        // The camera turned about the head: its distance from it is as it was, and it looks 50 degrees further down.
        let (place, forward) = cam.view();
        assert!(((place - head.pivot).length() - (head.place - head.pivot).length()).abs() < 1e-3);
        assert!((forward.z - (-60f32).to_radians().sin()).abs() < 1e-3, "{forward}");
        // An UpdateCamera sets the pitch back.
        cam.set_camera_target(head);
        assert_eq!(cam.pitch, PITCH);
    }
}
