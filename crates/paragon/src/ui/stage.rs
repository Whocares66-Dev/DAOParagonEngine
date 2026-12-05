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
//!   `SetOrientation` (0 seconds each, `paragon_core::camera::CameraRig`). The lerp is from the current place, not the start,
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
use crate::scripting::performer::Performer;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{AreaToShow, figures::Paperdoll};
use bevy::animation::AnimationPlayer;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use std::time::Duration;

/// The waypoint `char_chargen`: the figure's mark and its turn (the area's own are read where they can be).
const MARK: Vec3 = Vec3::new(-2.363824, -2.653543, 0.900991);
const MARK_TURN: Quat = Quat::from_xyzw(0.0, 0.0, 0.258819, 0.965926);

/// A waypoint as core's paperdoll takes it: its place, and its orientation vector, the y axis of its turn (the object's
/// +0x130, `Quaternion::GetYAxis` 0x004CBD30 at `CCObject::ReadFields` 0x0069AC72).
fn waypoint(at: Vec3, turn: Quat) -> (paragon_core::math::Vec3, paragon_core::math::Vec3) {
    (at.core(), turn.core().y_axis())
}

/// The stage's state: core's paperdoll (its camera's preset and blend, the figure's place and turn, its twitch's wait:
/// [`paragon_core::gui::paperdoll::Paperdoll`]) and what the app keeps beside it.
#[derive(Resource)]
pub struct Stage {
    doll: paragon_core::gui::paperdoll::Paperdoll,
    /// The creation screen is up: this frame's once [`open_creation`] has run, last frame's before.
    was_open: bool,
    /// The twitch under way: the seconds left of it, when the pause is put back.
    twitching: Option<f32>,
}

/// Made as the exe's `GUIPaperdoll` is (0x007BFE10), its first twitch's wait drawn from the world's C runtime `rand`.
impl FromWorld for Stage {
    fn from_world(world: &mut World) -> Self {
        let script = rules::rules_mut(world);
        let doll = paragon_core::gui::paperdoll::Paperdoll::new(|| script.random.crt_rand());
        Self {
            doll,
            was_open: false,
            twitching: None,
        }
    }
}

impl std::ops::Deref for Stage {
    type Target = paragon_core::gui::paperdoll::Paperdoll;

    fn deref(&self) -> &Self::Target {
        &self.doll
    }
}

impl std::ops::DerefMut for Stage {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.doll
    }
}

impl Stage {
    /// A screen with a paperdoll shows: the screen's `OnShow` makes its paperdoll anew (0x007BFE10, from creation's
    /// 0x007354D0, the inventory's 0x00731280 and the record's 0x0073C1D0; one is up at a time), its first twitch's
    /// wait drawn from `rand`.
    pub fn construct(&mut self, rand: impl FnMut() -> u32) {
        self.doll = paragon_core::gui::paperdoll::Paperdoll::new(rand);
        self.twitching = None;
    }

    /// The figure's turn: its first, then the buttons' and the drag's about the vertical.
    pub fn turn(&self) -> Quat {
        self.doll.orientation.glam()
    }

    /// The book's figure's turn about the vertical, degrees (`Quaternion::Yaw` 0x004EE310 of its orientation): the
    /// constructor's ([`paragon_core::gui::paperdoll::CONSTRUCTED_YAW`], which the book's `Setup` 0x007BB890 in mode 0
    /// leaves and `RefreshPaperCreature` hands the paper creature's model, 0x007B8762), then the buttons' and the
    /// drag's. The book's page makes its paperdoll as it shows ([`Stage::construct`]), so creation's turn is never read.
    pub fn yaw(&self) -> f32 {
        self.doll.orientation.yaw()
    }
}

pub struct StagePlugin;

impl Plugin for StagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stage>()
            .add_systems(
                Update,
                (
                    switch_stage.pipe(set_stage_area),
                    end_intro,
                    open_creation,
                    keep_figure,
                    hide_wielded,
                    turn_figure,
                    twitch_figure,
                    tell_tree,
                )
                    .chain()
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            // The paperdoll's picture of its figure (`UpdateCharGenScreenshot` 0x007C0190), lit by the paperdoll's rig.
            .init_resource::<crate::ui::paperdoll::CharGenScreenshot>()
            .add_systems(
                Update,
                (crate::ui::portrait::read_rig, crate::ui::paperdoll::char_gen_screenshot)
                    .chain()
                    .after(hide_wielded)
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            .add_systems(PostUpdate, camera.in_set(crate::camera::CameraSystems::Write));
    }
}

