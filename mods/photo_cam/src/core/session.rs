//! Photo Cam session lifecycle matching `DAOPhotoCam/src/core/Session.h` & `Session.cpp`.

use super::fly_camera::{FlyCamera, FlyLimits, FlyPose};

/// Snapshot of the game camera when Photo Cam is requested.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameCameraSnapshot {
    pub present: bool,
    pub tactical: bool,
    pub loading: bool,
    pub view: FlyPose,
    pub fov_degrees: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggledResult {
    Started,
    Stopped,
    NoCamera,
    Tactical,
}

impl ToggledResult {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Stopped => "stopped",
            Self::NoCamera => "not started, no camera",
            Self::Tactical => "not started, the tactical view",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockedResult {
    Locked,
    Unlocked,
    Off,
}

/// Active Photo Cam session holding the free-fly camera, lock state, and saved game camera snapshot.
#[derive(Clone, Debug, Default)]
pub struct Session {
    fly: Option<FlyCamera>,
    taken: Option<GameCameraSnapshot>,
    locked: bool,
}

impl Session {
    pub fn active(&self) -> bool {
        self.fly.is_some()
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn set_locked(&mut self, locked: bool) -> bool {
        if !self.active() {
            return false;
        }
        self.locked = locked;
        true
    }

    pub fn toggle_lock(&mut self) -> LockedResult {
        if !self.active() {
            return LockedResult::Off;
        }
        self.locked = !self.locked;
        if self.locked {
            LockedResult::Locked
        } else {
            LockedResult::Unlocked
        }
    }

    pub fn fly(&self) -> Option<&FlyCamera> {
        self.fly.as_ref()
    }

    pub fn fly_mut(&mut self) -> Option<&mut FlyCamera> {
        self.fly.as_mut()
    }

    pub fn toggle(&mut self, game: GameCameraSnapshot) -> ToggledResult {
        if self.active() {
            self.end();
            return ToggledResult::Stopped;
        }
        if !game.present || game.loading {
            return ToggledResult::NoCamera;
        }
        if game.tactical {
            return ToggledResult::Tactical;
        }
        self.taken = Some(game);
        self.fly = Some(FlyCamera::new(game.view, game.fov_degrees, None, FlyLimits::default()));
        self.locked = false;
        ToggledResult::Started
    }

    pub fn end(&mut self) -> Option<GameCameraSnapshot> {
        self.fly.take()?;
        self.locked = false;
        self.taken.take()
    }

    /// Formats the state payload expected by `photocam.swf`'s `_root.refresh(answer)` and `PhotoCam_GetState`:
    /// `"locked|fov|fovMin|fovMax|speed|speedMin|speedMax"` or `"off"`.
    pub fn panel_state_string(&self) -> String {
        let Some(fly) = self.fly else {
            return "off".to_owned();
        };
        let limits = fly.limits();
        format!(
            "{}|{:.3}|{:.3}|{:.3}|{:.3}|{:.3}|{:.3}",
            u8::from(self.locked),
            fly.fov_degrees(),
            limits.min_fov,
            limits.max_fov,
            fly.speed(),
            limits.min_speed,
            limits.max_speed,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_plugin::prelude::Vec3;

    fn close_cam() -> GameCameraSnapshot {
        GameCameraSnapshot {
            present: true,
            tactical: false,
            loading: false,
            view: FlyPose {
                eye: Vec3::new(1.0, 2.0, 3.0),
                heading: 0.5,
                pitch: -0.2,
            },
            fov_degrees: 55.0,
        }
    }

    #[test]
    fn refuses_tactical_or_missing_camera_and_roundtrips_lock_and_state_string() {
        let mut s = Session::default();
        assert_eq!(s.panel_state_string(), "off");
        assert_eq!(s.toggle_lock(), LockedResult::Off);

        let mut tactical = close_cam();
        tactical.tactical = true;
        assert_eq!(s.toggle(tactical), ToggledResult::Tactical);
        assert!(!s.active());

        let mut missing = close_cam();
        missing.present = false;
        assert_eq!(s.toggle(missing), ToggledResult::NoCamera);

        assert_eq!(s.toggle(close_cam()), ToggledResult::Started);
        assert!(s.active());
        assert_eq!(s.fly().unwrap().fov_degrees(), 55.0);
        assert_eq!(s.toggle_lock(), LockedResult::Locked);
        assert!(s.panel_state_string().starts_with("1|55.000|"));

        assert_eq!(s.toggle(GameCameraSnapshot::default()), ToggledResult::Stopped);
        assert!(!s.active());
        assert!(!s.is_locked());
    }
}
