use super::{Parts, Which};
use crate::math::{Quat, Vec3};

/// What `LookAt::FillAttackTargetSlot` (0x006CACD0) leaves in the `aimInfo` the eye placement functions take: the crust
/// hook to try first (+0, the front projectile's +0x4A8 when it has a target; 0 as the caller makes it otherwise), and
/// the point to look at in place of any object's eyes (+4, the projectile's destination when it has no target).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimInfo {
    pub hook: u32,
    pub point: Option<Vec3>,
}

/// A model as the host last posed it, what `GetModelEyePlacement` (0x006CA450) reads of it: its crust hooks (id, world
/// place, world rotation; the first of an id is the node `FindCrustHookNode` finds) and its own world rotation.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPose {
    pub hooks: Vec<(i32, Vec3, Quat)>,
    pub turn: Quat,
}

impl ModelPose {
    /// The pose the app's performer wrote into an object; a hook with no rotation given is no turn.
    pub fn of(posed: &crate::world::state::posed::Posed) -> Self {
        Self {
            hooks: posed
                .crust_nodes
                .iter()
                .enumerate()
                .map(|(i, (id, at))| (*id, *at, posed.crust_turns.get(i).map_or(Quat::IDENTITY, |q| *q)))
                .collect(),
            turn: posed.model_turn.unwrap_or(Quat::IDENTITY),
        }
    }
}

/// What the eye placement functions fill in, each part only where they write it (a part they leave is the caller's
/// own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyePlacement {
    /// outPos: the eyes.
    pub position: Vec3,
    /// outRot: the orientation there.
    pub rotation: Option<Quat>,
    /// outUp: the eye offset rotation.
    pub up: Option<Quat>,
}

/// The rotation `GetModelEyePlacement` turns a hook-5 node by, `s_modelEyeRotation` (0x00C35794), made by the static
/// initializer 0x00AD1570: `FromYawPitchRoll(yaw -180 (the float at 0x00B10810), pitch 0, roll -90 (0x00B10B8C))`.
pub fn model_eye_rotation() -> Quat {
    // The floats at 0x00B10810 (-180) and 0x00B10B8C (-90).
    Quat::from_yaw_pitch_roll(-180.0, 0.0, -90.0)
}

/// The crust hooks tried in turn when `aimInfo` names none that the model has (0x006CA4AC to 0x006CA4E6): node 5 (the
/// one whose rotation the offset is taken from), else 6, else 1.
pub const EYE_HOOKS: [i32; 3] = [5, 6, 1];

/// `LookAt::GetModelEyePlacement` (0x006CA450), through `GetModelEyePlacementThiscall` (0x006CAAD0). `aim`'s point
/// answers first, for any model (0x006CA46C: only the place). With no model, none. The node is the model's hook
/// `aim.hook` when `aim` is given and the model has it (the hook-5 flag stays clear), else hook 5 (flag set), 6, 1;
/// none of them, none. The place is the node's world place, the rotation the model's own, and the offset (`outUp`):
/// when the hook-5 flag is set and the body part is off or has no clips (0x006CA568 to 0x006CA597), `conj(model) *
/// ((node * s_modelEyeRotation) * conj(head's rotation))` (0x006CA5BB to 0x006CA643; the head's is the controller at
/// +0x78), else no turn.
pub fn model_eye_placement(
    pose: Option<&ModelPose>,
    parts: Option<&Parts>,
    aim: Option<&AimInfo>,
) -> Option<EyePlacement> {
    if let Some(point) = aim.and_then(|a| a.point) {
        return Some(EyePlacement {
            position: point,
            rotation: None,
            up: None,
        });
    }
    let pose = pose?;
    let (node, hook5) = find_eye_hook(aim, |id| pose.hooks.iter().find(|(h, _, _)| *h == id))?;
    let up = match parts {
        Some(parts) if hook5 && !(parts.switches.in_use()[Which::Body as usize] && parts.body.has_clips()) => {
            let turned = (node.2 * model_eye_rotation()) * parts.head.current().conjugate();
            pose.turn.conjugate() * turned
        }
        _ => Quat::IDENTITY,
    };
    Some(EyePlacement {
        position: node.1,
        rotation: Some(pose.turn),
        up: Some(up),
    })
}

