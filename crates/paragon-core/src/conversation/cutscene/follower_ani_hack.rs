//! `EC::Cutscene::Actor`'s follower animation hack and pose machinery.

mod pose;
mod table;

pub use pose::{PoseRecord, PoseStep, PoseTimer, follower_pose_step, follower_realign, release_rows};
pub use table::{
    AniHack, AniHackRow, AniHacks, FOLLOWER_ANI_HACK_DEFAULT_IDLE, FOLLOWER_ANI_HACK_TABLE, FollowerAniHack,
    apply_follower_ani_hack, strips_with_no_entry,
};

#[cfg(test)]
mod pose_tests;
#[cfg(test)]
mod table_tests;
