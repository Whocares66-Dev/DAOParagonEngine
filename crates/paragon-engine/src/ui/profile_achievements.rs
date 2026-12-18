//! Offline achievements for the Player Profile movie.

use crate::conversation::dialogue::talks::Talks;
use paragon_core::gui::{Interface, panels::profile::Achievement};
use paragon_core::tables::achievements::ID;
use paragon_data::tables::{Cell, Row, Tables};
use paragon_formats::profile::{self, Account};

use paragon_core::gui::script_commands::MAX_ACHIEVEMENTS as LIMIT;

/// Campaign initialization seeds the same unlock set that scripts use, even on the title menu.
pub(super) fn achievements(install: &paragon_assets::Index, talks: &Talks, ui: &Interface) -> Vec<Achievement> {
    let original = paragon_assets::profile_folder()
        .and_then(|root| std::fs::read(root.join("Settings").join("Profile.dap")).ok())
        .and_then(|bytes| profile::read(&bytes).ok());
    let account = original.as_ref().and_then(profile::Profile::current);
    let mut entries = list(rows(install), talks, ui, account);
    let locale = paragon_assets::language().to_ascii_lowercase();
    let (dates, pattern, _) = crate::ui::datetime::content_formats(install, talks, &locale);
    for entry in &mut entries {
        if let Some(&secs) = ui.achievement_dates.get(&entry.id)
            && let Some(date) = chrono::DateTime::from_timestamp(secs as i64, 0)
        {
            use chrono::Datelike;
            let local = date.with_timezone(&chrono::Local);
            entry.unlocked_date = dates.apply_date_time_format(
                &pattern,
                paragon_core::gui::panels::datetime::Parts {
                    year: local.year(),
                    month: local.month(),
                    day: local.day(),
                    hour: 0,
                    minute: 0,
                },
            );
        }
    }
    entries
}

fn rows(install: &paragon_assets::Index) -> impl Iterator<Item = (i32, Row)> {
    install
        .worksheet_rows(ID)
        .unwrap_or_default()
        .into_iter()
        .take(LIMIT as usize)
        .filter(|id| (0..LIMIT).contains(id))
        .filter_map(move |id| Some((id, install.worksheet_row(ID, id).ok()?)))
}

/// InitializeOfflineAchievements (0x00486B80) and RetrieveAchievementListMessage (0x00625270).
/// The movie handles secret achievements, so supply their real text and the secret flag.
fn list(
    rows: impl Iterator<Item = (i32, Row)>,
    talks: &Talks,
    ui: &Interface,
    account: Option<&Account>,
) -> Vec<Achievement> {
    let mut entries = Vec::new();
    for (id, row) in rows {
        let text = |column| row.get(column).and_then(Cell::text);
        let number = |column| row.get(column).and_then(Cell::number).map(|n| n as i32);
        let Some(name) = text("AchievementID").filter(|s| !s.is_empty()) else {
            continue;
        };
        if text("GroupID") != Some("default")
            || number("UnlockedAt").unwrap_or(1) < 0
            || name.encode_utf16().count() >= 32
        {
            continue;
        }
        let localized = |column| {
            number(column)
                .filter(|&n| n != -1)
                .and_then(|n| talks.string(n as u32))
                .unwrap_or_default()
        };
        let unlocked = ui.achievements.contains(&id);
        let metadata = account
            .filter(|_| unlocked)
            .and_then(|a| a.achievements.iter().find(|record| record.index == id));
        let entry = Achievement {
            id,
            points: number("Points").unwrap_or_default(),
            title: localized("TitleStrRef"),
            description: localized("DescStrRef"),
            requires: localized("RequiresStrRef"),
            how_to_unlock: localized("HowToStrRef"),
            icon: text("Icon").unwrap_or_default().to_owned(),
            unlocked_date: metadata.map_or_default(|m| m.date.clone()),
            unlocked,
            online: metadata.is_some_and(|m| m.online),
            is_new: unlocked
                && !ui.seen_achievements.contains(&id)
                && (ui.achievement_dates.contains_key(&id) || metadata.is_some_and(|m| m.is_new)),
            secret: number("Secret").unwrap_or_default() != 0,
        };
        entries.push((number("SortOrder").unwrap_or(-1), entry));
    }
    entries.sort_by_key(|(order, entry)| (*order, entry.id));
    entries.into_iter().map(|(_, entry)| entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::gda::hash;

    fn row(id: i32, group: &str, target: i32, order: i32) -> (i32, Row) {
        (
            id,
            Row(vec![
                (hash("AchievementID"), Cell::Text(format!("ACH_{id}"))),
                (hash("GroupID"), Cell::Text(group.into())),
                (hash("UnlockedAt"), Cell::Number(target.into())),
                (hash("SortOrder"), Cell::Number(order.into())),
                (hash("Secret"), Cell::Number(1.0)),
            ]),
        )
    }

    #[test]
    fn installed_list_has_localized_achievements() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let talks = Talks::new(install.clone());
        let entries = list(rows(&install), &talks, &Interface::default(), None);
        assert!(entries.iter().any(|entry| {
            !entry.title.is_empty() && !entry.description.is_empty() && !entry.icon.is_empty() && entry.points > 0
        }));
    }

    #[test]
    fn default_group_only_sorted_by_order_then_id() {
        let rows = [
            row(6, "default", 1, 9),
            row(2, "default", 2, 9),
            row(3, "other", 1, 3),
            row(4, "default", -1, 2),
            row(5, "default", 0, 1),
        ];
        let entries = list(rows.into_iter(), &Talks::default(), &Interface::default(), None);
        assert_eq!(entries.iter().map(|a| a.id).collect::<Vec<_>>(), [5, 2, 6]);
        assert!(entries.iter().all(|a| a.secret && !a.unlocked));
    }

    #[test]
    fn progress_is_not_an_award_and_live_unlocks_do_not_need_a_save() {
        let account = Account {
            unlocked: vec!["ACH_1".into()],
            achievements: vec![
                profile::Achievement {
                    index: 1,
                    date: "1/2/2009".into(),
                    ..Default::default()
                },
                profile::Achievement {
                    index: 2,
                    count: 1,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let read = |ui: &Interface| {
            list(
                (1..=2).map(|id| row(id, "default", 2, 0)),
                &Talks::default(),
                ui,
                Some(&account),
            )
        };
        let mut ui = Interface::default();
        ui.set_achievements(&account.unlocked, &[1], &[]);
        let entries = read(&ui);
        assert!(entries[0].unlocked);
        assert_eq!(entries[0].unlocked_date, "1/2/2009");
        assert!(!entries[1].unlocked);
        ui.set_achievements(&[], &[], &[]);
        ui.unlock_achievement(2, "ACH_2".into());
        let entries = read(&ui);
        assert!(!entries[0].unlocked);
        assert!(entries[0].unlocked_date.is_empty());
        assert!(entries[1].unlocked && entries[1].is_new);
        ui.seen_achievements.insert(2);
        assert!(!read(&ui)[1].is_new);
    }
}
