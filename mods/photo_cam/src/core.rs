//! Pure deterministic Photo Cam core logic (free-fly kinematics and session state machine).

pub mod fly_camera;
pub mod session;

pub use fly_camera::{FlyCamera, FlyInput, FlyLimits, FlyPose};
pub use session::{GameCameraSnapshot, LockedResult, Session, ToggledResult};
