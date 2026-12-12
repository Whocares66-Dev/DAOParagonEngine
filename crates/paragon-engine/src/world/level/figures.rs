//! Figures that are no creature of the area's: a cutscene's actors, character creation's paperdoll, a portrait's
//! sitter.

use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::world::level::creature_spawn::{ClipRest, ClipTree, spawn_creature};
use crate::world::level::drawing::{DrawAssets, Drawing};
use crate::world::level::hero::Walker;
use crate::world::level::lights::{LevelLights, LevelProbe, ObjectLighting};
use crate::world::level::redraw::{Redress, keep_through_redress};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use paragon_core::world::state::{activity::Activity, object::Object};

/// A cutscene's figures (cutscene.rs's `Figure`: an actor with no creature of the area's) drawn into
/// their own entities, each from its template assembled and animated as an area's creature is, or as
/// its model alone; no object of the script world's.
pub fn draw_figures(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    level_lights: Option<Res<LevelLights>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    (mut bindposes, mut clips, mut graphs): (
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        crate::audio::creature_sound::NamedClips,
        ResMut<Assets<AnimationGraph>>,
    ),
    mut figures: Query<(Entity, &mut crate::conversation::cutscene::Figure)>,
    redressed: Query<(Entity, &Redress, &Transform, &crate::scripting::Draws)>,
    mut doing: Query<(&mut crate::scripting::performer::Performer, &mut Walker), With<Redress>>,
    objects: Query<(&Object, Option<&Activity>)>,
) {
    let Ok(root) = roots.single() else { return };
    if figures.iter().all(|(_, f)| f.drawn) && redressed.is_empty() {
        return;
    }
    let (mut loader, fills_from) = assets.loader(&install.0, &definitions.0, &defaults, *look, level_lights.as_deref());
    let mut d = Drawing {
        loader: &mut loader,
        commands: &mut commands,
        bindposes: &mut bindposes,
        clips: &mut clips.assets,
        names: &mut clips.names,
        graphs: &mut graphs,
        cache: &mut clips.cache,
        lights: level_lights.as_deref(),
        ambient: light.ambient,
        fills_from,
        root,
        made_clips: Vec::new(),
    };
    for (entity, mut figure) in &mut figures {
        if figure.drawn {
            continue;
        }
        figure.drawn = true;
        let transform = Transform::from_translation(figure.at).with_rotation(figure.turn);
        // A figure of a template wears what its actor keeps on of that template's items (Actor::Bind's unmapped branch:
        // LoadFromCreatureTemplate, then ClearUnmaskedSlots, at 0x007E3928; the file's 255 keeps them all).
        let look = (figure.inventory != 255)
            .then(|| crate::creature::character::template_look(&install.0, &figure.template, None))
            .flatten()
            .map(|mut look| {
                let inventory = i32::from(figure.inventory);
                look.equipment
                    .retain(|item| paragon_core::animation::character::cut_keeps(inventory, item.slot));
                look
            });
        // A bare cutscene model (`.mmh`) may contain emitters, `nplt` lights, VFX meshes, or a remote material
        // (`fx*`, `vfx_height_fog_p`, `base_light`, etc.). Inspect the already-cached model once and attach
        // `CutsceneEffect` + `CutsceneVfxDrive` whenever present (skipping VFX meshes in `spawn_meshes` so they
        // are drawn only by `DaoVfxMesh`).
        let has_vfx = figure.bare_model
            && d.loader.draw_model(&figure.template).is_some_and(|model| {
                model.source.has_vfx_parts()
                    || model.nodes().iter().any(|node| {
                        node.mesh.as_ref().is_some_and(|mesh| {
                            let lower = mesh.material.to_ascii_lowercase();
                            let key = lower.strip_suffix(".mao").unwrap_or(&lower);
                            d.loader
                                .object(key)
                                .is_some_and(|o| o.definition == "vfx.mat" && o.pixel_shader == "vfxchunky0.psh")
                        })
                    })
            });
        let (entity, built) = d.draw_figure_with(entity, &figure.template, transform, look.as_ref(), has_vfx);
        // The scale its actor's bind gives the model (Actor::Bind 0x007E36B0, the model's slot 0xAC at 0x007E3B5F).
        if let Some(scale) = figure.scale {
            d.commands
                .entity(entity)
                .insert(transform.with_scale(Vec3::splat(scale)));
        }
        if has_vfx {
            d.commands.entity(entity).insert((
                crate::render::vfx::CutsceneEffect {
                    model: figure.template.clone(),
                    scale: figure.scale.unwrap_or(1.0),
                    crust_target: None,
                },
                crate::render::vfx::CutsceneVfxDrive::default(),
            ));
        }
        d.animate_figure(entity, transform.translation, transform.rotation, &built);
        info!("cutscene figure {}: {} meshes", figure.template, built.drawn);
    }
    // A creature a cut's actor dressed otherwise (`redraw_worn`), its figure drawn again on the entity the cut holds,
    // where it stands. Its walker and pause are made anew: it is frozen with no commands, as the bind and the release
    // leave it.
    for (entity, redress, at, object) in &redressed {
        let Ok((object, _)) = objects.get(object.0) else {
            continue;
        };
        let transform = Transform::from_translation(at.translation).with_rotation(at.rotation);
        // What it is doing goes through its new figure (as the hero's does, `refigure`): its commands, its walk, its
        // drawn state.
        let kept = doing.get_mut(entity).ok().map(|(mut p, mut w)| {
            (
                std::mem::replace(
                    &mut *p,
                    crate::scripting::performer::Performer::new(AnimationNodeIndex::new(0), Default::default()),
                ),
                std::mem::take(&mut *w),
            )
        });
        let (entity, built) = d.draw_figure(entity, &object.resref, transform, Some(&redress.0));
        d.animate_figure(entity, transform.translation, transform.rotation, &built);
        d.commands.entity(entity).remove::<Redress>();
        if let Some((performer, walker)) = kept {
            d.commands
                .queue(move |world: &mut World| keep_through_redress(world, entity, performer, walker));
        }
    }
}

