//! Player Profile (GUICommunityFeatures, 0x006273A0). The movie reads achievements
//! through one selected record, and screenshots through an indexed list.
use super::openers::flag;

#[derive(Clone, Debug, Default)]
pub struct Achievement {
    pub id: i32,
    pub points: i32,
    pub title: String,
    pub description: String,
    pub requires: String,
    pub how_to_unlock: String,
    pub icon: String,
    pub unlocked_date: String,
    pub unlocked: bool,
    pub online: bool,
    pub is_new: bool,
    pub secret: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Screenshot {
    pub filename: String,
    pub title: String,
    pub description: String,
    pub date: String,
    pub hero: String,
    pub hero_class_id: String,
    pub status: String,
    pub kind: String,
    pub category: i32,
    pub aspect: f32,
    pub online: bool,
    pub selected: bool,
    pub display: bool,
    pub info_changed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub achievements: Vec<Achievement>,
    pub screenshots: Vec<Screenshot>,
    pub filters: [String; 4],
    pub online_details: String,
    pub current: crate::gui::tree::attribute::Attribute<usize>,
    /// The exact images selected when the confirmation dialog opened.
    pub pending_delete: Vec<String>,
}

impl Profile {
    pub fn set(&mut self, path: &str, value: &str) -> bool {
        if path == "AchievementRefresh" {
            return true;
        }
        let Some((i, field)) = path.strip_prefix("ScreenshotInfo.").and_then(|p| p.split_once('.')) else {
            return false;
        };
        let Some(shot) = i.parse::<usize>().ok().and_then(|i| self.screenshots.get_mut(i)) else {
            return false;
        };
        match field {
            "Title" => value.clone_into(&mut shot.title),
            "Description" => value.clone_into(&mut shot.description),
            "InfoChanged" => shot.info_changed = matches!(value, "1" | "true"),
            _ => return false,
        }
        true
    }

    pub fn filter(&mut self, i: usize) -> bool {
        // ApplyFilter (0x00623880). The filter menu and folder orders differ.
        let Some(&category) = [None, Some(1), Some(0), Some(2)].get(i) else {
            return false;
        };
        for shot in &mut self.screenshots {
            shot.display = category.is_none_or(|kind| kind == shot.category);
            shot.selected = false;
        }
        true
    }

