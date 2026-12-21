//! Remote / MCP tool descriptors, argument parsers, and pose math for Photo Cam
//! (matching `DAOPhotoCam`'s Eluvian tools: `photocam_state`, `photocam_toggle`,
//! `photocam_lock`, `photocam_pose`, and `photocam_move`).

use paragon_mod_sdk::remote::{LookTarget, parse_args_object, parse_finite_f32, parse_look_target, parse_vec3};
use paragon_mod_sdk::serde_json::{self, Value, json};
use paragon_mod_sdk::{RemoteToolSpec, Vec3};

use crate::core::{FlyCamera, FlyPose, Session, ToggledResult};

pub const TOOL_STATE: &str = "photocam_state";
pub const TOOL_TOGGLE: &str = "photocam_toggle";
pub const TOOL_LOCK: &str = "photocam_lock";
pub const TOOL_POSE: &str = "photocam_pose";
pub const TOOL_MOVE: &str = "photocam_move";

/// Default vertical offset (metres above feet) when `lookAt` targets an object/creature ID.
pub const DEFAULT_OBJECT_LOOK_HEIGHT: f32 = 1.5;

const MIN_LOOK_DISTANCE: f32 = 0.1;

const WHILE_ON_NOTE: &str = " While photo cam is on, the world is paused, the interface is hidden, and \
`photocam_*` tools control the free camera. `facingDegrees` matches Dragon Age's facing (0 along -Y, \
growing clockwise seen from above); `pitchDegrees` is 0 level, positive up.";

/// Converts `FlyPose::heading` (radians from `+X` toward `+Y`) to Dragon Age's `facingDegrees`
/// (0 along `-Y`, growing clockwise seen from above, wrapped to `(-180, 180]`).
pub fn facing_of(heading_radians: f32) -> f32 {
    let mut deg = (-90.0 - heading_radians.to_degrees()) % 360.0;
    if deg > 180.0 {
        deg -= 360.0;
    } else if deg <= -180.0 {
        deg += 360.0;
    }
    deg
}

/// Converts Dragon Age's `facingDegrees` to `FlyPose::heading` (radians from `+X` toward `+Y`).
pub fn heading_of(facing_degrees: f32) -> f32 {
    (-90.0 - facing_degrees).to_radians()
}