/// Draws newly spawned character creation [`Paperdoll`] figures in the same frame `ui::stage` spawns them, so
/// changing race/gender/class/appearance never leaves a 1-frame empty stage between despawning the old figure and
/// building the replacement.
pub fn draw_paperdolls(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    level_lights: Option<Res<LevelLights>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    (mut bindposes, mut clips, mut graphs): (
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        crate::audio::creature_sound::NamedClips,
        ResMut<Assets<AnimationGraph>>,
    ),
    mut paperdolls: Query<(Entity, &mut Paperdoll)>,
) {
    let Ok(root) = roots.single() else { return };
    if paperdolls.iter().all(|(_, p)| p.drawn) {
        return;
    }
    let (mut loader, fills_from) = assets.loader(&install.0, &definitions.0, &defaults, *look, level_lights.as_deref());
    let mut d = Drawing {
        loader: &mut loader,
        commands: &mut commands,
        bindposes: &mut bindposes,
        clips: &mut clips.assets,
        names: &mut clips.names,
        graphs: &mut graphs,
        cache: &mut clips.cache,
        lights: level_lights.as_deref(),
        ambient: light.ambient,
        fills_from,
        root,
        made_clips: Vec::new(),
    };
    // The character creation stage's paperdoll: the hero's looks as the scripts have them, standing in its pause. It
    // has no look-at (the paperdoll's own update never runs one, lib-agent-2's reading of 0x007B4BB0).
    for (entity, mut paper) in &mut paperdolls {
        if paper.drawn {
            continue;
        }
        paper.drawn = true;
        let template = if paper.look.is_some() {
            "paperdoll"
        } else {
            "default_player"
        };
        let transform = Transform::from_translation(paper.at).with_rotation(paper.turn);
        let (entity, built) = d.draw_figure(entity, template, transform, paper.look.as_ref());
        d.animate_figure(entity, transform.translation, transform.rotation, &built);
        // The walker leaves it be (walk.rs): the stage turns it.
        d.commands
            .entity(built.figure)
            .remove::<crate::creature::lookat::LookAt>();
        d.commands.entity(entity).insert(crate::conversation::cutscene::Acting);
        info!(
            "paperdoll (appearance {}, gender {}): {} meshes",
            paper.appearance, paper.gender, built.drawn
        );
    }
}

