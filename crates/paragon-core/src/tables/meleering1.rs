//! Melee ring 1 by creature appearance.

use crate::world::game::Data;

macro_rules! melee_ring_table {
    ($file:ident, $id:literal) => {
        $crate::tables::table! { $file = $id {
            /// CreateMeleeRings (0x006AC42D) ends the ring search when no crust ID is found.
            crust_id: Int "CrustID" 0x0CC54D0C, absent by reader;
            /// CreateMeleeRings (0x006AC2A0) keeps the prior ring's radius where absent.
            radius: Float "Radius" 0xAE283C02, absent by reader;
            /// CreateMeleeRings (0x006AC2A0) keeps the prior ring's arc start where absent.
            melee_ring_disabled_start: Float "MeleeRingDisabledStart" 0x6B668B36, absent by reader;
            /// CreateMeleeRings (0x006AC2A0) keeps the prior ring's arc end where absent.
            melee_ring_disabled_end: Float "MeleeRingDisabledEnd" 0x126D9F8A, absent by reader;
            /// CreateMeleeRings (0x006AC2A0) keeps the prior ring's update flag where absent
            /// (`CRules::GetBool` 0x00A2CD00).
            melee_ring_update_always: Bool "MeleeRingUpdateAlways" 0x7ACD13EE, absent by reader;
        } }

        pub(super) fn read(data: &dyn $crate::world::game::Data, row: i32) -> Option<$crate::tables::meleering1::Ring> {
            Some($crate::tables::meleering1::Ring {
                crust: crust_id(data, row)?,
                radius: radius(data, row),
                disabled_start: melee_ring_disabled_start(data, row),
                disabled_end: melee_ring_disabled_end(data, row),
                update_always: melee_ring_update_always(data, row),
            })
        }
    };
}
pub(super) use melee_ring_table;

melee_ring_table!(meleering1, 125);

pub(crate) struct Ring {
    pub crust: i32,
    pub radius: Option<f32>,
    pub disabled_start: Option<f32>,
    pub disabled_end: Option<f32>,
    pub update_always: Option<bool>,
}

type ReadRing = fn(&dyn Data, i32) -> Option<Ring>;

pub(crate) fn present(data: &dyn Data, table: i32) -> bool {
    super::present(data, table)
}

/// The worksheets CreateMeleeRings (0x006AC2A0) reads after the appearance row's ring.
pub(crate) const RINGS: [(i32, ReadRing); 9] = [
    (ID, read),
    (super::meleering2::ID, super::meleering2::read),
    (super::meleering3::ID, super::meleering3::read),
    (super::meleering4::ID, super::meleering4::read),
    (super::meleering5::ID, super::meleering5::read),
    (super::meleering6::ID, super::meleering6::read),
    (super::meleering7::ID, super::meleering7::read),
    (super::meleering8::ID, super::meleering8::read),
    (super::meleering9::ID, super::meleering9::read),
];
