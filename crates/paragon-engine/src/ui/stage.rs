//! The stage behind character creation's movies (issue #17): a real area, `char_stage` (layout oth999d, the module's
//! SharedCharacterStage, which the party picker shares), seen by the game camera while the creation screen is up, with
//! the hero's figure on it. lib-agent-2's reading of GUIPaperdoll in its chargen mode (the paperdoll is put in mode 1,
//! which drives the game camera over that area instead of a scene of its own; notes cgstage-scene and cgstage-figure,
//! DAOLib dev/CHARGEN.md and dev/GUI.md):
//!
//! - The camera has two presets (UpdateCamera, 0x007B38A0): 0, the whole body, for every page but the appearance one,
//!   and 1, the head, for that page (`Paperdoll.SetCameraPreset`). Vertical field of view 45 degrees, looking along -y
//!   and 10 degrees down. Preset 0 is 2.52 m from the figure's middle (1.9 m high) and 0.7 m to the right of it, so the
//!   figure stands left of the middle (the panel is on the right); preset 1 is the head bone's place and (-0.19,
//!   +0.640, +0.063). The first is set at once; a switch is the paperdoll's own blend, not the rig's eased one
//!   (`PaperdollCamera`): UpdateCamera gives the rig its place and orientation with 0 seconds, and `Update`
//!   (0x007B4BB0) moves the current place to the target each frame by `Vector3::Lerp` and `Quaternion::Slerp` at the
//!   fraction elapsed / (`cameraBlendExtraSeconds` + 4.0), the extra being 0 (0x00C38AEC, read twice, never written),
//!   into 0x170/0x1A0, which it hands to `CameraRig::SetPosition` and `SetOrientation` (0 seconds each,
//!   `paragon_core::camera::CameraRig`). The lerp is from the current place, not the start, so the camera speeds up
//!   (its own curve, kept), and past 4 s it snaps to the target. In the head preset the drag's second number pitches
//!   the camera about the head (0x007B2430).
//! - The figure is a creature of its own (tag "paperdoll"), made as the hero's looks stand (race, gender, class and
//!   background rebuild it whole: the scripts' events change the hero, `character::hero_look` reads it), at the
//!   waypoint `char_chargen`. Its turn at first is `Quaternion::FromYawPitchRoll` (0x004EE200: about +z, then +x, then
//!   +y, each axis-angle by 0x004CBC40, multiplied by 0x004CB640) of the waypoint's +0x130, +0x134 and +0x138 taken as
//!   degrees (Setup 0x007BB890, at 0x007BB9D6). Those are the object's orientation, its facing as a vector (DAOLib
//!   dev/ANIMATION.md: ToAngle of +0x130 is a creature's facing), (-0.5, 0.866, 0) for the waypoint's turn of 30
//!   degrees: so the figure stands turned half a degree, not 30, and faces the camera. The turn buttons turn it 25
//!   degrees a second, a drag by 0.8 of a pixel a degree, each after that first turn (`Rc = Rc * YPR(...)`); the camera
//!   stays. It stands in its pause (animation 1), with a twitch (640 to 644) each 10 to 49 seconds, none in the head
//!   preset, and no look-at.
//! - The intro cutscene `sp_module_start` plays before creation is not played here: creation opens at New Game and the
//!   cutscene is ended as it opens (the game plays it first; the end of it is what opens the screen there).
//!
//! The directions are the exe's: the buttons' (0x007B2310, 0x007B23A0), the drag's yaw (negated first float) and the
//! pitch (the second float added as it comes, about the camera's x axis; `Quaternion::FromAxisAngle` 0x004CBC40 is the
//! usual half-angle form), and the movies send the mouse's change times -0.8 for both. A waypoint's +0x130 is its
//! orientation quaternion's y axis (`CCObject::ReadFields` 0x0069AAD0 at 0x0069AC72: `Quaternion::GetYAxis` 0x004CBD30
//! into `SetOrientation`), its turn applied to +y (checked against the picture: vanilla's figure faces the camera at
//! first, and `Paperdoll.RotatePaperdollCamera -60` turns it 60 degrees to face the screen's right).

