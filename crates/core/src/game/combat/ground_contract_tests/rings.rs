//! The ground's requirements: the melee rings (the ground page's properties 1 to 5), a file a mechanism under `rings/`.
//! A test builds a target's rings as its model's build does, claims and finds places on them as the melee approach and
//! the swing do, refreshes them as the owner's update does, ends commands as the shared end does, and reads what the
//! approach is given (a point, or none: its -5), what a script is given (GetMeleeRingPosition, GetCreaturesInMeleeRing)
//! and the strike point a turn and a swing aim at.
//!
//! Every creature here stands in the hero's area and faces +Y, so a bearing (degrees clockwise from +Y) is also a
//! direction from its facing. A place p of a ring spans the bearings 9p to 9p + 9 from the ring's centre; the claim's
//! point stands on the place's middle ray, at 9p + 4.5. The fixtures' install is [`Book`].

use crate::game::combat::contract_support::*;

mod approach;
mod build;
mod claim;
mod reads;
mod refresh;
mod release;
