//! The stage behind character creation's movies (issue #17): a real area, `char_stage` (layout oth999d, the module's
//! SharedCharacterStage, which the party picker shares), seen by the game camera while the creation screen is up, with the
//! hero's figure on it. lib-agent-2's reading of GUIPaperdoll in its chargen mode (the paperdoll is put in mode 1, which
//! drives the game camera over that area instead of a scene of its own; notes cgstage-scene and cgstage-figure, DAOLib
//! dev/CHARGEN.md and dev/GUI.md):
//!
//! - The camera has two presets (UpdateCamera, 0x007B38A0): 0, the whole body, for every page but the appearance one, and 1,
//!   the head, for that page (`Paperdoll.SetCameraPreset`). Vertical field of view 45 degrees, looking along -y and 10 degrees
//!   down. Preset 0 is 2.52 m from the figure's middle (1.9 m high) and 0.7 m to the right of it, so the figure stands left of
//!   the middle (the panel is on the right); preset 1 is the head bone's place and (-0.19, +0.640, +0.063). Switching blends
//!   linearly over 4 (seconds, inferred). The first is set at once.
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
//! Inferred, not read: the sign of the camera's pitch (checked against the picture), the turn buttons' and drag's directions;
//! that a waypoint's +0x130 is its turn applied to +y (#169; checked against the picture: vanilla's figure faces the camera
//! at first, and `Paperdoll.RotatePaperdollCamera -60` turns it 60 degrees to face the screen's right).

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
/// A switch of preset blends over this many seconds.
const BLEND: f32 = 4.0;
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

/// The stage's state: the camera's preset and its blend, the figure's turn, its twitch.
#[derive(Resource)]
pub struct Stage {
    /// 0 the whole body, 1 the head (`Paperdoll.CameraMode`).
    pub preset: u8,
    /// Where the camera is now (the game's frame), once it is placed.
    placed: Option<Vec3>,
    /// The blend under way: where it began and the seconds gone.
    blend: Option<(Vec3, f32)>,
    /// The preset the camera has been going to.
    heading: u8,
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
            placed: None,
            blend: None,
            heading: 0,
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
            "SetCameraPreset" => self.preset = numbers.first().map_or(0.0, |n| *n) as u8,
            "RotatePaperdollLeft" => self.yaw -= TURN_SPEED * dt,
            "RotatePaperdollRight" => self.yaw += TURN_SPEED * dt,
            // The movie sends the mouse's change times -0.8; the engine turns by its negation about the vertical.
            "RotatePaperdollCamera" => self.yaw += -numbers.first().copied().unwrap_or(0.0) * (DRAG / 0.8),
            // The figure's portrait is made when the figure is (gui_portrait.rs); nothing to do.
            "UpdatePortrait" => {}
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
                (end_intro, keep_figure, turn_figure, twitch_figure, tell_tree).chain(),
            )
            .add_systems(PostUpdate, camera.in_set(crate::camera::CameraSystems::Write));
    }
}

fn open(tree: &SharedTree) -> bool {
    tree.0.lock().unwrap().front_end == 1
}

/// The intro cutscene ended as creation opens (the game's own ends in the screen's opening).
fn end_intro(tree: Res<SharedTree>, mut cutscenes: ResMut<crate::conversation::cutscene::Cutscenes>) {
    if open(&tree)
        && let Some(playing) = cutscenes.playing.as_mut()
        && !playing.is_line_cut()
        && !playing.ended
    {
        playing.ended = true;
        info!("character creation: the intro cutscene {} ended", playing.name);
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
        stage.placed = None;
        stage.blend = None;
        stage.preset = 0;
        stage.heading = 0;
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
        if let Ok(bytes) = install.0.read("default_player.utc") {
            let gff = daolib_sys::Creature::parse(&bytes).ok();
            let resolved = daolib_sys::Resolved::resolve(&install.0, &bytes).ok();
            // No script runs: the creation screen's figure is dressed, not equipped through the scripts.
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                paragon_script::give_template_items(f, hero, "default_player")
            });
            if let Some(h) = world.0.get_mut(hero) {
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
    commands.spawn(Paperdoll {
        look,
        appearance,
        gender,
        at: stage.mark,
        turn: stage.turn(),
        drawn: false,
    });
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
                .play(&mut player, performer.pause, Duration::from_millis(200))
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
        transitions.play(&mut player, node, Duration::from_millis(200));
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
    tree.paperdoll.tint = *tint.get_or_insert_with(|| crate::ui::portrait::tint_of(&install.0, "paperdoll"));
}

/// The camera over the stage: the preset's place, blended from where it was when the preset changed.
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
) {
    if !open(&tree) {
        return;
    }
    let pitch = PITCH.to_radians();
    // The camera looks along (0, -cos, -sin) in the game's frame (yaw 180, pitch -10), its right is -x.
    let forward = Vec3::new(0.0, -pitch.cos(), pitch.sin());
    let right = Vec3::NEG_X;
    let mark = stage.mark;
    let place = |preset: u8, head: Option<Vec3>| -> Vec3 {
        if preset == 0 {
            let fov = FOV.to_radians();
            let distance = FIT * (HEIGHT / 2.0) / (fov / 2.0).tan();
            Vec3::new(mark.x, mark.y, mark.z + HEIGHT / 2.0) - forward * distance + right * SHIFT
        } else {
            let head = head.unwrap_or(mark + Vec3::Z * 1.6);
            head + Vec3::Z * HEAD_UP - forward * HEAD_BACK + right * HEAD_RIGHT
        }
    };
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
    let wanted = place(stage.preset, head);
    let now = match (stage.placed, stage.blend) {
        (None, _) => wanted,
        _ if stage.heading != stage.preset => {
            // A new preset: the blend from where the camera is.
            let from = stage.placed.unwrap_or(wanted);
            stage.blend = Some((from, 0.0));
            stage.heading = stage.preset;
            from
        }
        (Some(_), Some((from, t))) => {
            let t = t + time.delta_secs() / BLEND;
            if t >= 1.0 || (from - wanted).length() < 1e-6 {
                stage.blend = None;
                wanted
            } else {
                stage.blend = Some((from, t));
                from.lerp(wanted, t)
            }
        }
        (Some(_), None) => wanted,
    };
    stage.placed = Some(now);
    if *rig == crate::camera::CameraRig::Creation {
        pose.set(
            Transform::from_translation(crate::coords::to_bevy(now))
                .looking_to(crate::coords::to_bevy(forward), Vec3::Y),
            FOV.to_radians(),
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
}
