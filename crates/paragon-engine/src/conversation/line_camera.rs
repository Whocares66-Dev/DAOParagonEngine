//! A conversation's line without a cut, as the dialogue camera shows it: the close-up of the speaker (the shot's sums,
//! `paragon_core::game_modes::staging::dialogue_shot`, and the speaker's eyes), snapped every frame, the other party
//! hidden meanwhile. It writes the camera's pose (camera/rig.rs) when the line's rig holds the camera.

use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::world::ActiveHero;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// A creature's eyes in its model (`CCCreature::EyesLocal` 0x006A1BF0,
/// `paragon_core::game_modes::staging::eyes_local`): the bind places of its eye nodes, not the bones' places as
/// animated. `dialogue_shot` turns them by the facing.
fn eyes_from(bind: &crate::world::level::EyeBind) -> paragon_core::math::Vec3 {
    paragon_core::game_modes::staging::eyes_local(|name| bind.0.get(name).map(|p| p.core()))
}

/// The level-of-detail origin a line with no cut puts the area's models at: the dialogue camera's position in the
/// game's space, kept with the line it was placed for (`PlaceDialogueCamera` 0x0068D4B0 writes the camera's position to
/// the area's camera object, +0x550, which `LodManager::UpdateOrigin` 0x006170B0 reads; `ShowLine` 0x0068E250 then runs
/// the pass to the end, `do LodManager::Update(1000) while updatePending`). None while no such line is shown.
#[derive(Resource, Default)]
pub struct LodOrigin(pub Option<(String, u32, Vec3)>);

/// The party member a line with no cut is shot past, kept undrawn: `show_active` writes every creature's visibility
/// back from the script world, so a `Visibility` set here alone would not hold.
#[derive(Component)]
pub struct ShotHidden;

/// The rules' answers a line's shot reads ([`dialogue_view`]): the party member the shot is taken past
/// (`GetCameraPartner` 0x0068D270: the controlled creature, or the hero when the controlled creature owns the
/// conversation, `GetHeroCreature` 0x0068CFA0), and whether the speaker is a creature (the cast, slot 4). None where
/// the app has no rules' world.
pub(crate) fn shot_parties(
    party: Option<Res<PartyData>>,
    hero: Option<Res<ActiveHero>>,
    table: Option<Res<Objects>>,
    objects: Query<&Object>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
) -> Option<(u32, bool)> {
    let (party, hero, table) = (party?, hero?, table?);
    let controlled = paragon_core::game::party::selection::controlled(&party);
    let partner = paragon_core::game_modes::staging::partner_is(
        controlled,
        dialogue
            .owner()
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
        hero.0,
        paragon_core::scripting::value::OBJECT_INVALID,
    );
    let creature = dialogue
        .speaker()
        .and_then(|speaker| table.entity(speaker))
        .and_then(|entity| objects.get(entity).ok())
        .is_some_and(|o| o.kind == ObjectType::Creature);
    Some((partner, creature))
}

/// A conversation's line without a cut, as the dialogue camera shows it (0x0068D4B0: lib-agent-2, 2026-10-18; DAOLib
/// dev/CUTSCENES.md): a close-up of the speaker, snapped every frame (a new speaker a hard cut),
/// `paragon_core::game_modes::staging::dialogue_shot` (with no partner, 0.9 m along the speaker's facing), its vertical
/// field of view 40 degrees over the aspect; the other party hidden (alpha 0, 0x0068E0C2) meanwhile. That party is the
/// controlled creature, or the hero when the controlled creature owns the conversation (GetCameraPartner 0x0068D270,
/// GetHeroCreature 0x0068CFA0). A placeable speaker's eyes are 1 m up (not a creature: the cast, slot 4).
pub(crate) fn dialogue_view(
    In(parties): In<Option<(u32, bool)>>,
    mut commands: Commands,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    followed: Option<Res<crate::conversation::cutscene::FollowedLine>>,
    objects: Query<(Entity, &Transform), Without<crate::render::render_path::PathCamera>>,
    index: crate::scripting::ObjectDrawings,
    binds: Query<&crate::world::level::EyeBind>,
    driver: Res<crate::camera::CameraDriver>,
    mut game: ResMut<crate::camera::GameCamera>,
    mut origin: ResMut<LodOrigin>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut hidden: Local<Option<Entity>>,
) {
    let Some((partner_id, creature)) = parties else {
        return;
    };
    let place = |id: u32| {
        objects
            .get(index.entity(id)?)
            .ok()
            .map(|(e, t)| (e, t.translation, t.rotation * Vec3::Y))
    };
    let partner_place = |id: u32| place(id).map(|(e, at, _)| (e, at));
    let cut_pending = crate::conversation::cutscene::FollowedLine::cut_pending(followed.as_deref(), &dialogue);
    let no_cut_line = cutscenes.playing.is_none() && dialogue.is_playing() && !cut_pending;
    let speaking = no_cut_line.then(|| dialogue.speaker()).flatten().and_then(place);
    // No partner (none drawn): the close-up is 0.9 m along the speaker's facing (0x0068D4B0).
    let partner = partner_place(partner_id);
    // The partner is faded to 0 every frame of a line with no cut, before the camera is placed (`Update` 0x0068DDD0 at
    // 0x0068E0C2), whether or not the speaker is there to be shot: a speaker missing ("Missing - tag", ShowLine) leaves
    // the camera where it was and the partner still gone. The party goes back as a line with a cut gives it 1.0
    // (0x0068DE58), or as the partner changes.
    if let Some(entity) = *hidden
        && (!no_cut_line || partner.is_none_or(|(p, _)| p != entity))
    {
        if let Ok(mut party) = commands.get_entity(entity) {
            party.remove::<ShotHidden>();
        }
        *hidden = None;
    }
    if no_cut_line
        && let Some((partner, _)) = partner
        && *hidden != Some(partner)
    {
        commands.entity(partner).insert(ShotHidden);
        *hidden = Some(partner);
    }
    let Some((speaker_entity, at, facing)) = speaking else {
        origin.0 = None;
        return;
    };
    // A creature's eyes (its nodes' bind places in the model); anything else is given none (its (0, 0, 1)).
    let eyes = creature.then(|| eyes_from(binds.get(speaker_entity).unwrap_or(&Default::default())));
    let (from, look) = paragon_core::game_modes::staging::dialogue_shot(
        at.core(),
        facing.core(),
        eyes,
        partner.map(|(_, p)| p.core()),
    );
    let (from, look) = (from.glam(), look.glam());
    origin.0 = dialogue.current_line().map(|(file, line, ..)| (file, line, from));
    // No window with a size yet: nothing is drawn, and the camera has no aspect to divide by.
    let Some(aspect) = pillarbox.aspect() else { return };
    let fov = paragon_core::game_modes::staging::dialogue_fov(aspect);
    if *driver == crate::camera::CameraDriver::Line {
        game.show_looking(from.core(), look.core(), fov);
    }
}
