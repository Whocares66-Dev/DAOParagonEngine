//! Camera activation and stage look-at adjustments.

use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
use crate::math::{Quat, Vec3};

/// `ActionMakeActiveCamera::Update` (0x007D11E0): an id of -1 leaves the player's active camera as it is; any other id
/// sets it to the actor of that id (`FindActorById` 0x007D0470, the first of it), which clears it if there is none. The
/// camera is held by its actor's id, the first actor of an id being that id's: `ids` are the actors' ids, `current` the
/// camera's.
pub fn make_active_camera(current: Option<u32>, ids: &[u32], id: i32) -> Option<u32> {
    if id == -1 {
        return current;
    }
    let id = id.cast_unsigned();
    ids.contains(&id).then_some(id)
}

/// One place a stage camera looks at, for [`apply_look_at_height`]: its ground delta (`GetGroundDelta` 0x007DC890) and
/// the height of the actor that jumped to it (`FindActorJumpedToPlaceAt` 0x007D0360 then `GetHeight`), none when no
/// actor did.
#[derive(Clone, Copy, Debug)]
pub struct LookPlace {
    pub ground_delta: f32,
    pub actor_height: Option<f32>,
}

/// The places a stage camera's LookingAtSecondary names (`Stage::GetCameraPose` 0x007D1EA0, the `Split` at 0x007D2117):
/// the text cut at each space, the one delimiter (the literal at 0x00AF0CA4 is a space and its terminator), an empty
/// part between two spaces or at either end left out (`ECString::Split` 0x004C4C20 keeps a part only where it has a
/// character). A backslash or a colon is part of a tag.
pub fn look_at_seconds(names: &str) -> impl Iterator<Item = &str> {
    names.split(' ').filter(|tag| !tag.is_empty())
}

/// `ActionJumpToCamera::ApplyLookAtHeight` (0x007DE060): the camera's z added for a LookingAtType of 1 or 3. Each place
/// an actor jumped to counts: its ground delta, and for type 1 the actor's height less 1.75; the sum is divided by the
/// count (a sum of none is 0). `places` are the primary then each secondary, in order.
pub fn apply_look_at_height(looking_at_type: u8, places: &[LookPlace]) -> f32 {
    let (mut sum, mut count) = (0.0f32, 0u32);
    for place in places {
        if let Some(height) = place.actor_height {
            sum += place.ground_delta;
            if looking_at_type == 1 {
                sum += height - LOOK_AT_HEIGHT;
            }
            count += 1;
        }
    }
    if count == 0 { sum } else { sum / count as f32 }
}

/// What `ApplyLookAtPitch` (0x007DE220) reads: the heights and ground deltas of the actors that jumped to the camera's
/// LookingFrom place (A) and its LookingAt place (B), and the two places' world positions.
#[derive(Clone, Copy, Debug)]
pub struct PitchPlaces {
    pub height_a: f32,
    pub ground_delta_a: f32,
    pub ground_delta_b: f32,
    pub height_b: f32,
    pub place_a: Vec3,
    pub place_b: Vec3,
}

/// `ApplyLookAtPitch` (0x007DE220) for a camera at `position` turned `orientation` (the stage-placed pose, a
/// LookingAtType of 2): the new (position, orientation). With d the camera's z less A's, the z becomes `z + d *
/// (heightA / 1.75) - d + groundDeltaA` (0x007DE35C..0x007DE387, the z's sum at 0x007DE3B5). The pitch is
/// `atan(vertical / horizontal)`: the vertical part `heightB - 1.75 + groundDeltaB` less that lift
/// (0x007DE3AF..0x007DE3C1), the horizontal the x and y length of B less the camera's old position projected on the
/// camera's forward (`Vector3::ProjectOnto`, the z taken as 0, 0x007DE3D1); the camera's turn is multiplied on the left
/// by that angle about its own X axis (`FromAxisAngle` 0x004CBC40 of `GetXAxis` 0x004CBCE0, `Multiply` 0x007DE434). As
/// on the x87: `heightB - 1.75 + groundDeltaB` is rounded to a float only once it is whole (0x007DE3B9), and the lift
/// is taken from it into a double (0x007DE3C5); the horizontal's squared sum is rounded to a float before `_CIsqrt`
/// (0x007DE3D7), and the double vertical over it rounded to a float before `_CIatan` (0x007DE3F0), which works it wide
/// and whose answer is rounded to a float (0x007DE3FD). The places come in as world positions: the caller puts each
/// stage place by the stage's pose with [`set_stage_place`](crate::conversation::cutscene::actor::set_stage_place),
/// this function's `RotateVector` and `ADDPS` (0x007DE2E3..0x007DE329). Its fourth lane (+0xAC, 0x007DE2E8) is summed
/// and never read, and the z's `FLDZ` square (0x007DE3D1) adds nothing: neither is written here.
pub fn apply_look_at_pitch(position: Vec3, orientation: Quat, p: &PitchPlaces) -> (Vec3, Quat) {
    let wide = f64::from;
    let Vec3 { x: px, y: py, z: pz } = position;
    let Vec3 {
        x: _,
        y: _,
        z: place_a_z,
    } = p.place_a;
    let d = pz - place_a_z;
    let lift = d * (p.height_a / LOOK_AT_HEIGHT) - d + p.ground_delta_a;
    let Vec3 { x: bx, y: by, z: bz } = p.place_b;
    let v = Vec3::new(bx - px, by - py, bz - pz);
    let forward = orientation.y_axis();
    let Vec3 { x: hx, y: hy, z: _ } = v.project_onto(forward);
    let horizontal = ((wide(hx) * wide(hx) + wide(hy) * wide(hy)) as f32).sqrt();
    let rise = (wide(p.height_b) - wide(LOOK_AT_HEIGHT) + wide(p.ground_delta_b)) as f32;
    let vertical = wide(rise) - wide(lift);
    let angle = wide((vertical / wide(horizontal)) as f32).atan() as f32;
    let right = orientation.x_axis();
    let turned = Quat::from_axis_angle(right, angle) * orientation;
    (Vec3::new(px, py, pz + lift), turned)
}
