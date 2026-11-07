//! A conversation's line without a cut, as the dialogue camera shows it: the close-up of the speaker (the shot's sums,
//! `paragon_core::staging::dialogue_shot`, and the speaker's eyes), snapped every frame, the other party hidden meanwhile. It writes the camera's
//! pose (camera/rig.rs) when the line's rig holds the camera.

use crate::coords::to_bevy;
use bevy::prelude::*;

/// Where a creature's eyes are from its place (CCCreature::EyesLocal 0x006A1BF0, turned by its facing at 0x0068D4B0): the
/// midpoint of the bones `eye_Left` and `eye_Right`, else `LeftEye` and `RightEye`, else `Head`, else 1.75 m up.
fn eyes_from(
    creature: Entity,
    feet: Vec3,
    children: &Query<&Children>,
    bones: &Query<(&Name, &GlobalTransform)>,
) -> Vec3 {
    let bone = |name: &str| crate::camera::bone_under(creature, name, children, bones);
    let pair = |a: &str, b: &str| Some((bone(a)? + bone(b)?) * 0.5);
    pair("eye_Left", "eye_Right")
        .or_else(|| pair("LeftEye", "RightEye"))
        .or_else(|| bone("Head"))
        .map_or(Vec3::Z * 1.75, |eyes| eyes - feet)
}

/// The level-of-detail origin a line with no cut puts the area's models at: the dialogue camera's position in the game's space, kept
/// with the line it was placed for (`PlaceDialogueCamera` 0x0068D4B0 writes the camera's position to the area's camera object, +0x550,
/// which `LodManager::UpdateOrigin` 0x006170B0 reads; `ShowLine` 0x0068E250 then runs the pass to the end,
/// `do LodManager::Update(1000) while updatePending`). None while no such line is shown.
#[derive(Resource, Default)]
pub struct LodOrigin(pub Option<(String, u32, Vec3)>);

/// The party member a line with no cut is shot past, kept undrawn: `show_active` writes every creature's visibility back from
/// the script world, so a `Visibility` set here alone would not hold.
#[derive(Component)]
pub struct ShotHidden;

/// A conversation's line without a cut, as the dialogue camera shows it (0x0068D4B0: lib-agent-2,
/// 2026-10-18; DAOLib dev/CUTSCENES.md): a close-up of the speaker, snapped every frame (a new speaker a hard cut),
/// `paragon_core::staging::dialogue_shot` (with no partner, 0.9 m along the speaker's facing), its vertical field of view 40 degrees over the aspect; the other party hidden (alpha 0, 0x0068E0C2)
/// meanwhile. That party is the controlled creature, or the hero when the controlled creature owns the conversation
/// (GetCameraPartner 0x0068D270, GetHeroCreature 0x0068CFA0). A placeable speaker's eyes are 1 m up (not a creature: the
/// cast, slot 4). The bones are last frame's: this runs ahead of the frame's propagation.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn dialogue_view(
    mut commands: Commands,
    world: Res<crate::scripting::ScriptWorld>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    objects: Query<
        (Entity, &crate::scripting::ScriptObject, &Transform),
        Without<crate::render::render_path::PathCamera>,
    >,
    children: Query<&Children>,
    bones: Query<(&Name, &GlobalTransform)>,
    rig: Res<crate::camera::CameraRig>,
    mut pose: ResMut<crate::camera::CameraPose>,
    mut origin: ResMut<LodOrigin>,
    windows: Query<&Window>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut hidden: Local<Option<Entity>>,
) {
    let place = |id: u32| {
        objects
            .iter()
            .find(|(_, o, _)| o.0 == id)
            .map(|(e, _, t)| (e, t.translation, t.rotation * Vec3::Y))
    };
    let partner_place = |id: u32| place(id).map(|(e, at, _)| (e, at));
    let speaking = (cutscenes.playing.is_none())
        .then(|| dialogue.speaker(&world))
        .flatten()
        .and_then(|id| Some((id, place(id)?)));
    let controlled = paragon_core::controlled(&world.0);
    let partner_id = paragon_core::staging::partner_is(
        controlled,
        dialogue.owner().unwrap_or(paragon_core::OBJECT_INVALID),
        world.0.hero(),
        paragon_core::OBJECT_INVALID,
    );
    // No partner (none drawn): the close-up is 0.9 m along the speaker's facing (0x0068D4B0).
    let partner = partner_place(partner_id);
    // The partner is faded to 0 every frame of a line with no cut, before the camera is placed (`Update` 0x0068DDD0 at 0x0068E0C2),
    // whether or not the speaker is there to be shot: a speaker missing ("Missing - tag", ShowLine) leaves the camera where it was
    // and the partner still gone. The party goes back as a line with a cut gives it 1.0 (0x0068DE58), or as the partner changes.
    let no_cut_line = cutscenes.playing.is_none() && dialogue.is_playing();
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
    let Some((speaker, (speaker_entity, at, facing))) = speaking else {
        origin.0 = None;
        return;
    };
    let creature = world
        .0
        .get(speaker)
        .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature);
    // A creature's eyes (turned by its facing, through the bones' world places); anything else is given none (its (0, 0, 1)).
    let eyes = creature.then(|| eyes_from(speaker_entity, at, &children, &bones));
    let (from, look) = paragon_core::staging::dialogue_shot(
        at.to_array(),
        facing.to_array(),
        eyes.map(|e| e.to_array()),
        partner.map(|(_, p)| p.to_array()),
    );
    let (from, look) = (Vec3::from_array(from), Vec3::from_array(look));
    origin.0 = dialogue.current_line().map(|(file, line, ..)| (file, line, from));
    let aspect = windows
        .iter()
        .next()
        .map_or(16.0 / 9.0, |w| w.width() / w.height().max(1.0));
    let fov = paragon_core::staging::dialogue_fov(pillarbox.aspect(aspect)).to_radians();
    if *rig == crate::camera::CameraRig::Line {
        pose.set(
            Transform::from_translation(to_bevy(from)).looking_to(to_bevy(look), Vec3::Y),
            fov,
        );
    }
}