fn open(tree: &SharedTree) -> bool {
    tree.0.lock().unwrap().front_end == 1
}

/// The module's shared character stage is switched to while creation or the party picker is up (`0x00707040` sets its byte +0x45C, and
/// leaving clears it), which `CCModule::CurrentArea` (0x005FE470) answers before the controlled creature's area. The stage
/// area is found over the rules; [`set_stage_area`] keeps it.
fn switch_stage(tree: Res<SharedTree>, world: &World) -> Option<u32> {
    let up = {
        let tree = tree.0.lock().unwrap();
        tree.front_end == 1 || tree.picker.is_some()
    };
    let world = rules::rules(world);
    up.then(|| world.by_tag("char_stage", 0)).flatten().filter(|&a| {
        world
            .get(a)
            .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Area)
    })
}

/// The module's stage area as [`switch_stage`] found it, written where it changed.
fn set_stage_area(In(area): In<Option<u32>>, mut state: rules::StateMut) {
    if state.stage_area != area {
        state.stage_area = area;
    }
}

/// The intro cutscene ended as creation opens (the game's own ends in the screen's opening).
fn end_intro(tree: Res<SharedTree>, mut cutscenes: ResMut<crate::conversation::cutscene::Cutscenes>) {
    if open(&tree)
        && let Some(playing) = cutscenes.playing.as_mut()
        && !playing.is_line_cut()
        && !playing.player.is_over()
    {
        playing.player.skip();
        info!("character creation: the intro cutscene {} ended", playing.name);
    }
}

/// The hero given default_player.utc's race, gender, appearance and equipment, as `CCPlayer::LoadCreatureFromTemplate` gives
/// them (creation's opening, and the reset that makes the hero again, `ResetForCharGen` 0x0069E120).
pub(crate) fn dress_as_default_player(world: &mut paragon_core::world::World, install: &daolib_sys::Index, hero: u32) {
    // No script runs: the creation screen's figure is dressed, not equipped through the scripts.
    crate::scripting::install_data::with_install_data(world, install, |f| {
        paragon_core::game::items::give_template_items(&mut f.game, hero, "default_player");
        // `CCPlayer::LoadCreatureFromTemplate` ends in `RestoreState` (0x006A8AC0).
        paragon_core::world::creature::restore_state::restore_state(f.game.world, hero);
    });
    crate::scripting::lay_template_looks(world, install, hero, "default_player");
    if let Some(h) = world.get(hero) {
        info!(
            "character creation: the hero as default_player has it: appearance {}, {:?}",
            h.appearance, h.equipped
        );
    }
}

/// Creation's opening, the rules' part: the paperdoll made anew and placed, the hero dressed as default_player, and
/// CHARGEN_START raised. Run on the frame the screen opens, before [`keep_figure`] draws the figure from the hero.
/// Exclusive: the opening runs the rules whole, the stage scoped out of the world for it.
fn open_creation(world: &mut World) {
    if !rules::has_rules(world)
        || !world.contains_resource::<crate::conversation::dialogue::talks::Talks>()
        || !world.contains_resource::<AreaToShow>()
    {
        return;
    }
    let (Some(tree), Some(install)) = (
        world.get_resource::<SharedTree>().cloned(),
        world
            .get_resource::<crate::world::level::Install>()
            .map(|i| i.0.clone()),
    ) else {
        return;
    };
    let open = open(&tree);
    world.try_resource_scope(|world, mut stage: Mut<Stage>| {
        if open && !stage.was_open {
            // Creation opens: its paperdoll made anew (`GUICharGen::OnShow` 0x007354D0), then `Setup` (0x007BB890): the
            // camera placed at once, the figure at its mark as the waypoint has it (the shown area's waypoint
            // `char_chargen`, or that waypoint's place and turn as the area's file has them, `MARK` and `MARK_TURN`, while
            // no area is shown).
            let mark = world
                .resource::<AreaToShow>()
                .0
                .as_ref()
                .and_then(|a| a.waypoints.iter().find(|w| w.tag.eq_ignore_ascii_case("char_chargen")))
                .map(|w| waypoint(w.at, w.turn))
                .or_else(|| Some(waypoint(MARK, MARK_TURN)));
            let script = rules::rules_mut(world);
            stage.construct(|| script.random.crt_rand());
            stage.opened(mark);
            // The creature the screen is given is default_player's: a human man in the common clothes, which the game
            // shows from the first page (the template's race, gender, appearance and equipment).
            let hero = script.hero();
            dress_as_default_player(script, &install, hero);
            // CHARGEN_START, as the screen raises it on opening; each choice after is run as it is made (gui.rs), the
            // scripts changing the hero the paperdoll is made from.
            let started = rules::with_scripts(world, |rules, install, cache, talks| {
                crate::scripting::chargen::chargen_event(
                    rules,
                    install,
                    cache,
                    talks,
                    paragon_core::game_modes::chargen::CHARGEN_START,
                    vec![0],
                    Vec::new(),
                )
            });
            if let Some(Err(e)) = started {
                warn!("character creation: {e}");
            }
        }
        stage.was_open = open;
    });
}