/// All 5 MCP tool specs registered by Photo Cam on `init()`.
pub fn tool_specs() -> Vec<RemoteToolSpec> {
    let num = |desc: &str| json!({ "type": "number", "description": desc });
    vec![
        RemoteToolSpec::new(
            TOOL_STATE,
            format!(
                "Photo cam's state: whether the game is in a camera mode where photo cam can start \
                 (`available`), whether it is on and locked, and while on, `eye`, `facingDegrees`, \
                 `pitchDegrees`, `fovDegrees`, and `speed` (metres/sec).{WHILE_ON_NOTE}"
            ),
            json!({ "type": "object", "properties": {} }).to_string(),
        )
        .read_only(),
        RemoteToolSpec::new(
            TOOL_TOGGLE,
            format!(
                "Turns photo cam (the free-fly camera) on or off, just like pressing F8. Starts from \
                 the current close camera in explore/combat mode (not tactical view), pauses the world, \
                 hides the HUD, and returns photo cam's state. Place the view with `photocam_pose` or \
                 `photocam_move`.{WHILE_ON_NOTE}"
            ),
            json!({
                "type": "object",
                "properties": {
                    "on": {
                        "type": "boolean",
                        "description": "true to turn on, false to turn off; omit to toggle."
                    }
                }
            })
            .to_string(),
        ),
        RemoteToolSpec::new(
            TOOL_LOCK,
            "Locks or unlocks photo cam's view against keyboard/mouse input (like F7). `photocam_pose` \
             and `photocam_move` still work while locked. Only while photo cam is on. Returns state.",
            json!({
                "type": "object",
                "properties": {
                    "locked": {
                        "type": "boolean",
                        "description": "true to lock, false to unlock; omit to toggle."
                    }
                }
            })
            .to_string(),
        ),
        RemoteToolSpec::new(
            TOOL_POSE,
            "Sets photo cam's exact pose: position (`eye`), look angles (`facingDegrees`, `pitchDegrees`), \
             `fovDegrees`, and `speed`. Omitted fields keep their current values; values are clamped to \
             photo cam's limits.\n\n\
             To frame a point or object, pass `lookAt` (`{x, y, z}`, `[x, y, z]`, or object ID like \
             `\"0x7d9\"` / `2009`):\n\
             - alone or with `eye`: turns the camera from `eye` to face `lookAt`.\n\
             - with `distance`: places `eye` that far from `lookAt` along `facingDegrees`/`pitchDegrees`.\n\n\
             Applies immediately before returning so a subsequent `paragon_screenshot` shows the new view.",
            json!({
                "type": "object",
                "properties": {
                    "eye": { "description": "Camera position in world metres (Z-up): {x, y, z} or [x, y, z]." },
                    "facingDegrees": num("Look facing in Dragon Age degrees (0 along -Y, clockwise from above)."),
                    "pitchDegrees": num("Look pitch in degrees above horizon (-89 to 89; negative looks down)."),
                    "lookAt": { "description": "World point ({x, y, z} or [x, y, z]) or object/creature ID (\"0x7d9\", \"2009\", or 2009)." },
                    "distance": num("With `lookAt`: metres from aim point (>= 0.1) along facing/pitch."),
                    "height": num("With `lookAt`: metres above target point/feet (default 1.5 for objects, 0 for points)."),
                    "fovDegrees": num("Vertical field of view in degrees (15 to 120)."),
                    "speed": num("Flying speed in metres per second (0.5 to 40).")
                }
            })
            .to_string(),
        ),
        RemoteToolSpec::new(
            TOOL_MOVE,
            "Moves photo cam by an exact step in metres without rotating: `forward` along look direction, \
             `right` horizontally to the camera's right, and `up` along world +Z. Only while photo cam is on.",
            json!({
                "type": "object",
                "properties": {
                    "forward": num("Metres forward (negative moves backward)."),
                    "right": num("Metres horizontally right (negative moves left)."),
                    "up": num("Metres straight up along world +Z (negative moves down).")
                }
            })
            .to_string(),
        ),
    ]
}

/// Formats Photo Cam's state as JSON matching `DAOPhotoCam`'s `StateJson`.
pub fn state_json(session: &Session, available: bool) -> String {
    let mut obj = serde_json::Map::new();
    obj.insert("available".into(), json!(available));
    obj.insert("on".into(), json!(session.active()));
    obj.insert("locked".into(), json!(session.is_locked()));
    if let Some(fly) = session.fly() {
        let pose = fly.current();
        obj.insert(
            "eye".into(),
            json!({ "x": pose.eye.x, "y": pose.eye.y, "z": pose.eye.z }),
        );
        obj.insert("facingDegrees".into(), json!(facing_of(pose.heading)));
        obj.insert("pitchDegrees".into(), json!(pose.pitch.to_degrees()));
        obj.insert("fovDegrees".into(), json!(fly.fov_degrees()));
        obj.insert("speed".into(), json!(fly.speed()));
    }
    Value::Object(obj).to_string()
}

