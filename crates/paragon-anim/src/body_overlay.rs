//! The body overlay: the arms held a little off the body, the bust's weight on a woman in armour.
//!
//! One clip, row 99 of the Animations table (`bodyoverlay`, an override clip of the humanoid overlay tree), is played
//! over the body at a weight several askers decide together. Each asker has a slot; a slot's request either raises the
//! overlay (the largest raise wins) or scales it (every scale multiplies). The creature asks two slots itself, from its
//! race, its gender and the armour on its chest, and gives both 0 while its movement controller is in combat speed, so
//! the overlay fades out as the combat trees go on and back as they go off.
//!
//! What this holds: [`WeightRequests`] (the animation's request list, `AnimWeightRequests` at `AnimBase+0x208`) and
//! [`OverlayAsks`], a creature's overlay as its asks leave it: the requests, what the two slots were last asked, and
//! the weight on its way to what they come to.
//!
//! What happens, in order, at an ask (`AnimWeightRequests::SetRequest` 0x007F4D10, `Apply` 0x007F4A50):
//! 1. The slot's request is filed.
//! 2. The requests are combined into one weight ([`WeightRequests::combined`]).
//! 3. The first time, the clip is played at that weight over the asker's blend; after that only its weight is moved.
//!
//! The creature's own two slots are `CCCreature::SetBodyOverlayWeightSlot0` 0x006A6D90 and `...Slot1` 0x006A6F60,
//! asked by `BuildModel` 0x006BDC70, `ApplyWieldModelTrees` 0x006B78D0 and `SetCombatTrees` 0x006A7F30. The app
//! (scripting/body_overlay.rs) works them out each frame and asks when they change: the weights agree with the exe's;
//! when a blend begins may differ by the frames between the cause and the ask.

mod asks;
mod requests;
mod slots;

pub use asks::{BLEND, OverlayAsks, Step};
pub use requests::{Applied, RequestKind, WeightRequests};
pub use slots::{COMBAT_TREES_BLEND, ChestItem, HUMAN, Slot0, slot0_weight, slot1_weight, weights};