    pub fn get(&self, path: &[&str]) -> Option<String> {
        Some(match path {
            ["AchievementCount"] => self.achievements.len().to_string(),
            ["AchievementRefresh" | "UploadProgressPercentage"] => "0".into(),
            ["OnlineDetails"] => self.online_details.clone(),
            ["SecretIcon"] => "SECRET".into(),
            ["ScreenshotCount" | "ScreenshotInfo"] => self.screenshots.len().to_string(),
            ["ScreenshotFilters"] => self.filters.len().to_string(),
            ["ScreenshotFilters", i, "sFilterName"] => self.filters.get(i.parse::<usize>().ok()?)?.clone(),
            ["AchievementInfo", field] => {
                let a = self.achievements.get(*self.current.get())?;
                match *field {
                    "ID" => a.id.to_string(),
                    "Points" => a.points.to_string(),
                    "Title" => a.title.clone(),
                    "Description" => a.description.clone(),
                    "Requires" => a.requires.clone(),
                    "HowToUnlock" => a.how_to_unlock.clone(),
                    "Icon" => a.icon.clone(),
                    "UnlockedDate" => a.unlocked_date.clone(),
                    "Unlocked" => flag(a.unlocked),
                    "Online" => flag(a.online),
                    "New" => flag(a.is_new),
                    "Secret" => flag(a.secret),
                    _ => return None,
                }
            }
            ["ScreenshotInfo", i, field] => {
                let s = self.screenshots.get(i.parse::<usize>().ok()?)?;
                match *field {
                    "Filename" => s.filename.clone(),
                    "Title" => s.title.clone(),
                    "Description" => s.description.clone(),
                    "Date" => s.date.clone(),
                    "Hero" => s.hero.clone(),
                    "HeroClassID" => s.hero_class_id.clone(),
                    "Status" => s.status.clone(),
                    "Type" => s.kind.clone(),
                    "Aspect" => s.aspect.to_string(),
                    "Online" => flag(s.online),
                    "Selected" => flag(s.selected),
                    "Display" => flag(s.display),
                    "InfoChanged" => flag(s.info_changed),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    pub fn message(&mut self, message: &str) -> bool {
        let mut args = message.split_whitespace();
        let Some(command) = args.next() else { return false };
        let command = command.strip_prefix("GUICommunityFeatures.").unwrap_or(command);
        let index = args.next().and_then(|i| i.parse::<usize>().ok());
        match (command.strip_suffix("Message").unwrap_or(command), index) {
            // The local lists and JPEG metadata were collected on show.
            ("RetrieveAchievementList" | "RetrieveScreenshotList" | "LoadScreenshotInfo", _) => {}
            ("RetrieveAchievementInfo", Some(i)) if i < self.achievements.len() => self.current.set(i),
            ("ClearAchievementStatus", Some(i)) if i < self.achievements.len() => self.achievements[i].is_new = false,
            ("SelectScreenshot", Some(i)) if i < self.screenshots.len() => {
                self.screenshots[i].selected = matches!(args.next(), Some("1" | "true"));
            }
            ("UnselectAllScreenshots", _) => {
                for shot in &mut self.screenshots {
                    shot.selected = false;
                }
            }
            ("FilterScreenshotList", Some(i)) => return self.filter(i),
            _ => return false,
        }
        true
    }
}

/// GUIAchievementUnlocked (0x007074A0). Its own movie displays and closes it.
#[derive(Clone, Debug)]
pub struct AchievementPopup {
    pub title: String,
    pub text: String,
    pub icon: String,
    pub display_time: f32,
}

impl AchievementPopup {
    pub fn get(&self, path: &[&str]) -> Option<String> {
        Some(match path {
            ["Title"] => self.title.clone(),
            ["Text"] => self.text.clone(),
            ["Icon"] => self.icon.clone(),
            ["DisplayTime"] => self.display_time.to_string(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tree::Tree;

    #[test]
    fn achievement_index_selects_the_sorted_row_for_immediate_reads() {
        let mut tree = Tree {
            profile: Some(Profile {
                achievements: [7, 2]
                    .map(|id| Achievement {
                        id,
                        is_new: true,
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        // The movie observes the record pointer (observer 700), not its individual fields.
        let key = "GUICommunityFeatures.AchievementInfo";
        let mut observer = crate::gui::tree::observer::TokenObserver::new(key, 0.0);
        assert!(observer.update(tree.walk(key), 0.0));
        assert_eq!(tree.get("GUICommunityFeatures.AchievementCount").as_deref(), Some("2"));
        assert!(
            tree.profile
                .as_mut()
                .unwrap()
                .message("GUICommunityFeatures.RetrieveAchievementInfo 1")
        );
        assert!(observer.update(tree.walk(key), 0.0));
        assert!(!observer.update(tree.walk(key), 0.0));
        assert!(
            !tree
                .profile
                .as_mut()
                .unwrap()
                .message("RetrieveAchievementInfoMessage -1")
        );
        assert_eq!(
            tree.get("GUICommunityFeatures.AchievementInfo.ID").as_deref(),
            Some("2")
        );
        assert!(
            tree.profile
                .as_mut()
                .unwrap()
                .message("ClearAchievementStatusMessage 1")
        );
        assert_eq!(tree.get("GUICommunityFeatures.AchievementInfo.New"), Some(flag(false)));
    }

    #[test]
    fn each_gallery_filter_clears_selection_without_changing_indices() {
        let mut p = Profile {
            screenshots: (0..3)
                .map(|category| Screenshot {
                    category,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        for (i, visible) in [(1, vec![1]), (2, vec![0]), (3, vec![2]), (0, vec![0, 1, 2])] {
            assert!(p.message("SelectScreenshotMessage 2 1"));
            assert!(p.screenshots[2].selected);
            assert!(p.message(&format!("FilterScreenshotListMessage {i}")));
            assert!(p.screenshots.iter().all(|s| !s.selected));
            assert_eq!(
                p.screenshots
                    .iter()
                    .filter(|s| s.display)
                    .map(|s| s.category)
                    .collect::<Vec<_>>(),
                visible
            );
        }
        assert!(!p.message("FilterScreenshotListMessage 4"));
        assert!(!p.message("SelectScreenshotMessage 3 1"));
    }

    #[test]
    fn a_caption_edit_cannot_redirect_a_screenshot_or_shadow_the_next_list() {
        let mut tree = Tree {
            profile: Some(Profile {
                screenshots: vec![Screenshot {
                    filename: "shot.jpg".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        let base = "GUICommunityFeatures.ScreenshotInfo.0";
        for (field, value) in [
            ("Title", "A title"),
            ("Description", "A note"),
            ("InfoChanged", "1"),
            ("Filename", "../unexpected.jpg"),
            ("Selected", "1"),
        ] {
            tree.set_attribute(&format!("{base}.{field}"), value);
        }
        let shot = &tree.profile.as_ref().unwrap().screenshots[0];
        assert_eq!(shot.filename, "shot.jpg");
        assert_eq!(shot.title, "A title");
        assert_eq!(shot.description, "A note");
        assert!(shot.info_changed);
        assert!(!shot.selected);
        assert_eq!(tree.count("GUICommunityFeatures.ScreenshotInfo"), 1);
        tree.profile = None;
        assert_eq!(tree.get(&format!("{base}.Title")), None);
        assert_eq!(tree.count("GUICommunityFeatures.ScreenshotInfo"), 0);
    }
}
