//! Figures that are no creature of the area's: a cutscene's actors, character creation's paperdoll, a portrait's
//! sitter.

use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::world::level::creature_spawn::{ClipRest, ClipTree, spawn_creature};
use crate::world::level::drawing::{DrawAssets, Drawing};
use crate::world::level::hero::Walker;
use crate::world::level::lights::{LevelLights, LevelProbe, ObjectLighting};
use crate::world::level::loader::{Cache, Loader};
use crate::world::level::redraw::{Redress, keep_through_redress};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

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
    mut paperdolls: Query<(Entity, &mut Paperdoll)>,
    mut idles: Local<HashMap<(String, String), Option<(Handle<AnimationClip>, f32)>>>,
    redressed: Query<(Entity, &Redress, &Transform, &crate::scripting::ScriptObject)>,
    mut doing: Query<(&mut crate::scripting::performer::Performer, &mut Walker), With<Redress>>,
    world: Option<Res<crate::scripting::ScriptWorld>>,
) {
    let Ok(root) = roots.single() else { return };
    if figures.iter().all(|(_, f)| f.drawn) && paperdolls.iter().all(|(_, p)| p.drawn) && redressed.is_empty() {
        return;
    }
    let (lamps, fills_from) = level_lights
        .as_ref()
        .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        instances: &mut assets.instances,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps,
        probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    let mut d = Drawing {
        loader: &mut loader,
        commands: &mut commands,
        bindposes: &mut bindposes,
        clips: &mut clips.assets,
        names: &mut clips.names,
        graphs: &mut graphs,
        idles: &mut idles,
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
        let placed = crate::world::area::Placed {
            template: figure.template.clone(),
            tag: figure.template.clone(),
            at: figure.at,
            turn: figure.turn,
            active: true,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        };
        // A figure of a template wears what its actor keeps on of that template's items (Actor::Bind's unmapped branch:
        // LoadFromCreatureTemplate, then ClearUnmaskedSlots, at 0x007E3928; the file's 255 keeps them all).
        let look = (figure.inventory != 255)
            .then(|| crate::creature::character::template_look(&install.0, &figure.template, Vec::new()))
            .flatten()
            .map(|mut look| {
                let inventory = i32::from(figure.inventory);
                look.equipment
                    .retain(|item| paragon_core::animation::character::cut_keeps(inventory, item.slot));
                look
            });
        let (entity, built) = d.draw_creature_into(entity, &placed, look.as_ref());
        // The scale its actor's bind gives the model (Actor::Bind 0x007E36B0, the model's slot 0xAC at 0x007E3B5F).
        if let Some(scale) = figure.scale {
            d.commands.entity(entity).insert(
                Transform::from_translation(figure.at)
                    .with_rotation(figure.turn)
                    .with_scale(Vec3::splat(scale)),
            );
        }
        d.animate_creature(entity, &placed, &built);
        info!("cutscene figure {}: {} meshes", figure.template, built.drawn);
    }
    // A creature a cut's actor dressed otherwise (`redraw_worn`), its figure drawn again on the entity the cut holds, where it
    // stands. Its walker and pause are made anew: it is frozen with no commands, as the bind and the release leave it.
    for (entity, redress, at, object) in &redressed {
        let Some(o) = world.as_ref().and_then(|w| w.0.get(object.0)) else {
            continue;
        };
        let placed = crate::world::area::Placed {
            template: o.resref.clone(),
            tag: o.tag.clone(),
            at: at.translation,
            turn: at.rotation,
            active: o.active,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        };
        // What it is doing goes through its new figure (as the hero's does, `refigure`): its commands, its walk, its drawn state.
        let kept = doing.get_mut(entity).ok().map(|(mut p, mut w)| {
            (
                std::mem::replace(
                    &mut *p,
                    crate::scripting::performer::Performer::new(AnimationNodeIndex::new(0), Default::default()),
                ),
                std::mem::take(&mut *w),
            )
        });
        let (entity, built) = d.draw_creature_into(entity, &placed, Some(&redress.0));
        d.animate_creature(entity, &placed, &built);
        d.commands.entity(entity).remove::<Redress>();
        if let Some((performer, walker)) = kept {
            d.commands
                .queue(move |world: &mut World| keep_through_redress(world, entity, performer, walker));
        }
    }
    // The character creation stage's paperdoll: the hero's looks as the scripts have them, standing in its pause. It has no
    // look-at (the paperdoll's own update never runs one, lib-agent-2's reading of 0x007B4BB0).
    for (entity, mut paper) in &mut paperdolls {
        if paper.drawn {
            continue;
        }
        paper.drawn = true;
        let placed = crate::world::area::Placed {
            template: if paper.look.is_some() {
                "paperdoll"
            } else {
                "default_player"
            }
            .into(),
            tag: "paperdoll".into(),
            at: paper.at,
            turn: paper.turn,
            active: true,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        };
        let (entity, built) = d.draw_creature_into(entity, &placed, paper.look.as_ref());
        d.animate_creature(entity, &placed, &built);
        // The walker leaves it be (walk.rs): the stage turns it.
        d.commands
            .entity(built.figure)
            .remove::<crate::creature::lookat::LookAt>();
        d.commands.entity(entity).insert(crate::conversation::cutscene::Acting);
        info!("paperdoll: {} meshes", built.drawn);
    }
}

/// The figure of character creation's paperdoll (GUIPaperdoll's `PaperCreature`, tag "paperdoll"): drawn by `draw_figures`
/// from the looks it is given, a creature of its own and not the hero's model.
#[derive(Component, Clone)]
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub struct Paperdoll {
    /// The hero's looks; none before a race is chosen, when the figure is the default player's template (as the game shows
    /// a human man in the first page).
    pub look: Option<daolib_sys::Look>,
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
    pub look: Option<daolib_sys::Look>,
    /// The portrait probe's reflection cube, its only probe (whose irradiance is zero).
    pub cube: String,
    pub drawn: bool,
    /// Whether its owner plays clips on it and runs its look-at (`GameModePartyPicker::CreateStageClone` 0x007662A0: the
    /// clone's animation base and its look-at, enabled): its bones are clip targets of a player on its own entity, which
    /// is given its [`ClipTree`], and its figure its look-at (`LookAt::enabled_by_owner`). The portrait's sitter has neither.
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
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        instances: &mut assets.instances,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps: Vec::new(),
        probes: Vec::new(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    for (entity, mut sitter) in &mut sitters {
        if sitter.drawn {
            continue;
        }
        sitter.drawn = true;
        loader.probes = vec![LevelProbe {
            at: Vec3::ZERO,
            irradiance: [0.0; 48],
            cube: sitter.cube.clone(),
            room: None,
        }];
        let lighting = ObjectLighting {
            lamps: Vec::new(),
            ambient: Vec3::ZERO,
            probe: Some(0),
            owner_prop: false,
        };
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
            .insert(ClipRest(built.rest.clone(), built.animation_scale));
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
        }
        info!("portrait sitter {}: {} meshes", sitter.file, built.drawn);
    }
}