pub fn refusal_message(result: ToggledResult) -> &'static str {
    match result {
        ToggledResult::NoCamera => {
            "photocam_toggle: photo cam can only start in explore or combat mode when the game camera is active."
        }
        ToggledResult::Tactical => {
            "photocam_toggle: photo cam cannot start from the tactical overview; zoom into the close view first."
        }
        ToggledResult::Started | ToggledResult::Stopped => "",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseRequest {
    pub eye: Option<Vec3>,
    pub facing_degrees: Option<f32>,
    pub pitch_degrees: Option<f32>,
    pub fov_degrees: Option<f32>,
    pub speed: Option<f32>,
    pub look_at: Option<LookTarget>,
    pub distance: Option<f32>,
    pub height: Option<f32>,
}

pub fn parse_pose(args_json: &str) -> Result<PoseRequest, String> {
    let map = parse_args_object(args_json, TOOL_POSE)?;
    let mut req = PoseRequest::default();
    for (key, val) in &map {
        if val.is_null() {
            continue;
        }
        match key.as_str() {
            "eye" => req.eye = Some(parse_vec3(val, TOOL_POSE, "eye")?),
            "facingDegrees" => req.facing_degrees = Some(parse_finite_f32(val, TOOL_POSE, "facingDegrees")?),
            "pitchDegrees" => req.pitch_degrees = Some(parse_finite_f32(val, TOOL_POSE, "pitchDegrees")?),
            "fovDegrees" => req.fov_degrees = Some(parse_finite_f32(val, TOOL_POSE, "fovDegrees")?),
            "speed" => req.speed = Some(parse_finite_f32(val, TOOL_POSE, "speed")?),
            "distance" => {
                let d = parse_finite_f32(val, TOOL_POSE, "distance")?;
                if d < MIN_LOOK_DISTANCE {
                    return Err(format!(
                        "{TOOL_POSE}: `distance` must be at least {MIN_LOOK_DISTANCE} metres."
                    ));
                }
                req.distance = Some(d);
            }
            "height" => req.height = Some(parse_finite_f32(val, TOOL_POSE, "height")?),
            "lookAt" => req.look_at = Some(parse_look_target(val, TOOL_POSE, "lookAt")?),
            other => return Err(format!("{TOOL_POSE}: unknown argument `{other}`.")),
        }
    }

    if (req.distance.is_some() || req.height.is_some()) && req.look_at.is_none() {
        return Err(format!("{TOOL_POSE}: `distance` and `height` require `lookAt`."));
    }
    if req.look_at.is_some() && req.distance.is_some() && req.eye.is_some() {
        return Err(format!(
            "{TOOL_POSE}: `lookAt` with `distance` places `eye` automatically; omit either `eye` or `distance`."
        ));
    }
    if req.look_at.is_some() && req.distance.is_none() && (req.facing_degrees.is_some() || req.pitch_degrees.is_some())
    {
        return Err(format!(
            "{TOOL_POSE}: `lookAt` without `distance` computes `facingDegrees` and `pitchDegrees`; omit them or supply `distance`."
        ));
    }
    Ok(req)
}

pub fn aim_of(req: &PoseRequest, target_pos: Vec3) -> Vec3 {
    let default_height = match req.look_at {
        Some(LookTarget::Object(_)) => DEFAULT_OBJECT_LOOK_HEIGHT,
        _ => 0.0,
    };
    target_pos + Vec3::Z * req.height.unwrap_or(default_height)
}

pub fn apply_pose(fly: &mut FlyCamera, req: &PoseRequest, aim: Option<Vec3>) -> Result<(), String> {
    let mut pose = fly.current();
    if let Some(eye) = req.eye {
        pose.eye = eye;
    }
    if let Some(facing) = req.facing_degrees {
        pose.heading = heading_of(facing);
    }
    if let Some(pitch) = req.pitch_degrees {
        pose.pitch = pitch.to_radians();
    }

    if let Some(aim) = aim {
        if let Some(distance) = req.distance {
            let clamped = FlyPose {
                eye: pose.eye,
                heading: pose.heading,
                pitch: pose.pitch.clamp(-fly.limits().max_pitch, fly.limits().max_pitch),
            };
            pose.eye = aim - FlyCamera::forward(clamped) * distance;
        } else {
            let delta = aim - pose.eye;
            let horiz = (delta.x * delta.x + delta.y * delta.y).sqrt();
            if delta.length() < 1e-4 {
                return Err(format!("{TOOL_POSE}: `eye` and `lookAt` are the same point."));
            }
            if horiz > 1e-5 {
                pose.heading = delta.y.atan2(delta.x);
            }
            pose.pitch = delta.z.atan2(horiz);
        }
    }

    fly.place(pose);
    if let Some(fov) = req.fov_degrees {
        fly.set_fov(fov);
    }
    if let Some(speed) = req.speed {
        fly.set_speed(speed);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveRequest {
    pub forward: f32,
    pub right: f32,
    pub up: f32,
}

pub fn parse_move(args_json: &str) -> Result<MoveRequest, String> {
    let map = parse_args_object(args_json, TOOL_MOVE)?;
    let mut req = MoveRequest::default();
    for (key, val) in &map {
        if val.is_null() {
            continue;
        }
        match key.as_str() {
            "forward" => req.forward = parse_finite_f32(val, TOOL_MOVE, "forward")?,
            "right" => req.right = parse_finite_f32(val, TOOL_MOVE, "right")?,
            "up" => req.up = parse_finite_f32(val, TOOL_MOVE, "up")?,
            other => return Err(format!("{TOOL_MOVE}: unknown argument `{other}`.")),
        }
    }
    Ok(req)
}

pub fn apply_move(fly: &mut FlyCamera, req: MoveRequest) {
    let mut pose = fly.current();
    pose.eye += FlyCamera::forward(pose) * req.forward + FlyCamera::right(pose) * req.right + Vec3::Z * req.up;
    fly.place(pose);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::FlyLimits;

    #[test]
    fn facing_roundtrip_matches_dao_convention() {
        // Facing 0 looks along -Y -> heading = -90 deg.
        let h0 = heading_of(0.0);
        let fwd = FlyCamera::forward(FlyPose {
            eye: Vec3::ZERO,
            heading: h0,
            pitch: 0.0,
        });
        assert!(fwd.x.abs() < 1e-5);
        assert!((fwd.y + 1.0).abs() < 1e-5);
        assert!(facing_of(h0).abs() < 1e-4);

        for deg in [-135.0, -51.4, 0.0, 45.0, 90.0, 180.0] {
            let round = facing_of(heading_of(deg));
            assert!((round - deg).abs() < 1e-3, "deg={deg}, round={round}");
        }
    }

    #[test]
    fn parse_pose_look_at_and_orbit_distance() {
        let mut fly = FlyCamera::new(FlyPose::default(), 55.0, Some(4.0), FlyLimits::default());

        // Aim from eye (0, 0, 2) toward point (10, 0, 2) -> heading 0 (+X, facing -90), pitch 0.
        let req = parse_pose(r#"{"eye": [0, 0, 2], "lookAt": {"x": 10, "y": 0, "z": 2}}"#).unwrap();
        let aim = aim_of(&req, Vec3::new(10.0, 0.0, 2.0));
        apply_pose(&mut fly, &req, Some(aim)).unwrap();
        assert!((fly.current().heading - 0.0).abs() < 1e-4);
        assert!((fly.current().pitch - 0.0).abs() < 1e-4);

        // Orbit object 0x7d9 at (5, 5, 0) from distance 4 facing 0 (looking -Y) -> eye at (5, 9, 1.5).
        let orbit = parse_pose(r#"{"lookAt": "0x7d9", "distance": 4, "facingDegrees": 0, "pitchDegrees": 0}"#).unwrap();
        assert_eq!(orbit.look_at, Some(LookTarget::Object(0x7d9)));
        let aim = aim_of(&orbit, Vec3::new(5.0, 5.0, 0.0));
        apply_pose(&mut fly, &orbit, Some(aim)).unwrap();
        let eye = fly.current().eye;
        assert!((eye.x - 5.0).abs() < 1e-4);
        assert!((eye.y - 9.0).abs() < 1e-4);
        assert!((eye.z - 1.5).abs() < 1e-4);
    }

    #[test]
    fn parse_pose_rejects_conflicting_arguments() {
        assert!(parse_pose(r#"{"eye":[0,0,0],"lookAt":[1,0,0],"distance":3}"#).is_err());
        assert!(parse_pose(r#"{"lookAt":[1,0,0],"facingDegrees":45}"#).is_err());
        assert!(parse_pose(r#"{"distance":3}"#).is_err());
    }

    #[test]
    fn apply_move_translates_along_camera_axes() {
        let mut fly = FlyCamera::new(
            FlyPose {
                eye: Vec3::new(1.0, 2.0, 3.0),
                heading: 0.0,
                pitch: 0.0,
            },
            50.0,
            Some(4.0),
            FlyLimits::default(),
        );
        let req = parse_move(r#"{"forward": 2.0, "right": 1.5, "up": -0.5}"#).unwrap();
        apply_move(&mut fly, req);
        let eye = fly.current().eye;
        assert!((eye.x - 3.0).abs() < 1e-5);
        assert!((eye.y - 0.5).abs() < 1e-5);
        assert!((eye.z - 2.5).abs() < 1e-5);
    }
}