/// The figure of character creation's paperdoll (GUIPaperdoll's `PaperCreature`, tag "paperdoll"): drawn by
/// `draw_paperdolls` from the looks it is given, a creature of its own and not the hero's model.
#[derive(Component, Clone)]
pub struct Paperdoll {
    /// The hero's looks; none before a race is chosen, when the figure is the default player's template (as the game
    /// shows a human man in the first page).
    pub look: Option<paragon_assets::Look>,
    /// Its appearance and gender (the template's, for no look).
    pub appearance: i32,
    pub gender: i32,
    pub at: Vec3,
    pub turn: Quat,
    pub drawn: bool,
}

/// The figure a portrait photographs (gui_portrait.rs): drawn by `draw_sitters` into its entity from the looks given, a
/// creature of its own that nothing moves or lights (no clips, no walker, no look-at, no level of detail chosen: its
/// level 0 meshes alone, inferred, #169), on the parent the studio puts it under. A party picker's stage clone
/// (picker_stage.rs) is one too, `posed`.
#[derive(Component)]
pub struct Sitter {
    /// The template or model named where there are no looks.
    pub file: String,
    pub look: Option<paragon_assets::Look>,
    /// The portrait probe's reflection cube, its only probe (whose irradiance is zero).
    pub cube: String,
    pub drawn: bool,
    /// Whether its owner plays clips on it and runs its look-at (`GameModePartyPicker::CreateStageClone` 0x007662A0:
    /// the clone's animation base and its look-at, enabled): its bones are clip targets of a player on its own entity,
    /// which is given its [`ClipTree`], and its figure its look-at (`LookAt::enabled_by_owner`). The portrait's sitter
    /// has neither.
    pub posed: bool,
}

/// Each sitter not yet drawn: its figure under it, lit by no lamp and its probe's cube alone (the studio sets its
/// materials' lights), its rest translations kept for the pose the studio gives its bones.
pub fn draw_sitters(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    look: Res<AreaLook>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut sitters: Query<(Entity, &mut Sitter)>,
) {
    if sitters.iter().all(|(_, s)| s.drawn) {
        return;
    }
    let (mut loader, _) = assets.loader(&install.0, &definitions.0, &defaults, *look, None);
    loader.probes.push(LevelProbe {
        at: Vec3::ZERO,
        irradiance: [0.0; 48],
        cube: String::new(),
        room: None,
    });
    let lighting = ObjectLighting {
        lamps: Vec::new(),
        figure_roles: Vec::new(),
        ambient: Vec3::ZERO,
        probe: Some(0),
        owner_prop: false,
    };
    for (entity, mut sitter) in &mut sitters {
        if sitter.drawn {
            continue;
        }
        sitter.drawn = true;
        loader.probes[0].cube.clone_from(&sitter.cube);
        let built = spawn_creature(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            &sitter.file,
            sitter.look.as_ref(),
            &lighting,
            sitter.posed.then_some(entity),
        );
        commands
            .entity(built.figure)
            .remove::<crate::creature::model_lod::ModelLods>();
        commands
            .entity(entity)
            .insert(ClipRest(built.rest, built.animation_scale, built.rest_rotations));
        if let Some(appearance) = built.appearance.filter(|_| sitter.posed) {
            commands.entity(entity).insert(ClipTree {
                appearance,
                gender: built.gender,
            });
            // No seed: `make` draws nothing from it.
            let look = crate::creature::lookat::make(&install.0, appearance, built.gender, &built.look_bones, 0);
            if let Some(look) = look {
                commands.entity(built.figure).insert(look.enabled_by_owner());
            }
            if let Some(face) = built.face {
                commands.entity(built.figure).insert(face);
            }
        }
        info!("portrait sitter {}: {} meshes", sitter.file, built.drawn);
    }
}
