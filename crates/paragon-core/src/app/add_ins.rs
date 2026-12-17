//! The add-in manager's records as the rules read them: the PRC commands' answers (`GetPRCEnabled` 0x0066D6D0,
//! `IsPRCAvailable` 0x0066D930) over paragon-formats' `AddInRecord`s, which paragon-assets' load made and paragon-data
//! hands to core.

use paragon_formats::addins::AddInRecord;

/// The two lists the PRC commands query, before the journal filters offers for display.
#[derive(Default)]
pub struct Prc {
    pub add_ins: Vec<AddInRecord>,
    pub has_offers: bool,
}

/// Enabled, and authorized where it must be (the test `GetPRCEnabled` and the mounts share).
fn authorized_to_mount(record: &AddInRecord) -> bool {
    record.enabled && (!record.requires_authorization || record.authorized)
}

impl Prc {
    /// The mounts at campaign start. ApplyChanges (0x005F4610) sets coreMounted for each eligible record.
    /// MountResources (0x005EF460) sets moduleMounted for those extending this module, even if a folder
    /// source failed. The index owns the sources and is rebuilt for a different campaign, so there are
    /// no nested mount counts or reloads of the same manager here.
    pub fn for_campaign(mut add_ins: Vec<AddInRecord>, has_offers: bool, campaign: &str) -> Self {
        for record in &mut add_ins {
            record.core_mounted = authorized_to_mount(record) && record.meets_requirements;
            record.module_mounted = record.core_mounted && record.module.eq_ignore_ascii_case(campaign);
        }
        Self { add_ins, has_offers }
    }

    /// `GetPRCEnabled` (0x0066D6D0) checks the first exact UID match, including both mount flags.
    pub fn get_prc_enabled(&self, uid: &str) -> bool {
        self.add_ins
            .iter()
            .find(|r| r.uid == uid)
            .is_some_and(|r| authorized_to_mount(r) && r.core_mounted && r.module_mounted)
    }

    /// `IsPRCAvailable` (0x0066D930) counts either manager's records, including disabled add-ins.
    pub fn is_prc_available(&self) -> bool {
        !self.add_ins.is_empty() || self.has_offers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a record of a UID and priority, enabled, its image named for its UID, needing game version 1.0.
    fn record(uid: &str, priority: i32) -> AddInRecord {
        AddInRecord {
            uid: uid.into(),
            image: uid.into(),
            priority,
            enabled: true,
            game_version: "1.0".into(),
            ..AddInRecord::default()
        }
    }

    /// GetPRCEnabled (0x0066D6D0) stops at the first exact match, checking each flag independently.
    #[test]
    fn prc_requires_both_mounts_and_any_required_authorization() {
        let mounted = AddInRecord {
            enabled: true,
            core_mounted: true,
            module_mounted: true,
            ..record("DLC", 1)
        };
        for first in [
            AddInRecord {
                enabled: false,
                ..mounted.clone()
            },
            AddInRecord {
                requires_authorization: true,
                ..mounted.clone()
            },
            AddInRecord {
                core_mounted: false,
                ..mounted.clone()
            },
            AddInRecord {
                module_mounted: false,
                ..mounted.clone()
            },
        ] {
            let mut prc = Prc {
                add_ins: vec![first, mounted.clone()],
                has_offers: false,
            };
            assert!(prc.is_prc_available());
            assert!(!prc.get_prc_enabled("DLC"));
            prc.add_ins.reverse();
            assert!(prc.get_prc_enabled("DLC"));
        }
    }
}
