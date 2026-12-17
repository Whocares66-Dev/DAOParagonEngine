//! The creation movie's RaceGenderScene. The menu follows merged worksheets,
//! including overrides. background_defaults supplies the eventual start, not these choices.

use super::{Background, Class, Gender, Race};
use paragon_assets::{Cell, Index};
use paragon_data::tables::Tables;

const GENDERS: i32 = 92;
const RACES: i32 = 5;
const CLASSES: i32 = 3;
const BACKGROUNDS: i32 = 97;
const DESCRIPTIONS: i32 = 208;

#[derive(Default)]
pub(super) struct Menu {
    pub genders: Vec<Gender>,
    pub origins: Vec<(Race, Class, Background)>,
}

impl Menu {
    pub fn read(install: &Index) -> Result<Self, &'static str> {
        Self::load(install, |table, id, column| {
            install.worksheet_cell(table, id, column).ok()
        })
    }

    fn load(install: &Index, cell: impl Fn(i32, i32, &str) -> Option<Cell>) -> Result<Self, &'static str> {
        let ids = |table| {
            install
                .worksheet_rows(table)
                .map_err(|_| "missing character creation table")
        };
        let number = |table, id, column: &str| cell(table, id, column)?.number();
        let label = |table, id, column: &str| cell(table, id, column)?.text().map(str::to_owned);
        let mut menu = Self::default();

        // The movie enumerates rows by index, then refers to each choice by that index.
        let genders = ids(GENDERS)?;
        for gender in [Gender::Male, Gender::Female] {
            if genders
                .get(gender as usize)
                .is_some_and(|&id| number(GENDERS, id, "Playable") == Some(1.0))
            {
                menu.genders.push(gender);
            }
        }
        let classes = ids(CLASSES)?;
        let mut playable = Vec::new();
        for class in super::CLASSES {
            if let Some(&id) = classes.get(class as usize)
                && number(CLASSES, id, "PlayerClass") == Some(1.0)
                && number(CLASSES, id, "BaseClass") == Some(0.0)
                && let Some(key) = label(CLASSES, id, "CharGenLabel")
            {
                playable.push((class, key));
            }
        }
        let races = ids(RACES)?;
        let backgrounds = ids(BACKGROUNDS)?;
        let descriptions = ids(DESCRIPTIONS)?;
        let mut seen = Vec::new();
        let mut playable_races = Vec::new();
        for race in super::RACES.into_iter().rev() {
            let Some(&id) = races.get(race as usize) else { continue };
            if number(RACES, id, "PlayerRace") != Some(1.0) {
                continue;
            }
            let Some(race_key) = label(RACES, id, "Label") else {
                continue;
            };
            playable_races.push((race, race_key));
        }
        // GrabBackgrounds keeps the first row for each description across all races.
        for background in super::BACKGROUNDS {
            let index = background as usize;
            let Some(&row) = backgrounds.get(index) else { continue };
            for (_, race_key) in &playable_races {
                if number(BACKGROUNDS, row, race_key) != Some(1.0) {
                    continue;
                }
                if let Some(&desc) = descriptions.get(index)
                    && let Some(text) = number(DESCRIPTIONS, desc, race_key)
                    && !seen.iter().any(|&(_, prior)| prior == text)
                {
                    seen.push((background, text));
                }
            }
        }
        // FilterBackgroundsByRaceClass uses the race label and the class's CharGenLabel
        // as column names. Class 2, for example, is Wizard internally but uses the Mage column.
        for (race, race_key) in playable_races {
            for (class, class_key) in &playable {
                for &(background, text) in &seen {
                    let id = background as i32;
                    if number(BACKGROUNDS, id, &race_key) == Some(1.0)
                        && number(BACKGROUNDS, id, class_key) == Some(1.0)
                        && number(DESCRIPTIONS, id, &race_key) == Some(text)
                    {
                        menu.origins.push((race, *class, background));
                    }
                }
            }
        }
        Ok(menu)
    }
}

#[test]
fn a_mod_can_enable_a_dalish_mage_through_the_backgrounds_table() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let selection = super::Selection {
        race: Some(Race::Elf),
        class: Some(Class::Mage),
        background: Some(Background::Dalish),
        gender: Some(Gender::Female),
    };
    for enabled in [false, true] {
        let menu = Menu::load(&install, |table, id, column| {
            if table == BACKGROUNDS && id == Background::Dalish as i32 && column == "Mage" {
                return Some(Cell::Number(if enabled { 1.0 } else { 0.0 }));
            }
            install.worksheet_cell(table, id, column).ok()
        })
        .unwrap();
        assert_eq!(selection.stage(&menu).is_ok(), enabled);
        let query = super::Selection {
            background: None,
            ..selection
        };
        let super::Stage::Background(choices) = query.stage(&menu).unwrap() else {
            panic!()
        };
        assert_eq!(choices.contains(&Background::Dalish), enabled);
    }
}

#[test]
fn the_first_background_row_wins_even_when_another_race_shares_its_description() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let menu = Menu::load(&install, |table, id, column| match (table, id, column) {
        (BACKGROUNDS, 1, "Mage") => Some(Cell::Number(1.0)),
        (DESCRIPTIONS, 1, "Elf") | (DESCRIPTIONS, 4, "Human" | "Elf") => Some(Cell::Number(12345678.0)),
        _ => install.worksheet_cell(table, id, column).ok(),
    })
    .unwrap();
    assert!(menu.origins.contains(&(Race::Elf, Class::Mage, Background::Dalish)));
    assert!(!menu.origins.contains(&(Race::Elf, Class::Mage, Background::Circle)));
}
