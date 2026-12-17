//! Character creation through the remote. Queries stop at the next choice without changing the screen.

use super::{Creating, CreationResult, generation};
use crate::remote::bad;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::ui::gui::remote_hooks::create_hero;
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use serde_json::{Value, json};
use std::time::Instant;

/// The creation screen's choices. Only script events and table lookups use numeric IDs.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
#[repr(i32)]
enum Gender {
    Male = 1,
    Female = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
#[repr(i32)]
enum Race {
    Dwarf = 1,
    Elf = 2,
    Human = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
#[repr(i32)]
enum Class {
    Warrior = 1,
    Mage = 2,
    Rogue = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
#[repr(i32)]
enum Background {
    Dalish = 1,
    Commoner = 2,
    City = 3,
    Circle = 4,
    Noble = 5,
}

mod menu;
use menu::Menu;

// Each menu is built from the choices still reachable in the installed campaign.
// A query walks a prefix. Submission walks the same path all the way to Complete.
const RACES: [Race; 3] = [Race::Dwarf, Race::Elf, Race::Human];
const CLASSES: [Class; 3] = [Class::Warrior, Class::Mage, Class::Rogue];
const BACKGROUNDS: [Background; 5] = [
    Background::Dalish,
    Background::Commoner,
    Background::City,
    Background::Circle,
    Background::Noble,
];

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    race: Option<Race>,
    class: Option<Class>,
    background: Option<Background>,
    gender: Option<Gender>,
}

#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(tag = "next", content = "choices", rename_all = "lowercase")]
enum Stage {
    Race(Vec<Race>),
    Class(Vec<Class>),
    Background(Vec<Background>),
    Complete,
}

impl Selection {
    fn stage(&self, menu: &Menu) -> Result<Stage, &'static str> {
        if self.gender.is_some_and(|g| !menu.genders.contains(&g)) {
            return Err("the campaign does not offer that gender");
        }
        let available = |race, class, background| menu.origins.contains(&(race, class, background));
        let offers_class = |race, class| BACKGROUNDS.into_iter().any(|bg| available(race, class, bg));
        let offers_race = |race| CLASSES.into_iter().any(|class| offers_class(race, class));
        match (self.race, self.class, self.background) {
            (None, None, None) => Ok(Stage::Race(
                RACES.into_iter().rev().filter(|&r| offers_race(r)).collect(),
            )),
            (None, ..) => Err("choose a race first"),
            (Some(r), ..) if !offers_race(r) => Err("the campaign does not offer that race"),
            (Some(r), None, None) => Ok(Stage::Class(
                CLASSES.into_iter().filter(|&c| offers_class(r, c)).collect(),
            )),
            (_, None, Some(_)) => Err("choose a class before the background"),
            (Some(r), Some(c), _) if !offers_class(r, c) => Err("the race does not offer that class"),
            (Some(r), Some(c), None) => Ok(Stage::Background(
                BACKGROUNDS.into_iter().filter(|&b| available(r, c, b)).collect(),
            )),
            (Some(r), Some(c), Some(b)) if available(r, c, b) => Ok(Stage::Complete),
            _ => Err("the race and class do not offer that background"),
        }
    }
}

// Serde also accepts positional structs and externally tagged unit variants.
// Keep the wire format identical to the named fields of the tool.
fn decode<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, BrpError> {
    let fields = params
        .as_object()
        .ok_or_else(|| bad("invalid character choices: expected an object"))?;
    for key in ["race", "class", "background", "gender"] {
        if fields.get(key).is_some_and(|v| !v.is_string()) {
            return Err(bad(format!("invalid character choices: {key} must be a name")));
        }
    }
    serde_json::from_value(params).map_err(|e| bad(format!("invalid character choices: {e}")))
}

pub(crate) fn chargen_options(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let selection: Selection = decode(params.unwrap_or_else(|| json!({})))?;
    let install = world
        .get_resource::<Install>()
        .ok_or_else(|| bad("no game install"))?
        .0
        .clone();
    let menu = Menu::read(&install).map_err(bad)?;
    let stage = selection.stage(&menu).map_err(bad)?;
    let mut result = json!(stage);
    if stage == Stage::Complete {
        result["choices"] = json!([]);
    }
    result["genders"] = json!(menu.genders);
    if let (Some(race), Some(gender)) = (selection.race, selection.gender) {
        let mut screen = world
            .get_resource_mut::<CharGenState>()
            .ok_or_else(|| bad("no creation screen"))?;
        let count = screen.preset_count(&install, race as i32, gender as i32);
        result["presets"] = json!((0..count).collect::<Vec<_>>());
        result["soundSets"] = json!(crate::scripting::chargen::sound_sets(
            &install,
            race as i32,
            gender as i32
        ));
    }
    Ok(result)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choices {
    race: Race,
    class: Class,
    background: Background,
    gender: Gender,
    #[serde(default)]
    preset: u32,
    #[serde(default)]
    sound_set: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    attributes: Vec<(i32, i32)>,
    #[serde(default)]
    abilities: Vec<i32>,
}

impl Choices {
    fn into_chargen(self) -> paragon_core::game_modes::chargen::Chargen {
        paragon_core::game_modes::chargen::Chargen {
            gender: self.gender as i32,
            race: self.race as i32,
            class: self.class as i32,
            background: self.background as i32,
            sound_set: self.sound_set,
            attributes: self.attributes,
            abilities: self.abilities,
            name: self.name,
            exit: None,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Poll {
    result: u64,
}

/// Start a creation or read its result. Only the initial request applies choices. The driver
/// polls the returned ticket while the two offscreen targets render on subsequent frames.
pub(crate) fn chargen(In(params): In<Option<Value>>, world: &mut World, mut sequence: Local<u64>) -> BrpResult {
    let params = params.unwrap_or_else(|| json!({}));
    if params.get("result").is_some() {
        let Poll { result: id } = serde_json::from_value(params).map_err(|_| bad("invalid creation ticket"))?;
        if world.get_resource::<Creating>().is_some_and(|s| s.id == id) {
            return Ok(json!({ "creating": id }));
        }
        let finished = world
            .get_resource::<CreationResult>()
            .filter(|s| s.id == id)
            .ok_or_else(|| bad("unknown creation ticket"))?;
        return finished.result.clone().map_err(bad);
    }
    if world.contains_resource::<Creating>() {
        return Err(bad("character creation already in progress"));
    }
    let choices: Choices = decode(params)?;
    if choices.sound_set.contains(char::is_whitespace) {
        return Err(bad("soundSet must be a single resource name"));
    }
    // Selective PARAGON_GUI builds can have a creation movie without a portrait studio.
    if !world.contains_resource::<crate::ui::portrait::Studio>()
        || !world.contains_resource::<crate::ui::paperdoll::CharGenScreenshot>()
    {
        return Err(bad("character creation requires the chargen and portraits movies"));
    }
    let install = &world.get_resource::<Install>().ok_or_else(|| bad("no game install"))?.0;
    let selection = Selection {
        race: Some(choices.race),
        class: Some(choices.class),
        background: Some(choices.background),
        gender: Some(choices.gender),
    };
    selection.stage(&Menu::read(install).map_err(bad)?).map_err(bad)?;
    let preset = choices.preset;
    let creation = create_hero(world, &choices.into_chargen(), preset).map_err(bad)?;
    *sequence += 1;
    let id = *sequence;
    world.remove_resource::<CreationResult>();
    world.insert_resource(Creating {
        id,
        generation: generation(world),
        started: Instant::now(),
        creation,
    });
    Ok(json!({ "creating": id }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_offered_can_reach_an_installed_origin() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let menu = Menu::read(&install).unwrap();
        let mut selection = Selection {
            gender: None,
            race: None,
            class: None,
            background: None,
        };
        let Stage::Race(races) = selection.stage(&menu).unwrap() else {
            panic!()
        };
        let mut complete = Vec::new();
        for race in races {
            selection.race = Some(race);
            let Stage::Class(classes) = selection.stage(&menu).unwrap() else {
                panic!()
            };
            assert!(!classes.is_empty());
            for class in classes {
                selection.class = Some(class);
                let Stage::Background(backgrounds) = selection.stage(&menu).unwrap() else {
                    panic!()
                };
                assert!(!backgrounds.is_empty());
                for background in backgrounds {
                    selection.background = Some(background);
                    assert_eq!(selection.stage(&menu), Ok(Stage::Complete));
                    complete.push((race, class, background));
                }
                selection.background = None;
            }
            selection.class = None;
        }
        assert!(!complete.is_empty());
        assert_eq!(complete.len(), menu.origins.len());
        assert!(complete.iter().all(|o| menu.origins.contains(o)));
    }

    fn elf() -> Value {
        json!({"race":"ELF", "gender":"FEMALE", "class":"ROGUE", "background":"CITY"})
    }

    #[test]
    fn creation_requires_named_choices_and_never_guesses_missing_fields() {
        for invalid in [
            json!(["ELF", "MAGE", null, null]),
            json!({"gender":{"FEMALE":null}}),
            json!({"race":null}),
        ] {
            assert!(decode::<Selection>(invalid).is_err());
        }
        let decode = decode::<Choices>;
        for field in ["race", "gender", "class", "background"] {
            let mut missing = elf();
            missing.as_object_mut().unwrap().remove(field);
            assert!(decode(missing).is_err());
            for invalid in [json!(0), json!(2), json!("UNKNOWN"), json!(null)] {
                let mut input = elf();
                input[field] = invalid;
                assert!(decode(input).is_err());
            }
        }
        for bad in [json!(-1), json!(0.5), json!("1"), json!(null), json!(4294967296_u64)] {
            let mut input = elf();
            input["preset"] = bad;
            assert!(decode(input).is_err());
        }
        let mut input = elf();
        input["attributes"] = json!([[1]]);
        assert!(decode(input).is_err());
        let mut input = elf();
        input["presets"] = json!(1);
        assert!(decode(input).is_err());
    }

    #[test]
    fn changing_class_preserves_the_other_choices() {
        for (class, id) in [("WARRIOR", 1), ("ROGUE", 3)] {
            let mut input = elf();
            input["class"] = json!(class);
            let choice: Choices = serde_json::from_value(input).unwrap();
            assert_eq!(choice.preset, 0);
            let c = choice.into_chargen();
            assert_eq!((c.gender, c.race, c.class, c.background), (2, 2, id, 3));
        }
    }

    #[test]
    fn creation_checks_the_voice_and_renderers_before_sending_choices() {
        let mut world = World::new();
        let mut voice = elf();
        voice["soundSet"] = json!("invalid name");
        let mut mixed = elf();
        mixed["result"] = json!(1);
        for (choices, expected) in [
            (json!(["ELF", "ROGUE", "CITY", "FEMALE"]), "invalid character choices"),
            (
                json!({"race":"ELF","gender":{"FEMALE":null},"class":"ROGUE","background":"CITY"}),
                "invalid character choices",
            ),
            (voice, "single resource name"),
            (elf(), "chargen and portraits"),
            (mixed, "invalid creation ticket"),
            (json!({"result": 1}), "unknown creation ticket"),
        ] {
            let error = world
                .run_system_cached_with(chargen, Some(choices))
                .unwrap()
                .unwrap_err();
            assert!(error.message.contains(expected), "{error:?}");
            assert!(!world.contains_resource::<Creating>());
        }
    }
}
