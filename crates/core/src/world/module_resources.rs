//! `ModuleResourceManager`'s package list.

use crate::world::World;

impl World {
    /// The running campaign's `CampaignCIFPackagesList` (ModuleResourceManager +0x84, filled by LoadModuleResources
    /// 0x005FCE80 at 0x005FD8E1; DAOLib dev/script_commands/item_prop.md).
    pub fn set_packages(&mut self, packages: impl IntoIterator<Item = String>) {
        self.module_packages_mut().0 = packages.into_iter().collect();
    }

    /// `ModuleResourceManager::IsPackageLoaded` (0x005FBC10): whether any entry of the campaign's package list (the
    /// vector at +0x88..+0x8C, 0x1C-byte strings, read in order) equals the name once both are lowercased by
    /// `String::ToLowerAscii` (0x004C3970, at 0x005FBC4D and 0x005FBCCE: A to Z only, other letters as they are) and
    /// compared whole (`operator==` 0x004C0DE0). An empty list answers false (0x005FBC68).
    pub fn is_package_loaded(&self, name: &str) -> bool {
        self.module_packages().0.iter().any(|p| p.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `IsPackageLoaded` (0x005FBC10) over each case's list: whether the name is loaded.
    #[test]
    fn is_package_loaded_0x005fbc10_compares_each_entry_whole_with_ascii_case_folded() {
        // (case, the package list, the name, loaded)
        let cases: [(&str, &[&str], &str, bool); 17] = [
            (
                "an empty list answers false (0x005FBC68 / 0x005FBC8B to 0x005FBD27)",
                &[],
                "core_ep1",
                false,
            ),
            ("an empty list answers false for an empty name too", &[], "", false),
            (
                "an exact match answers true (0x005FBD12)",
                &["core_ep1"],
                "core_ep1",
                true,
            ),
            // Both sides are lowercased (0x005FBC4D, 0x005FBCCE) before the compare: any ASCII case matches.
            ("both sides lowercased", &["Core_EP1"], "core_ep1", true),
            ("both sides lowercased, mixed", &["Core_EP1"], "CORE_ep1", true),
            ("both sides lowercased, the same case", &["Core_EP1"], "Core_EP1", true),
            // `String::ToLowerAscii` (0x004C3970) folds A to Z alone: other letters differing in case do not match.
            (
                "a letter past Z is not folded",
                &["\u{c9}t\u{c9}"],
                "\u{e9}t\u{e9}",
                false,
            ),
            ("A to Z folded beside it", &["\u{c9}t\u{c9}"], "\u{c9}T\u{c9}", true),
            // `operator==` (0x004C0DE0) compares the whole strings: no prefix, suffix or substring match.
            ("no prefix", &["core_ep1"], "core", false),
            ("no suffix", &["core_ep1"], "ep1", false),
            ("no longer name", &["core_ep1"], "core_ep1x", false),
            ("no trailing space", &["core_ep1"], "core_ep1 ", false),
            ("no empty name", &["core_ep1"], "", false),
            // Every entry is tried in turn (0x005FBCF6 to 0x005FBCFC): a match at any place answers true.
            ("the first entry", &["alpha", "beta", "Gamma"], "alpha", true),
            ("the second entry", &["alpha", "beta", "Gamma"], "beta", true),
            ("the last entry, folded", &["alpha", "beta", "Gamma"], "gamma", true),
            (
                "a name no entry equals answers false (0x005FBD27)",
                &["alpha", "beta"],
                "delta",
                false,
            ),
        ];
        for (case, list, name, loaded) in cases {
            let mut w = World::default();
            w.set_packages(list.iter().map(|p| (*p).to_owned()));
            assert_eq!(w.is_package_loaded(name), loaded, "{case}");
        }
    }
}