use crate::creature::clip_events::ClipEventCrossed;
use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{ClipCache, Performer};
use crate::ui::gui::SharedTree;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{AreaToShow, figures::Paperdoll};
use bevy::animation::AnimationPlayer;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::performing::{BLEND_CODE_FIFTH, PAUSE_ROW};
use paragon_core::gui::views::CHARGEN_MOVIE;
use paragon_core::random::Randoms;
use paragon_core::world::ActiveHero;
use paragon_core::world::module::TagIndex;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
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
}

/// Made as the exe's `GUIPaperdoll` is (0x007BFE10), its first twitch's wait drawn from the world's C runtime `rand`.
impl FromWorld for Stage {
    fn from_world(world: &mut World) -> Self {
        let mut random = world.resource_mut::<Randoms>();
        let doll = paragon_core::gui::paperdoll::Paperdoll::new(|| random.crt_rand());
        Self { doll, was_open: false }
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
    /// Whether the character creation stage is currently open.
    pub fn is_open(&self) -> bool {
        self.was_open
    }

    #[cfg(test)]
    pub(crate) fn set_open(&mut self, open: bool) {
        self.was_open = open;
    }

    /// A screen with a paperdoll shows: the screen's `OnShow` makes its paperdoll anew (0x007BFE10, from creation's
    /// 0x007354D0, the inventory's 0x00731280 and the record's 0x0073C1D0; one is up at a time), its first twitch's
    /// wait drawn from `rand`.
    pub fn construct(&mut self, rand: impl FnMut() -> u32) {
        self.doll = paragon_core::gui::paperdoll::Paperdoll::new(rand);
    }

    /// The figure's turn: its first, then the buttons' and the drag's about the vertical.
    pub fn turn(&self) -> Quat {
        self.doll.orientation.glam()
    }
}

pub(crate) fn register(app: &mut App) {
    let active = |stage: Res<Stage>, figures: Query<(), With<Paperdoll>>| stage.was_open || !figures.is_empty();
    app.init_resource::<Stage>()
        .add_systems(
            Update,
            (
                switch_stage.pipe(set_stage_area),
                open_creation,
                end_intro.run_if(active),
                keep_figure.run_if(active),
                crate::world::level::figures::draw_paperdolls
                    .run_if(active)
                    .run_if(resource_exists::<crate::world::level::Install>)
                    .in_set(crate::frame::WorldLiveSet),
                hide_wielded.run_if(active),
                turn_figure.run_if(active),
                twitch_figure.run_if(active),
                tell_tree.run_if(active),
            )
                .chain()
                .in_set(crate::frame::InterfacePhase::Views),
        )
        // The paperdoll's picture of its figure (`UpdateCharGenScreenshot` 0x007C0190), lit by the paperdoll's rig.
        .init_resource::<crate::ui::paperdoll::CharGenScreenshot>()
        .add_systems(
            Update,
            (crate::ui::portrait::read_rig, crate::ui::paperdoll::char_gen_screenshot)
                .chain()
                .run_if(active)
                .after(hide_wielded)
                .in_set(crate::frame::InterfacePhase::Views),
        )
        .add_systems(PostUpdate, camera.in_set(crate::camera::CameraSystems::Write));
}

fn open(tree: &SharedTree) -> bool {
    tree.lock().screen_open(CHARGEN_MOVIE)
}

/// The module's shared character stage is switched to while creation or the party picker is up (`0x00707040` sets its
/// byte +0x45C, and leaving clears it), which `CCModule::CurrentArea` (0x005FE470) answers before the controlled
/// creature's area. The stage area is found over the tag index; [`set_stage_area`] keeps it.
fn switch_stage(
    tree: Res<SharedTree>,
    tags: Res<TagIndex>,
    table: Res<Objects>,
    objects: Query<&Object>,
    mut cached: Local<Option<u32>>,
) -> Option<u32> {
    // TagIndex::nth preserves registration order for duplicate tags. The resource's change tick lets us reuse it.
    if tags.is_changed() {
        *cached = tags.nth("char_stage", 0);
    }
    let tree = tree.lock();
    if !tree.screen_open(CHARGEN_MOVIE) && tree.picker.is_none() {
        return None;
    }
    cached.filter(|id| {
        table
            .entity(*id)
            .and_then(|e| objects.get(e).ok())
            .is_some_and(|o| o.kind == ObjectType::Area)
    })
}

/// The module's stage area as [`switch_stage`] found it, written where it changed.
fn set_stage_area(In(area): In<Option<u32>>, mut lists: ResMut<paragon_core::world::area_list::ModuleLists>) {
    if lists.stage_area != area {
        lists.stage_area = area;
    }
}

/// The intro cutscene ended as creation opens (the game's own ends in the screen's opening).
fn end_intro(tree: Res<SharedTree>, mut cutscenes: ResMut<crate::conversation::cutscene::Cutscenes>) {
    if open(&tree)
        && cutscenes
            .playing
            .as_ref()
            .is_some_and(|playing| !playing.is_line_cut() && !playing.player.is_over())
        && let Some(playing) = cutscenes.playing.as_mut()
    {
        playing.player.skip();
        info!("character creation: the intro cutscene {} ended", playing.name);
    }
}

/// The hero given default_player.utc's race, gender, appearance and equipment, as `CCPlayer::LoadCreatureFromTemplate`
/// gives them (creation's opening, and the reset that makes the hero again, `ResetForCharGen` 0x0069E120).
pub(crate) fn dress_as_default_player(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    hero: u32,
) {
    // No script runs: the creation screen's figure is dressed, not equipped through the scripts.
    crate::scripting::install_data::with_install_data(world, install, |f| {
        paragon_core::game::items::inventory::load_items_from_template(&mut f.game, hero, "default_player", true);
        // `CCPlayer::LoadCreatureFromTemplate` ends in `RestoreState` (0x006A8AC0).
        paragon_core::world::creature::restore_state::restore_state(f.game.world, f.game.tables, hero);
    });
    crate::scripting::lay_template_looks(world, install, hero, "default_player");
    if let (Some(m), Some(held)) = (world.model_state(hero), world.holdings(hero)) {
        info!(
            "character creation: the hero as default_player has it: appearance {}, {:?}",
            m.appearance, held.equipped
        );
    }
}

/// Creation's opening, the rules' part: the paperdoll made anew and placed, the hero dressed as default_player, and
/// CHARGEN_START raised. Run on the frame the screen opens, before [`keep_figure`] draws the figure from the hero.
fn open_creation(
    tree: Option<Res<SharedTree>>,
    hero: Option<Res<ActiveHero>>,
    install: Option<Res<crate::world::level::Install>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    area: Option<Res<AreaToShow>>,
    random: Option<ResMut<Randoms>>,
    stage: Option<ResMut<Stage>>,
    mut commands: Commands,
) {
    let (Some(tree), Some(hero), Some(install), Some(_), Some(area), Some(mut random), Some(mut stage)) =
        (tree, hero, install, talks, area, random, stage)
    else {
        return;
    };
    let open = open(&tree);
    if open == stage.was_open {
        return;
    }
    stage.was_open = open;
    if !open {
        return;
    }
    // GUICharGen::OnShow makes the paperdoll anew and places it at the stage waypoint.
    let mark = area
        .0
        .as_ref()
        .and_then(|a| a.waypoints.iter().find(|w| w.tag.eq_ignore_ascii_case("char_chargen")))
        .map_or_else(|| waypoint(MARK, MARK_TURN), |w| waypoint(w.at, w.turn));
    stage.construct(|| random.crt_rand());
    stage.opened(Some(mark));

    let hero = hero.0;
    let install = install.0.clone();
    // Loading equipment creates rules objects, and the start script can change the hero before keep_figure.
    commands.queue(move |world: &mut World| start_creation(world, &install, hero));
}

/// Creation's opening on the rules' world, as [`open_creation`] has it run when the screen opens: ensures a brand-new
/// hero not yet in the party pool has `default_player.utc`'s template items and state without overwriting an already
/// customized in-game character. `EVENT_TYPE_CHARGEN_START` (44) is delivered solely when `chargen.gfx` sends
/// `GUICharGen.CharGenStart` (0x00736680).
pub(crate) fn start_creation(world: &mut World, install: &paragon_assets::Index, hero: u32) {
    let rules = paragon_core::world::World::from_ecs_mut(world);
    if !paragon_core::game::party::membership::in_pool(rules, hero) {
        dress_as_default_player(rules, install, hero);
    }
}

/// Character creation's lists as the install has them (`chargenmorphcfg.xml`; `CharGenMorphConfig::Load` 0x00802290
/// makes the lists even with no file, each then of one empty name).
fn morph_config(install: &paragon_assets::Index) -> paragon_assets::MorphConfig {
    let bytes = install.read("chargenmorphcfg.xml").unwrap_or_else(|e| {
        warn!("character creation: chargenmorphcfg.xml: {e}");
        Vec::new()
    });
    paragon_assets::MorphConfig::load(&bytes)
}

/// The head preset the paperdoll's refresh loads for a hero of `race` and `gender` that has no head of its own
/// (`GUIPaperdoll::Refresh` 0x007B8470 with its second argument set): the Preset slider put at 0 and the entry there of
/// the `heads` list of the hero's race and gender (`cfg->headPresets[GetHeroRaceGenderIndex()]`), so a config that
/// lists another head first gives that one. The name is a resource's, found in any letter case (`Resources::Find` in
/// `LoadHeadPresetByName` 0x0080AB80); a name no resource has, the empty one of a list with no entries among them,
/// loads nothing there and the head stays the model's own.
fn first_head_preset(config: &paragon_assets::MorphConfig, race: i32, gender: i32) -> String {
    let heads = config.list(
        "heads",
        paragon_core::gui::panels::appearance::race_gender(race, gender),
    );
    paragon_core::game_modes::chargen::gui_char_gen::preset_name(heads, 0.0).to_ascii_lowercase()
}

/// The figure as the hero's looks stand while creation is up ([`open_creation`] has said so this frame): made when they
/// first are, made again when they change; gone when the screen is.
fn keep_figure(
    world: &World,
    install: Res<crate::world::level::Install>,
    stage: Res<Stage>,
    hero: Res<ActiveHero>,
    morphs: Option<Res<crate::creature::character::HeroMorphs>>,
    table: Res<Objects>,
    effects: Query<&Effects>,
    figures: Query<(Entity, &Paperdoll)>,
    mut commands: Commands,
    mut config: Local<Option<paragon_assets::MorphConfig>>,
) {
    if !stage.was_open {
        for (old, _) in &figures {
            commands.entity(old).despawn();
        }
        // Read again the next time creation opens (`GUICharGen`'s paperdoll is made anew with the screen).
        *config = None;
        return;
    }
    let world = paragon_core::world::World::from_ecs(world);
    let mut look = crate::creature::character::hero_look(world);
    // A hero with no head of its own stands in the race and gender's first preset, which the refresh builds the
    // figure's head from.
    if let (Some(look), Some(c)) = (look.as_mut(), world.creature(world.hero()))
        && look.head_morph.is_empty()
    {
        let config = config.get_or_insert_with(|| morph_config(&install.0));
        look.head_morph = first_head_preset(config, c.identity.race, c.identity.gender);
    }
    let has_saved_morph = morphs.as_deref().is_some_and(|m| {
        paragon_core::game_modes::chargen::gui_char_gen::has_saved_player_morph(Some(m.hero_morph_bytes()))
    });
    if let Some((old, figure)) = figures.iter().next() {
        let morph_changed = morphs.as_ref().is_some_and(DetectChanges::is_changed);
        if !morph_changed && (figure.look == look || has_saved_morph) {
            return;
        }
        commands.entity(old).despawn();
    }
    let (appearance, gender) = match &look {
        Some(l) => (l.appearance, l.gender),
        None => install
            .0
            .read("default_player.utc")
            .and_then(|b| paragon_assets::Resolved::resolve(&install.0, &b))
            .map_or((0, 1), |r| (r.appearance, r.gender)),
    };
    info!("character creation: the paperdoll made (appearance {appearance}, gender {gender})");
    // The hero's visual effects the table marks for the paperdoll, worn by the figure (CopyEquipmentToPaperCreature
    // 0x007B8950).
    let held = table.entity(hero.0).and_then(|entity| effects.get(entity).ok());
    let rows = paragon_core::game::effects::paperdoll::paperdoll_effect_rows(
        held.map(|effects| &effects.0),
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

/// Apply the slots selected by core to the figure's holders. A rebuilt figure starts visible.
fn set_model_parts_3_and_4_hidden(
    wielded: &crate::world::level::creature_spawn::Weapons,
    visibility: &Query<&Visibility>,
    commands: &mut Commands,
) {
    let slots = wielded.0.iter().map(|weapon| weapon.slot);
    for i in paragon_core::gui::paperdoll::set_model_parts_3_and_4_flag(slots) {
        let holder = wielded.0[i].holder;
        if visibility.get(holder) != Ok(&Visibility::Hidden) {
            commands.entity(holder).insert(Visibility::Hidden);
        }
    }
}

/// The weapons of a figure just drawn are hidden where the paperdoll's camera mode is the head's, and left shown in the
/// whole body's: `CommandApplyMorph::Execute` (0x007C1390,
/// [`paragon_core::game_modes::chargen::gui_paperdoll::command_apply_morph_execute`]) calls
/// `SetModelParts3And4Flag(false)` at 0x007C14B5 once the figure is made again, in that mode alone. The command that
/// first makes the creature (0x007C0BF0) comes to the same: in creation it runs `UpdateCamera(1)` in that mode and
/// nothing in the other. A figure standing as the head's preset is taken has them hidden by `UpdateCamera` itself
/// (`camera`).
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
    visibility: Query<&Visibility>,
    mut commands: Commands,
) {
    if !paragon_core::game_modes::chargen::gui_paperdoll::command_apply_morph_execute(i32::from(stage.preset)) {
        return;
    }
    for (wielded, of) in &weapons {
        if figures.get(of.0).is_err() {
            continue;
        }
        set_model_parts_3_and_4_hidden(wielded, &visibility, &mut commands);
    }
}

/// The figure turned as the buttons and the drag have it: the model's share of `GUIPaperdoll::SetOrientation`
/// (0x007B22A0, the paper creature's model given the turn the paperdoll stored, its slot +0x1C at 0x007B22EE).
fn turn_figure(
    stage: Res<Stage>,
    mut figures: Query<(&mut Transform, Option<&mut crate::world::level::hero::Walker>), With<Paperdoll>>,
) {
    let turn = stage.turn();
    for (mut at, walker) in &mut figures {
        if at.rotation != turn {
            at.rotation = turn;
        }
        if let Some(mut walker) = walker {
            let orientation = crate::vector::orientation_of(turn);
            if walker.orientation != orientation {
                walker.orientation = orientation;
            }
        }
    }
}

/// The idle twitch (the paperdoll's update, 0x007B4BB0; [`paragon_core::gui::paperdoll::Paperdoll::twitch`] has its
/// wait and its draws, from the C runtime's `rand`): the row drawn is played where the figure has a clip for it, and
/// the pause put back at its end. Its seconds are the mode's update's (`GameModeCharGen::Update` 0x007193C0 hands its
/// `dt` to `UpdatePaperdoll`, the CALL at 0x0071940E), which `FrameUpdate` takes from the frame's own clock (the game's
/// +0xB4, slot 8, 0x005D759B), not the world timer: they run while character creation's mode pauses the world. The wait
/// runs and the draws are taken only while a screen with a paperdoll is up
/// ([`paragon_core::gui::paperdoll::update_runs`]): creation's, whose figure plays the row, and the book's inventory
/// and record, whose still copy plays none.
fn twitch_figure(
    time: Res<Time<Real>>,
    tree: Res<SharedTree>,
    mut stage: ResMut<Stage>,
    mut random: ResMut<paragon_core::random::Randoms>,
    install: Res<crate::world::level::Install>,
    mut marks: MessageReader<ClipEventCrossed>,
    mut figures: Query<(&Performer, &mut AnimationPlayer, &mut ClipSet, &mut PlayingRows), With<Paperdoll>>,
) {
    if !paragon_core::gui::paperdoll::update_runs(&tree.lock()) {
        return;
    }
    if let Some(row) = stage.twitch(time.delta_secs(), || random.crt_rand())
        && let Ok((performer, mut player, mut set, mut rows)) = figures.single_mut()
    {
        play_on_stage(
            &install.0,
            &mut random,
            &performer.clips,
            Some(performer.pause),
            &mut rows,
            &mut player,
            &mut set,
            row,
            BLEND_CODE_FIFTH,
        );
    }
    // The paper creature dispatches its own events after Play (0x007B4BB0). No client pass runs in creation.
    for mark in marks.read() {
        if let Ok((performer, _, mut set, rows)) = figures.get_mut(mark.entity) {
            stage_blend_start(mark, &performer.clips, &mut set, &rows);
        }
    }
}

/// Paper creatures and stage clones have animation bases of their own, with no script-world object.
/// They use the same Play and Done as a creature, including the pause's random speed and the clip's BlendStart.
pub(super) fn play_on_stage(
    install: &paragon_assets::Index,
    random: &mut Randoms,
    clips: &ClipCache,
    pause: Option<AnimationNodeIndex>,
    rows: &mut PlayingRows,
    player: &mut AnimationPlayer,
    set: &mut ClipSet,
    row: i32,
    blend: f32,
) {
    use paragon_core::animation::{body_animation_loops, play::play_body, rows::play_target};
    let data = InstallData::new(install, None);
    let node_of = |r| {
        if r == PAUSE_ROW {
            pause
        } else {
            clips.get(&r).map(|c| c.0)
        }
    };
    let Some(shown) = play_target(&data, row, true, |r| node_of(r).is_some()) else {
        return;
    };
    let Some(node) = node_of(shown) else { return };
    let trees = rows.trees().clone();
    let loops = |r| body_animation_loops(&data, Some(&trees), r);
    let step = if blend <= BLEND_CODE_FIFTH {
        crate::scripting::performer::stepping::step_length_ms(
            install,
            &data,
            &|r| crate::scripting::performer::clips::tree_clip(install, &trees, r),
            row,
            &loops,
            None,
        )
    } else {
        0
    };
    let played = play_body(
        rows,
        Some(&data),
        shown,
        1.0,
        blend,
        step,
        (row == shown).then_some(random),
    );
    let fade = if played.blend > 0.0 {
        Duration::from_secs_f32(1.0 / played.blend)
    } else {
        Duration::ZERO
    };
    let active = set.show(player, shown, node, fade, played.restart);
    active.set_speed(played.speed);
    if loops(shown) {
        active.repeat();
    } else if let Some(next) = node_of(rows.next()) {
        // A one-shot with no TransitionTo keeps the body's previous next row.
        set.then(crate::creature::clipset::Next {
            node: next,
            row: rows.next(),
            repeat: loops(rows.next()),
        });
    }
}

pub(super) fn stage_blend_start(mark: &ClipEventCrossed, clips: &ClipCache, set: &mut ClipSet, rows: &PlayingRows) {
    if mark.id == paragon_core::animation::clip_end::EVENT_BLEND_START as u32
        && let Some(&(node, _)) = clips.file_clip(&mark.clip)
    {
        set.end_at_blend_start(node, rows);
    }
}

/// What the movies read of the paperdoll: its camera mode, and the portrait of its creature.
fn tell_tree(
    stage: Res<Stage>,
    tree: Res<SharedTree>,
    names: Res<crate::ui::portrait::PortraitNames>,
    install: Res<crate::world::level::Install>,
    mut tint: Local<Option<i32>>,
    mut slider_path: Local<String>,
) {
    use std::fmt::Write;

    let mut tree = tree.lock();
    tree.paperdoll.camera_mode = i32::from(stage.preset);
    let portrait = names.0.get(&crate::ui::portrait::PAPERDOLL);
    if tree.paperdoll.portrait.as_ref() != portrait {
        tree.paperdoll.portrait = portrait.cloned();
    }
    // The backdrop's frame is the paper creature's PortraitTint, which the Background slider (0x38) writes
    // (SetPortraitBackground 0x007FF450, read back by 0x007FE9A0).
    let own = *tint.get_or_insert_with(|| crate::ui::portrait::tint_of(&install.0, "paperdoll"));
    let background = if tree.written.is_empty() {
        None
    } else {
        tree.appearance
            .sliders
            .iter()
            .enumerate()
            .rev()
            .find_map(|(at, slider)| {
                if slider.id != 0x38 {
                    return None;
                }
                slider_path.clear();
                write!(*slider_path, "GUICharGen.AppearanceSliders.{at}.Value").expect("writing a string");
                let value: f32 = tree.written.get(slider_path.as_str())?.parse().ok()?;
                ((value - slider.value).abs() > 1e-4).then_some(value)
            })
    };
    tree.paperdoll.tint = paragon_core::gui::portrait::member_tint(background, || own);
}

/// The camera over the stage: `UpdateCamera`'s targets when due, then the paperdoll's blend, given to the rig and the
/// rig's place to the game camera. Its seconds are the frame's, as the twitch's ([`twitch_figure`]): the world's pause
/// in character creation does not stop the blend.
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
    visibility: Query<&Visibility>,
    mut commands: Commands,
) {
    if !open(&tree) {
        return;
    }
    if stage.recamera {
        // The head in the game's frame.
        let head = figures
            .iter()
            .find_map(|figure| crate::transforms::head_transform(figure, &children, &names, &transforms))
            .map(|head| crate::coords::to_game(head).core());
        // The exe calls `UpdateCamera` again as the creature is made (the command that makes it, 0x007C0BF0); here it
        // stays due until the head's preset has a figure to take the head of.
        let done = stage.update_camera(head);
        stage.recamera = !done;
        // `UpdateCamera` for a preset other than the whole body's ends in `SetModelParts3And4Flag(false)` (0x007B38A0's
        // `preset == 0` else branch): the figure's weapons as they stand are hidden.
        if done && stage.hides_weapons() {
            for (wielded, of) in &weapons {
                if figures.contains(of.0) {
                    set_model_parts_3_and_4_hidden(wielded, &visibility, &mut commands);
                }
            }
        }
    }
    if stage.camera.blending() {
        stage.camera.update(time.delta_secs());
    }
    if *driver == crate::camera::CameraDriver::Creation {
        let (place, forward) = stage.camera.view();
        game.show_looking(place, forward, stage.camera.rig.fov);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::GameMode;
    use paragon_core::world::{World as Rules, area_list::ModuleLists};

    /// When the paperdoll is refreshed for a hero with no head of its own, the paperdoll shall load entry 0 of the
    /// `heads` list of the hero's race and gender in `chargenmorphcfg.xml`, whatever that entry is named, and nothing
    /// where the list has no entry. [GUIPaperdoll::Refresh 0x007B8470: `headPresets[GetHeroRaceGenderIndex()]` at the
    /// Preset slider's 0; GetRaceGenderIndex 0x007FDCA0; LoadHeadPresetByName 0x0080AB80]
    #[test]
    fn the_first_head_preset_is_entry_0_of_the_race_and_genders_list() {
        const DWARF: i32 = 1;
        const ELF: i32 = 2;
        const HUMAN: i32 = 3;
        const MALE: i32 = 1;
        const FEMALE: i32 = 2;
        let config = paragon_assets::MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male><resource name="Mod_HM_First.mop"/><resource name="HM_CPS_P01.mop"/></human_male>
                    <human_female><resource name="HF_CPS_P01.mop"/></human_female>
                    <dwarf_female><resource name="DF_Mod.mop"/><resource name="DF_CPS_P01.mop"/></dwarf_female>
                    <elf_male><resource name="EM_CPS_P02.mop"/></elf_male>
                </heads>
            </morph_config>"#,
        );
        // (race, gender, the preset loaded)
        let cases = [
            (HUMAN, MALE, "mod_hm_first.mop"),
            (HUMAN, FEMALE, "hf_cps_p01.mop"),
            (DWARF, FEMALE, "df_mod.mop"),
            (ELF, MALE, "em_cps_p02.mop"),
            // A list the file leaves out has the one empty name.
            (DWARF, MALE, ""),
            (ELF, FEMALE, ""),
            // Any racial type but dwarf and elf reads the human lists.
            (0, MALE, "mod_hm_first.mop"),
        ];
        for (race, gender, preset) in cases {
            assert_eq!(
                first_head_preset(&config, race, gender),
                preset,
                "race {race}, gender {gender}"
            );
        }
        // With no file every list is of one empty name: no preset for anyone.
        let none = paragon_assets::MorphConfig::load(&[]);
        assert_eq!(first_head_preset(&none, HUMAN, MALE), "");
    }

    #[test]
    fn a_queued_movie_closes_creation_and_releases_its_stage() {
        let mut rules = Rules::default();
        let stage = rules.add(
            ObjectType::Area,
            "char_stage",
            "char_stage",
            rules.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let tree = SharedTree::default();
        {
            let mut tree = tree.lock();
            tree.front_end = 1;
            tree.chargen_creature = Some(default());
        }
        let mut app = App::new();
        rules.move_into(app.world_mut());
        app.insert_resource(tree.clone())
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(Update, switch_stage.pipe(set_stage_area));
        crate::ui::gui::add_mode_hooks(&mut app);
        Rules::from_ecs_mut(app.world_mut()).set_game_mode(GameMode::CharGen, false);
        crate::modes::update_for_test(app.world_mut());
        app.update();
        assert!(tree.lock().screen_open(CHARGEN_MOVIE));
        assert_eq!(app.world().resource::<ModuleLists>().stage_area, Some(stage));

        let rules = Rules::from_ecs_mut(app.world_mut());
        assert_eq!(rules.game_mode_controller().mode(), GameMode::CharGen);
        assert!(rules.paused());
        assert!(!rules.interface().chargen.finished);
        rules.play_movie("intro");
        crate::modes::update_for_test(app.world_mut());

        let rules = Rules::from_ecs(app.world());
        assert_eq!(rules.game_mode_controller().mode(), GameMode::Movie);
        assert!(!rules.paused());
        assert!(!tree.lock().screen_open(CHARGEN_MOVIE));
        assert!(tree.lock().chargen_creature.is_none());
        app.update();
        assert_eq!(app.world().resource::<ModuleLists>().stage_area, None);
    }
}