/// The figure as the hero's looks stand while creation is up ([`open_creation`] has said so this frame): made when they first
/// are, made again when they change; gone when the screen is.
fn keep_figure(
    world: &World,
    install: Res<crate::world::level::Install>,
    stage: Res<Stage>,
    figures: Query<(Entity, &Paperdoll)>,
    mut commands: Commands,
) {
    if !stage.was_open {
        for (old, _) in &figures {
            commands.entity(old).despawn();
        }
        return;
    }
    let world = rules::rules(world);
    let look = crate::creature::character::hero_look(world);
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
    let held: Vec<i64> = paragon_core::game::effects::held_pictures(world, world.hero())
        .into_iter()
        .map(|(_, row)| row)
        .collect();
    let rows = paragon_core::game::effects::paperdoll::paperdoll_effect_rows(
        &held,
        |row| install.0.effect_row(row).is_ok_and(|r| r.show_in_paper_doll),
        appearance,
    );
    commands.spawn((
        Paperdoll {
            look,
            appearance,
            gender,
            at: stage.position.glam(),
            turn: stage.turn(),
            drawn: false,
        },
        crate::render::vfx::PaperEffects(rows),
    ));
}

/// `GUIPaperdoll::SetModelParts3And4Flag(false)` (0x007B2D80): the object flag bit 0 cleared of the models wielded in
/// appearance slots 3 and 4 ([`paragon_core::gui::paperdoll::set_model_parts_3_and_4_flag`]), and
/// `Object::OnFlagsChanged` (0x005489A0) then sets every renderable node's hidden flag 0x200 (paragon-core's
/// `scene_object`). The exe tests the creature's animation-base flag 2 first (`AnimBaseWield`'s constructor
/// 0x00A66880 sets it, as the head and parts kinds' do; the creation figure is a hero, a parts-kind model, so it is always
/// set). Nothing calls it with true: the weapons are shown again only by the figure made anew.
fn set_model_parts_3_and_4_hidden(wielded: &crate::world::level::creature_spawn::Weapons, commands: &mut Commands) {
    let hidden = paragon_core::gui::paperdoll::set_model_parts_3_and_4_flag(wielded.0.iter().map(|w| w.slot));
    for i in hidden {
        commands.entity(wielded.0[i].holder).insert(Visibility::Hidden);
    }
}

/// The weapons of a figure just drawn are hidden where the paperdoll's camera mode is the head's, and left shown in the
/// whole body's: `CommandApplyMorph::Execute` (0x007C1390, [`paragon_core::game_modes::chargen::gui_paperdoll::command_apply_morph_execute`]) calls
/// `SetModelParts3And4Flag(false)` at 0x007C14B5 once the figure is made again, in that mode alone. The command that first
/// makes the creature (0x007C0BF0) comes to the same: in creation it runs `UpdateCamera(1)` in that mode and nothing in
/// the other. A figure standing as the head's preset is taken has them hidden by `UpdateCamera` itself (`camera`).
fn hide_wielded(
    stage: Res<Stage>,
    weapons: Query<
        (
            &crate::world::level::creature_spawn::Weapons,
            &crate::creature::figure::FigureOf,
        ),
        Added<crate::world::level::creature_spawn::Weapons>,
    >,
    figures: Query<(), With<Paperdoll>>,
    mut commands: Commands,
) {
    if !paragon_core::game_modes::chargen::gui_paperdoll::command_apply_morph_execute(i32::from(stage.preset)) {
        return;
    }
    for (wielded, of) in &weapons {
        if figures.get(of.0).is_err() {
            continue;
        }
        set_model_parts_3_and_4_hidden(wielded, &mut commands);
    }
}

