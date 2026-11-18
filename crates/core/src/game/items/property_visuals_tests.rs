//! An item's property visuals, as a player sees them on a worn weapon or armour: the glow an `itemprps` row's `VFX` puts on
//! the item. The rules are `CCItem`'s (`ApplyPropertyVfx` 0x00758FD0, `ApplyLastOnHitPropertyVfx` 0x00759880,
//! `RemovePropertyEffects` 0x00757CF0, `RemoveCreatedEffects` 0x00757B90, `IsCurrentVfxProperty` 0x00752D60) and the ghost's
//! hand-item visual (`ApplyGhostVfxToItem` 0x006A6690); their code is in effects/property_vfx.rs and effects/hand_items.rs.
//!
//! An item shows at most one on-hit property's visual: the strongest, an equal power replacing the shown one; a base item
//! that suppresses property visuals, an item nobody wears and a party member in stealth show none. A passive property's
//! visual is always shown. Taking a property off takes its effect off the wearer and its visual off the item, the picture
//! stopped at once.
