//! `ModuleResourceManager`'s package list.

use crate::world::World;

impl World {
    /// The running campaign's `CampaignCIFPackagesList` (ModuleResourceManager +0x84, filled by LoadModuleResources
    /// 0x005FCE80 at 0x005FD8E1; DAOLib dev/script_commands/item_prop.md).
    pub fn set_packages(&mut self, packages: impl IntoIterator<Item = String>) {
        self.packages = packages.into_iter().collect();
    }

    /// `ModuleResourceManager::IsPackageLoaded` (0x005FBC10): whether any entry of the campaign's package list (the
    /// vector at +0x88..+0x8C, 0x1C-byte strings, read in order) equals the name once both are lowercased by
    /// `String::ToLowerAscii` (0x004C3970, at 0x005FBC4D and 0x005FBCCE: A to Z only, other letters as they are) and
    /// compared whole (`operator==` 0x004C0DE0). An empty list answers false (0x005FBC68).
    pub fn is_package_loaded(&self, name: &str) -> bool {
        self.packages.iter().any(|p| p.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_packages(list: &[&str]) -> World {
        let mut w = World::default();
        w.set_packages(list.iter().map(|p| (*p).to_owned()));
        w
    }

    /// `IsPackageLoaded` (0x005FBC10): an empty list answers false (0x005FBC68 / 0x005FBC8B to 0x005FBD27).
    #[test]
    fn is_package_loaded_0x005fbc10_empty_list_answers_false() {
        let w = World::default();
        assert!(!w.is_package_loaded("core_ep1"));
        assert!(!w.is_package_loaded(""));
    }

    /// An exact match answers true (0x005FBD12).
    #[test]
    fn is_package_loaded_0x005fbc10_exact_name_answers_true() {
        let w = with_packages(&["core_ep1"]);
        assert!(w.is_package_loaded("core_ep1"));
    }

    /// Both sides are lowercased (0x005FBC4D, 0x005FBCCE) before the compare: any ASCII case matches.
    #[test]
    fn is_package_loaded_0x005fbc10_ignores_ascii_case_on_both_sides() {
        let w = with_packages(&["Core_EP1"]);
        assert!(w.is_package_loaded("core_ep1"));
        assert!(w.is_package_loaded("CORE_ep1"));
        assert!(w.is_package_loaded("Core_EP1"));
    }

    /// `String::ToLowerAscii` (0x004C3970) folds A to Z alone: other letters differing in case do not match.
    #[test]
    fn is_package_loaded_0x005fbc10_folds_ascii_letters_only() {
        let w = with_packages(&["\u{c9}t\u{c9}"]);
        assert!(!w.is_package_loaded("\u{e9}t\u{e9}"));
        assert!(w.is_package_loaded("\u{c9}T\u{c9}"));
    }

    /// `operator==` (0x004C0DE0) compares the whole strings: no prefix, suffix or substring match.
    #[test]
    fn is_package_loaded_0x005fbc10_compares_whole_strings() {
        let w = with_packages(&["core_ep1"]);
        assert!(!w.is_package_loaded("core"));
        assert!(!w.is_package_loaded("ep1"));
        assert!(!w.is_package_loaded("core_ep1x"));
        assert!(!w.is_package_loaded("core_ep1 "));
        assert!(!w.is_package_loaded(""));
    }

    /// Every entry is tried in turn (0x005FBCF6 to 0x005FBCFC): a match at any place answers true.
    #[test]
    fn is_package_loaded_0x005fbc10_matches_any_entry() {
        let w = with_packages(&["alpha", "beta", "Gamma"]);
        assert!(w.is_package_loaded("alpha"));
        assert!(w.is_package_loaded("beta"));
        assert!(w.is_package_loaded("gamma"));
    }

    /// A name no entry equals answers false (0x005FBD27).
    #[test]
    fn is_package_loaded_0x005fbc10_no_match_answers_false() {
        let w = with_packages(&["alpha", "beta"]);
        assert!(!w.is_package_loaded("delta"));
    }
}
