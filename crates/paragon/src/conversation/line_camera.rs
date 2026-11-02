//! A conversation's line without a cut, as the dialogue camera shows it: the close-up of the speaker (the shot's sums,
//! [`dialogue_shot`], and the speaker's eyes), snapped every frame, the other party hidden meanwhile. It writes the
//! camera after the explore camera has placed it (camera.rs's `PostUpdate` chain).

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

/// A line's shot (0x0068D4B0's sums): the camera's place and its look, the game's, of a speaker at `at` whose eyes are `off`
/// from there, with the partner at `partner`. From the eyes, 0.9 m toward the partner's feet on the flat (a creature),
/// 90% of the way there (anything else), swung 15 degrees; looking back at the eyes 6 cm low and 2 degrees off centre.
fn dialogue_shot(at: Vec3, off: Vec3, partner: Vec3, creature: bool) -> (Vec3, Vec3) {
    let d = (partner - at - off).truncate();
    let v = if creature {
        d.try_normalize().unwrap_or(Vec2::Y) * 0.9
    } else {
        d * 0.9
    };
    let swung = Vec2::from_angle(15f32.to_radians()).rotate(v);
    let aim = Vec2::from_angle(2f32.to_radians()).rotate(swung);
    (at + off + swung.extend(0.0), -aim.extend(0.06))
}

/// The party member a line with no cut is shot past, kept undrawn: `show_active` writes every creature's visibility back from
/// the script world, so a `Visibility` set here alone would not hold.
#[derive(Component)]
pub struct ShotHidden;

/// A conversation's line without a cut, as the dialogue camera shows it (0x0068D4B0: lib-agent-2,
/// 2026-10-18; DAOLib dev/CUTSCENES.md): a close-up of the speaker, snapped every frame (a new speaker a hard cut),
/// [`dialogue_shot`], its vertical field of view 40 degrees over the aspect; the other party hidden (alpha 0, 0x0068E0C2)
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
    mut cameras: Query<(&mut Transform, &mut Projection), With<crate::render::render_path::PathCamera>>,
    windows: Query<&Window>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut hidden: Local<Option<Entity>>,
) {
    let place = |id: u32| {
        objects
            .iter()
            .find(|(_, o, _)| o.0 == id)
            .map(|(e, _, t)| (e, t.translation))
    };
    let speaking = (cutscenes.playing.is_none())
        .then(|| dialogue.speaker(&world))
        .flatten()
        .and_then(|id| Some((id, place(id)?)));
    let controlled = paragon_script::controlled(&world.0);
    let partner_id = if dialogue.owner() == Some(controlled) {
        world.0.hero()
    } else {
        controlled
    };
    let shot = speaking.zip(place(partner_id));
    // The party goes back as a line with a cut gives it 1.0 (0x0068DE58), or as the partner changes.
    if let Some(entity) = *hidden
        && shot.is_none_or(|(_, (partner, _))| partner != entity)
    {
        if let Ok(mut partner) = commands.get_entity(entity) {
            partner.remove::<ShotHidden>();
        }
        *hidden = None;
    }
    let Some(((speaker, (speaker_entity, at)), (partner, toward))) = shot else {
        return;
    };
    if *hidden != Some(partner) {
        commands.entity(partner).insert(ShotHidden);
        *hidden = Some(partner);
    }
    let creature = world
        .0
        .get(speaker)
        .is_some_and(|o| o.kind == paragon_script::ObjectType::Creature);
    let off = if creature {
        eyes_from(speaker_entity, at, &children, &bones)
    } else {
        Vec3::Z
    };
    let (from, look) = dialogue_shot(at, off, toward, creature);
    let aspect = windows
        .iter()
        .next()
        .map_or(16.0 / 9.0, |w| w.width() / w.height().max(1.0));
    let fov = (40.0 / pillarbox.aspect(aspect)).to_radians();
    // Bevy's (x, y, z) is the game's (x, z, -y).
    let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
    for (mut camera, mut projection) in &mut cameras {
        *camera = Transform::from_translation(bevy(from)).looking_to(bevy(look), Vec3::Y);
        if let Projection::Perspective(p) = projection.as_mut() {
            p.fov = fov;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_shot_from_the_speakers_eyes_toward_the_partners_feet() {
        let eyes = Vec3::new(0.0, 0.0, 1.7);
        let (from, look) = super::dialogue_shot(Vec3::ZERO, eyes, Vec3::new(5.0, 0.0, 0.0), true);
        let turned = 15f32.to_radians();
        assert!((from - Vec3::new(0.9 * turned.cos(), 0.9 * turned.sin(), 1.7)).length() < 1e-5);
        let aim = 17f32.to_radians();
        assert!((look - Vec3::new(-0.9 * aim.cos(), -0.9 * aim.sin(), -0.06)).length() < 1e-5);
        // A placeable's: 90% of the way, unnormalised, and its 1 m up.
        let (from, _) = super::dialogue_shot(Vec3::ZERO, Vec3::Z, Vec3::new(10.0, 0.0, 0.0), false);
        assert!((from - Vec3::new(9.0 * turned.cos(), 9.0 * turned.sin(), 1.0)).length() < 1e-5);
    }
}
