use std::fs;
use std::path::Path;

use super::addins::addin_order;
use super::{CopyRecord, InstallIndex, Unused, campaign_file_name, find_ci};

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
    /// The talk tables in the order the game loads them (core's `install::LoadOrder`, before any gender reorder): each
    /// table's file name, lower case, and whether it is a female one. Core's, the enabled add-ins' `<uid>_c` and the
    /// offers' in their add-in order, the campaign's packages, the add-ins and offers extending the campaign, and the
    /// campaign's own; each name its language's table or else en-us's, then the female one the same way.
    pub(crate) fn talk_table_order(&self) -> Vec<(String, bool)> {
        let language = self.options.language.as_str();
        let mut tables = Vec::new();
        let mut file = String::new();
        let mut load = |name: &str, qualifier: &str| {
            for female in [false, true] {
                let suffix = if female { "_f.tlk" } else { ".tlk" };
                for lang in [language, "en-us"] {
                    file.clear();
                    file.push_str(name);
                    file.make_ascii_lowercase();
                    file.push_str(qualifier);
                    file.push('_');
                    file.push_str(lang);
                    file.push_str(suffix);
                    if self.text_copy(&file).is_some() {
                        tables.push((file.clone(), female));
                        break;
                    }
                }
            }
        };
        let addins = addin_order(&self.addins, true);
        let offers = addin_order(&self.offers, false);
        load("core", "");
        for &i in &addins {
            load(&self.addins[i].uid, "_c");
        }
        for &i in &offers {
            load(&self.offers[i].uid, "_c");
        }
        for package in &self.packages {
            load(package, "");
        }
        let campaign = &self.options.campaign;
        if !campaign.is_empty() {
            for item in addins
                .iter()
                .map(|&i| &self.addins[i])
                .chain(offers.iter().map(|&i| &self.offers[i]))
            {
                if item.extends.eq_ignore_ascii_case(campaign) {
                    load(&item.uid, "");
                }
            }
            load(&campaign_file_name(campaign), "");
        }
        tables
    }

    pub(super) fn text_copy(&self, name: &str) -> Option<&CopyRecord> {
        let first = self.find(name)?.first()?;
        matches!(first.unused, Unused::No | Unused::Language).then_some(first)
    }
}
