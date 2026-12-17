use std::fs;
use std::path::Path;

use super::addins::offer_order;
use super::{CopyRecord, InstallIndex, SourceKind, Unused, campaign_file_name, find_ci};

/// Maps a 2-letter setup language code to the game's locale code (`CodeToLocaleName`, 0x00402390).
#[cfg(any(test, windows))]
pub(crate) fn setup_language_code(setup: &str) -> &'static str {
    match setup.to_ascii_lowercase().as_str() {
        "en" => "en-us",
        "fr" => "fr-fr",
        "de" => "de-de",
        "it" => "it-it",
        "es" => "es-es",
        "cz" => "cs-cz",
        "hu" => "hu-hu",
        "pl" => "pl-pl",
        "ru" => "ru-ru",
        _ => "",
    }
}

/// Settles `(locale, voice)` against the install's `packages/core/audio/vo` and
/// `packages/core/data/talktables` folders (`EclipseGame::SetUpFileAliases`, 0x0040F000).
pub(crate) fn settled_languages(game: &Path, locale: &str, voice: &str, setup: &str) -> (String, String) {
    let setup = (!setup.is_empty()).then_some(setup);
    let core = find_ci(&find_ci(game, "packages"), "core");
    let vo_dir = find_ci(&find_ci(&core, "audio"), "vo");
    let out_voice = checked_entry(&vo_dir, voice, [setup, Some("en-us")]).unwrap_or_else(|| voice.to_owned());

    let setup_table = setup.map(|lang| format!("core_{lang}.tlk"));
    let tlk_dir = find_ci(&find_ci(&core, "data"), "talktables");
    let out_locale = checked_entry(
        &tlk_dir,
        &format!("core_{locale}.tlk"),
        [setup_table.as_deref(), Some("core_en-us.tlk")],
    )
    .map_or_else(
        || locale.to_owned(),
        |mut taken| {
            if taken.len() > 5 {
                taken.drain(..5);
            } else {
                taken.clear();
            }
            if let Some(end) = taken.find(['_', '.']) {
                taken.truncate(end);
            }
            taken
        },
    );
    (out_locale, out_voice)
}

fn checked_entry(folder: &Path, wanted: &str, fallbacks: [Option<&str>; 2]) -> Option<String> {
    let mut best = None;
    let mut best_rank = fallbacks.len() + 1;
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.eq_ignore_ascii_case(wanted) {
            return None;
        }
        let rank = fallbacks
            .iter()
            .position(|fallback| fallback.is_some_and(|fallback| text.eq_ignore_ascii_case(fallback)))
            .unwrap_or(fallbacks.len());
        if rank < best_rank {
            best = Some(name);
            best_rank = rank;
        }
    }
    best.map(|name| name.to_string_lossy().into_owned())
}

impl InstallIndex {
    /// The talk-table stems in the order the game loads them (`CTlkTable::LoadTables` 0x004E5A80): core, the enabled
    /// add-ins' `<uid>_c` and the offers' in their add-in order, the campaign's packages, the add-ins and offers
    /// extending the campaign, and the campaign's own — each ASCII lower-case.
    pub(crate) fn talk_table_stems(&self) -> Vec<String> {
        let mut stems = Vec::new();
        let mut push = |name: &str, qualifier: &str| {
            let mut stem = name.to_ascii_lowercase();
            stem.push_str(qualifier);
            stems.push(stem);
        };
        let addins: Vec<_> = self.addins.iter().rev().filter(|record| record.enabled).collect();
        let offers: Vec<_> = offer_order(&self.offers).into_iter().map(|i| &self.offers[i]).collect();
        push("core", "");
        for record in &addins {
            push(&record.uid, "_c");
        }
        for offer in &offers {
            push(&offer.uid, "_c");
        }
        for package in &self.packages {
            push(package, "");
        }
        let campaign = &self.options.campaign;
        if !campaign.is_empty() {
            let addins = addins.iter().map(|r| (&r.uid, &r.module));
            for (uid, extends) in addins.chain(offers.iter().map(|o| (&o.uid, &o.extends))) {
                if extends.eq_ignore_ascii_case(campaign) {
                    push(uid, "");
                }
            }
            push(&campaign_file_name(campaign), "");
        }
        stems
    }

    /// Fallback talk-table stems from enabled inactive campaigns and their extending add-ins/offers
    /// (e.g. `singleplayer`, Warden's Keep, Promo DLCs, Awakening when playing Golems of Amgarrak or Witch Hunt),
    /// consulted only when a string ID is absent from the active campaign's tables.
    ///
    /// Improvement over the exe (cb02f63b0), kept deliberately: `CTlkTable::GetString` (0x004E4990) searches only the
    /// loaded tables, so an item imported into a DLC campaign shows no name in vanilla.
    pub(crate) fn fallback_talk_table_stems(&self) -> Vec<String> {
        let campaign = &self.options.campaign;
        if campaign.is_empty() {
            return Vec::new();
        }
        let active: std::collections::HashSet<String> = self.talk_table_stems().into_iter().collect();
        let mut seen = active;
        let mut stems = Vec::new();
        let mut push_unique = |name: &str| {
            let stem = name.to_ascii_lowercase();
            if seen.insert(stem.clone()) {
                stems.push(stem);
            }
        };
        let addins = self
            .addins
            .iter()
            .rev()
            .filter(|r| r.enabled)
            .map(|r| (&r.uid, &r.module));
        let offers = offer_order(&self.offers)
            .into_iter()
            .map(|i| (&self.offers[i].uid, &self.offers[i].extends));
        for (uid, extends) in addins.chain(offers) {
            if !uid.eq_ignore_ascii_case(campaign) && !extends.eq_ignore_ascii_case(campaign) {
                push_unique(&campaign_file_name(uid));
            }
        }
        if !campaign.eq_ignore_ascii_case("single player") {
            push_unique(&campaign_file_name("single player"));
        }
        // Include inactive custom campaign modules (`modules/<custom>/`) and inactive packages
        // (`packages/<custom>/`) in deterministic directory order so imported items from custom
        // campaigns that aren't registered in AddIns.xml also resolve their talk tables.
        for source in &self.sources {
            if matches!(source.kind, SourceKind::Campaign | SourceKind::Module)
                && !source.uid.eq_ignore_ascii_case(campaign)
            {
                push_unique(&campaign_file_name(&source.uid));
            }
        }
        for source in &self.sources {
            if source.kind == SourceKind::Package {
                push_unique(&source.uid);
            }
        }
        stems
    }

    pub(crate) fn language(&self) -> &str {
        &self.options.language
    }

    pub(crate) fn has_text_copy(&self, name: &str) -> bool {
        self.text_copy(name).is_some()
    }

    pub(crate) fn has_any_campaign_text_copy(&self, name: &str) -> bool {
        self.any_campaign_text_copy(name).is_some()
    }

    pub(super) fn text_copy(&self, name: &str) -> Option<&CopyRecord> {
        self.find(name)?
            .iter()
            .find(|copy| matches!(copy.unused, Unused::No | Unused::Language) && self.readable(copy))
    }

    pub(super) fn any_campaign_text_copy(&self, name: &str) -> Option<&CopyRecord> {
        self.find(name)?
            .iter()
            .find(|copy| matches!(copy.unused, Unused::No | Unused::Language | Unused::Campaign) && self.readable(copy))
    }
}