/// `LookAt::GetObjectEyePlacement` (0x006CABF0): the model's placement where it gives one, else (0x006CAC3F) the
/// object's own place (+0x120), the orientation `FromYawPitchRoll(ToAngle(facing), Elevation(facing), 0)` of its facing
/// vector (+0x130), and no turn.
pub fn object_eye_placement(
    pose: Option<&ModelPose>,
    position: Vec3,
    facing: Vec3,
    parts: Option<&Parts>,
    aim: Option<&AimInfo>,
) -> EyePlacement {
    model_eye_placement(pose, parts, aim).unwrap_or(EyePlacement {
        position,
        rotation: Some(Quat::from_yaw_pitch_roll(facing.to_angle(), facing.elevation(), 0.0)),
        up: Some(Quat::IDENTITY),
    })
}

/// `EC::Cutscene::Actor::GetModelPlacement` (0x007D07A0): a cut actor's eyes for its head tracking. It asks the actor's
/// model with no aim (`GetModelEyePlacement` 0x006CA450, the call at 0x007D07D9, `aimInfo` 0). Where the model gives
/// none (0x007D07E3), it gives the actor's own `position` (`Actor::GetPosition` 0x007CDD30, 0x007D07F3) and
/// `orientation` (`Actor::GetOrientation` 0x007CDEA0, 0x007D0809), whole and not just the yaw of its facing, and no
/// turn for the offset (`Vector4f::UnitW` 0x004CC020, 0x007D082B). `RealignOrientation` (0x007D0850) takes all three
/// for the actor itself; `ActionHeadtracking::Update` (0x007D0D00, the call at 0x007D0E13) asks only the place, of the
/// actor looked at, and reads no more of the answer.
///
/// Left: `resetFirst` (0x007D07B4, `ReleaseModelHandle` 0x007D0750), which `RealignOrientation` passes with the actor's
/// +0x161 set. It resets the engine's model (`ResetModel` 0x007CE410), releases the handle's references and clears
/// +0x162 (`Realign::applied`). The host keeps no model handle: the pose is read new from the script world at each
/// call. The cleared +0x162 is read only by `RealignOrientation` with +0x161 clear, and the host makes that call once
/// after a step's times, so the next read follows the next `Step`'s own clear (0x007DD532).
pub fn get_model_placement(
    pose: Option<&ModelPose>,
    parts: Option<&Parts>,
    position: Vec3,
    orientation: Quat,
) -> EyePlacement {
    model_eye_placement(pose, parts, None).unwrap_or(EyePlacement {
        position,
        rotation: Some(orientation),
        up: Some(Quat::IDENTITY),
    })
}

/// Where another object's eyes are for the candidate slots (`GetObjectEyePlacement` with `aim`, outPos alone): its
/// model's hook, else its own place. The model is the object's whatever its class (`CCObject::GetCurrentModel`
/// 0x006958D0 reads the AnimBase every object with a model makes, `CreateAnimBase` 0x00694DB0, a placeable's too), so a
/// placeable is aimed at its hook 5, 6 or 1, and the slot's distance and in-front tests measure to it (`LookAt::Update`
/// 0x006CAD80, LookAt.cpp:722). Of the install's 486 placeable models 278 have hook 1 and one (plc_dummystraw_01_0)
/// hook 5; the rest have none and give their origin.
pub fn eyes_of(world: &crate::world::World, object: u32, aim: Option<&AimInfo>) -> Option<Vec3> {
    world.get(object)?;
    Some(eyes_from_model(world.place(object)?, world.model_state(object)?, aim))
}

/// The target's eye position from its placement and model components.
pub fn eyes_from_model(
    at: &crate::world::state::object::place::Place,
    model: &crate::world::state::object::model_state::ModelState,
    aim: Option<&AimInfo>,
) -> Vec3 {
    if let Some(point) = aim.and_then(|a| a.point) {
        return point;
    }
    let find = |id| model.posed.crust_nodes.iter().find(|(hook, _)| *hook == id);
    find_eye_hook(aim, find).map_or(at.position, |((_, position), _)| *position)
}

fn find_eye_hook<T>(aim: Option<&AimInfo>, find: impl Fn(i32) -> Option<T>) -> Option<(T, bool)> {
    let [five, six, one] = EYE_HOOKS;
    if let Some(node) = aim.and_then(|a| find(a.hook as i32)) {
        return Some((node, false));
    }
    find(five)
        .map(|node| (node, true))
        .or_else(|| find(six).or_else(|| find(one)).map(|node| (node, false)))
}