/// The figure turned as the buttons and the drag have it: the model's share of `GUIPaperdoll::SetOrientation` (0x007B22A0,
/// the paper creature's model given the turn the paperdoll stored, its slot +0x1C at 0x007B22EE).
fn turn_figure(
    stage: Res<Stage>,
    mut figures: Query<(&mut Transform, Option<&mut crate::world::level::hero::Walker>), With<Paperdoll>>,
) {
    for (mut at, walker) in &mut figures {
        at.rotation = stage.turn();
        if let Some(mut walker) = walker {
            walker.orientation = crate::vector::orientation_of(at.rotation);
        }
    }
}

/// The idle twitch (the paperdoll's update, 0x007B4BB0; [`paragon_core::gui::paperdoll::Paperdoll::twitch`] has its wait
/// and its draws, from the C runtime's `rand`): the row drawn is played where the figure has a clip for it, and the pause
/// put back at its end. Its seconds are the mode's update's (`GameModeCharGen::Update` 0x007193C0 hands its `dt` to
/// `UpdatePaperdoll`, the CALL at 0x0071940E), which `FrameUpdate` takes from the frame's own clock (the game's +0xB4, slot 8,
/// 0x005D759B), not the world timer: they run while character creation's mode pauses the world. The wait runs and the
/// draws are taken only while a screen with a paperdoll is up ([`paragon_core::gui::paperdoll::update_runs`]): creation's,
/// whose figure plays the row, and the book's inventory and record, whose still copy plays none.
fn twitch_figure(
    time: Res<Time<Real>>,
    tree: Res<SharedTree>,
    mut stage: ResMut<Stage>,
    mut state: rules::StateMut,
    mut figures: Query<(&Performer, &mut AnimationPlayer, &mut ClipSet), With<Paperdoll>>,
) {
    let dt = time.delta_secs();
    let mut figure = figures.single_mut().ok();
    if let Some(left) = stage.twitching {
        if left - dt <= 0.0 {
            stage.twitching = None;
            if let Some((performer, player, transitions)) = figure.as_mut() {
                transitions
                    .play(
                        player,
                        crate::creature::clipset::PAUSE_ROW,
                        performer.pause,
                        crate::creature::clipset::DONE_BLEND,
                    )
                    .repeat();
            }
        } else {
            stage.twitching = Some(left - dt);
        }
    }
    if !paragon_core::gui::paperdoll::update_runs(&tree.0.lock().unwrap()) {
        return;
    }
    let Some(row) = stage.twitch(dt, || state.random.crt_rand()) else {
        return;
    };
    if let Some((performer, player, transitions)) = figure.as_mut()
        && let Some(&(node, seconds)) = performer.clips.get(&row)
    {
        // Played with the blend code -2.0 (0x00AFF63C, loaded at 0x007B4C16): a fade over a fifth of the clip.
        let step_ms = i32::try_from(Duration::from_secs_f32(seconds).as_millis()).unwrap_or(i32::MAX);
        let fade_ms =
            paragon_core::game::performing::blend_length(step_ms, paragon_core::game::performing::BLEND_CODE_FIFTH);
        let fade = Duration::from_millis(u64::try_from(fade_ms).unwrap_or(0));
        transitions.play(player, row, node, fade); // 0x007B4C35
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
    let moved = paragon_core::gui::portrait::paper_moves(&tree);
    let mut pose = paragon_core::gui::portrait::Pose::DEFAULT;
    pose.tint = own;
    pose.apply_moves(&moved);
    tree.paperdoll.tint = pose.tint;
}

/// `CCCreature::HeadTransform` (0x006A1EF0): the world place of the figure's node named `head`, in Bevy's space, none
/// where the figure has no such node yet. The exe brings the node's transforms up to date before it reads the place
/// (`EnsureTransformsUpdated`, then `GetWorldTranslation`), so a creature made or posed that frame gives its head where it
/// stands; Bevy's own form of that is [`TransformHelper`], the place made from the local transforms of the node and its
/// ancestors. Its callers run before the frame's propagation, where a figure drawn this frame still has every node's
/// `GlobalTransform` at the origin (#520: the head's camera at the floor): the creation stage's camera (`camera`) and
/// the portraits' studio (`PlaceCamera` 0x007F3130, portrait.rs).
pub(crate) fn head_transform(
    figure: Entity,
    children: &Query<&Children>,
    names: &Query<&Name>,
    transforms: &TransformHelper,
) -> Option<Vec3> {
    let head = children
        .iter_descendants(figure)
        .find(|&node| names.get(node).is_ok_and(|n| n.as_str().eq_ignore_ascii_case("head")))?;
    Some(transforms.compute_global_transform(head).ok()?.translation())
}

/// The camera over the stage: `UpdateCamera`'s targets when due, then the paperdoll's blend, given to the rig and the rig's
/// place to the game camera. Its seconds are the frame's, as the twitch's ([`twitch_figure`]): the world's pause in character
/// creation does not stop the blend.
fn camera(
    time: Res<Time<Real>>,
    tree: Res<SharedTree>,
    mut stage: ResMut<Stage>,
    figures: Query<Entity, With<Paperdoll>>,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: TransformHelper,
    driver: Res<crate::camera::CameraDriver>,
    mut game: ResMut<crate::camera::GameCamera>,
    weapons: Query<(
        &crate::world::level::creature_spawn::Weapons,
        &crate::creature::figure::FigureOf,
    )>,
    mut commands: Commands,
) {
    if !open(&tree) {
        return;
    }
    if stage.recamera {
        // The head in the game's frame.
        let head = figures
            .iter()
            .find_map(|figure| head_transform(figure, &children, &names, &transforms))
            .map(|head| crate::coords::to_game(head).core());
        // The exe calls `UpdateCamera` again as the creature is made (the command that makes it, 0x007C0BF0); here it stays
        // due until the head's preset has a figure to take the head of.
        let done = stage.update_camera(head);
        stage.recamera = !done;
        // `UpdateCamera` for a preset other than the whole body's ends in `SetModelParts3And4Flag(false)` (0x007B38A0's
        // `preset == 0` else branch): the figure's weapons as they stand are hidden.
        if done && stage.hides_weapons() {
            for (wielded, of) in &weapons {
                if figures.contains(of.0) {
                    set_model_parts_3_and_4_hidden(wielded, &mut commands);
                }
            }
        }
    }
    stage.camera.update(time.delta_secs());
    if *driver == crate::camera::CameraDriver::Creation {
        let (place, forward) = stage.camera.view();
        game.show_looking(place, forward, stage.camera.rig.fov);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::SystemState;
    use std::f32::consts::FRAC_PI_2;

    /// Fixture: the head node's height over the figure's place, metres, as two nodes give it (the morph's face is at
    /// 1.5 to 1.8 m).
    const NECK: f32 = 1.5;
    const HEAD_OVER_NECK: f32 = 0.2;

    /// `CCCreature::HeadTransform` (0x006A1EF0) brings the head node's transforms up to date before it reads its world
    /// place, so the head of a figure drawn this frame, its nodes' `GlobalTransform`s not yet propagated, is at the
    /// figure's mark raised by the head's height in the game's frame, not at the origin.
    #[test]
    fn the_head_of_a_figure_drawn_this_frame_is_where_it_stands() {
        let mut world = World::new();
        // The level's root, turned as every level's is: the game's z up under Bevy's y up.
        let root = world
            .spawn(Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)))
            .id();
        let figure = world.spawn((Transform::from_translation(MARK), ChildOf(root))).id();
        let neck = world
            .spawn((Name::new("neck"), Transform::from_xyz(0.0, 0.0, NECK), ChildOf(figure)))
            .id();
        let head = world
            .spawn((
                Name::new("Head"),
                Transform::from_xyz(0.0, 0.0, HEAD_OVER_NECK),
                ChildOf(neck),
            ))
            .id();
        // Nothing has propagated: the head's GlobalTransform is still at the origin.
        assert_eq!(world.get::<GlobalTransform>(head).unwrap().translation(), Vec3::ZERO);
        let mut state: SystemState<(Query<&Children>, Query<&Name>, TransformHelper)> = SystemState::new(&mut world);
        let (children, names, transforms) = state.get(&world).unwrap();
        let place = crate::coords::to_game(head_transform(figure, &children, &names, &transforms).unwrap());
        let expected = MARK + Vec3::new(0.0, 0.0, NECK + HEAD_OVER_NECK);
        assert!(place.distance(expected) < 1e-4, "{place:?} against {expected}");
    }

    /// `CCCreature::HeadTransform` (0x006A1EF0) answers false where the model has no node named `head`: a figure whose
    /// nodes are not drawn yet gives no head, and the head's camera stays due.
    #[test]
    fn a_figure_with_no_head_node_gives_no_head() {
        let mut world = World::new();
        let figure = world.spawn(Transform::from_translation(MARK)).id();
        world.spawn((Name::new("neck"), Transform::default(), ChildOf(figure)));
        let mut state: SystemState<(Query<&Children>, Query<&Name>, TransformHelper)> = SystemState::new(&mut world);
        let (children, names, transforms) = state.get(&world).unwrap();
        assert!(head_transform(figure, &children, &names, &transforms).is_none());
    }
}
