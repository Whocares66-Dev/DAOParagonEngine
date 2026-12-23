/// The options screen as its movie reads it: the client's options below `ClientOptions` (`CClientOptions`, [`Options`](super::Options))
/// and the key list of the Controls tab below `InputMappings` (`Eclipse::GroupedInputMappings`: per action its
/// `Description` +0x78, `PrimaryMappedKey` +0xA0, `SecondaryMappedKey` +0xC8 and the two remapping switches +0x58,
/// +0x68, registered by the constructor 0x00894140; DAOLib dev/GUI.md).
impl crate::gui::tree::Tree {
    /// A path below `ClientOptions`: the game's options and mod-registered options; online features are off, Paragon
    /// being offline.
    pub(crate) fn client_options_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["OnlineOptions", "EnableOnlineFeatures"] | ["GameOptions", "DemoMode"] => Some("0".into()),
            [key] if self.mod_options.contains_key(*key) => self.mod_options.get(*key).cloned(),
            _ => self.options.get(rest),
        }
    }

    /// A path below `InputMappings`: an action's keys as bound now, its label, whether it waits for a key, and the last
    /// remap's report.
    pub(crate) fn input_mappings_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Mappings", name, which @ ("PrimaryMappedKey" | "SecondaryMappedKey")] => {
                let slot = usize::from(*which == "SecondaryMappedKey");
                Some(self.keys.get(*name).map_or_default(|k| k[slot].clone()))
            }
            ["Mappings", name, "Description"] => Some(self.key_descriptions.get(*name).cloned().unwrap_or_default()),
            ["Mappings", name, which @ ("RemappingPrimary" | "RemappingSecondary")] => {
                let slot = usize::from(*which == "RemappingSecondary");
                let waiting = self.remapping.flag_by_name(name, slot);
                Some(crate::gui::panels::openers::flag(waiting))
            }
            ["RemappingError"] => Some(self.remapping_error.clone()),
            _ => None,
        }
    }
}
