//! What the character creation's appearance scene offers, as `chargenmorphcfg.xml` (`misc.erf`) lists it: the head
//! presets ([`crate::head_preset`]), hairs, beards, tints, tattoos and skins, some lists by race and gender and some
//! for all.
//!
//! Sources: the game's `chargenmorphcfg.xml`; DAOLib's reading (`src/dao/core/MorphConfig.h`, `MorphConfig.cpp`),
//! which reads the file a tag at a time through [`crate::tags`]; and the exe's loader (`0x008042D0`, element handler
//! `0x00800B20`) as DAOLib cites it.
//!
//! # The file
//!
//! `<morph_config>` holds fourteen lists, each of `<resource name="..."/>` in order. `heads`, `hairs` (with optional
//! `cut="0234"`, etc.) and `beards` are nested under race-and-gender elements (`human_male`, `human_female`,
//! `dwarf_male`, `dwarf_female`, `elf_male`, `elf_female`); the colour, tattoo and skin lists are directly under
//! `<morph_config>` (group `""`). A stray text token between elements (such as the `"1"` in the shipped file) is
//! ignored because the reader walks tags only.

use crate::tags;

/// The race and gender lists, in the engine's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RaceGender {
    HumanMale = 0,
    HumanFemale = 1,
    DwarfMale = 2,
    DwarfFemale = 3,
    ElfMale = 4,
    ElfFemale = 5,
}

impl RaceGender {
    /// Returns this race and gender's element name in `chargenmorphcfg.xml` (e.g. `"human_male"`).
    pub fn group(self) -> &'static str {
        match self {
            Self::HumanMale => "human_male",
            Self::HumanFemale => "human_female",
            Self::DwarfMale => "dwarf_male",
            Self::DwarfFemale => "dwarf_female",
            Self::ElfMale => "elf_male",
            Self::ElfFemale => "elf_female",
        }
    }
}

/// Returns a race and gender's element name in the file: `"human_male"`, etc.
pub fn group_of(race_gender: RaceGender) -> &'static str {
    race_gender.group()
}

/// One entry of a list: a resource's name as written, and a hair's cut.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resource {
    /// `"HM_CPS_P01.mop"`, `"hm_har_blda_0"`, `"t3_har_wht"`; `""` for none.
    pub name: String,
    /// A hair's `"0234"`, one choice per digit; `""` where the entry has none.
    pub cut: String,
}

/// One of the file's lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// Its enclosing element under `<morph_config>`: `"heads"`, `"hairs"`, `"hair_colors"`.
    pub kind: String,
    /// Its race and gender's element (`"human_male"`); `""` for a list for all.
    pub group: String,
    pub resources: Vec<Resource>,
}

impl List {
    /// Returns this hairs list's choices in the slider's order: a hair once per digit `'0'..='4'` of its `cut`, or
    /// once with cut `0` where `cut` is empty.
    pub fn hair_choices(&self) -> Vec<HairChoice> {
        hair_choices(self)
    }
}

/// One choice of the Hair slider: a hair and the cut it is offered with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HairChoice {
    /// `"hm_har_blda_0"`.
    pub name: String,
    /// `0` to `4`.
    pub cut: i32,
}

/// The parsed contents of `chargenmorphcfg.xml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// All lists in file order.
    pub lists: Vec<List>,
}

impl Config {
    /// Returns a list by its kind and its group (`""` for a list for all); `None` for none.
    pub fn find(&self, kind: &str, group: &str) -> Option<&List> {
        self.lists.iter().find(|list| list.kind == kind && list.group == group)
    }

    /// Returns a list by its kind and race/gender; `None` for none.
    pub fn find_for(&self, kind: &str, race_gender: RaceGender) -> Option<&List> {
        self.find(kind, race_gender.group())
    }
}

/// Returns a hairs list's choices in the slider's order: a hair once per digit `'0'..='4'` of its `cut`, or once with
/// cut `0` where `cut` is empty.
pub fn hair_choices(hairs: &List) -> Vec<HairChoice> {
    let mut choices = Vec::new();
    for hair in &hairs.resources {
        if hair.cut.is_empty() {
            choices.push(HairChoice {
                name: hair.name.clone(),
                cut: 0,
            });
            continue;
        }
        for digit in hair.cut.bytes() {
            if (b'0'..=b'4').contains(&digit) {
                choices.push(HairChoice {
                    name: hair.name.clone(),
                    cut: i32::from(digit - b'0'),
                });
            }
        }
    }
    choices
}

/// Returns the lists of a `chargenmorphcfg.xml` string; empty for text that has no `<morph_config>`.
pub fn read_str(xml: &str) -> Config {
    let mut reader = Reader::default();
    for tag in tags::tags(xml) {
        reader.take(tag);
    }
    reader.config
}

/// Returns the lists of a `chargenmorphcfg.xml` byte slice (decoded as lossy UTF-8); empty for bytes that have no
/// `<morph_config>`.
pub fn read(bytes: &[u8]) -> Config {
    let text = String::from_utf8_lossy(bytes);
    read_str(&text)
}

#[derive(Default)]
struct Reader {
    inside: bool,
    open: Vec<String>,
    config: Config,
}

impl Reader {
    fn take(&mut self, mut tag: &str) {
        while let Some(&last) = tag.as_bytes().last()
            && tags::space(last)
        {
            tag = &tag[..tag.len() - 1];
        }
        if let Some(rest) = tag.strip_prefix('/') {
            self.close(tags::element_of(rest));
            return;
        }
        let element = tags::element_of(tag);
        let closes = tag.ends_with('/');
        if !self.inside {
            self.inside = element == "morph_config" && !closes;
            return;
        }
        if element == "resource" && !self.open.is_empty() {
            self.add(tag);
            return;
        }
        if !closes {
            self.open.push(element.to_owned());
        }
    }

    fn close(&mut self, element: &str) {
        if self.open.last().is_some_and(|top| top == element) {
            self.open.pop();
        } else if element == "morph_config" {
            self.inside = false;
            self.open.clear();
        }
    }

    fn add(&mut self, tag: &str) {
        let kind = &self.open[0];
        let group = self.open.get(1).map_or("", String::as_str);
        if self
            .config
            .lists
            .last()
            .is_none_or(|list| list.kind != *kind || list.group != group)
        {
            self.config.lists.push(List {
                kind: kind.clone(),
                group: group.to_owned(),
                resources: Vec::new(),
            });
        }
        if let Some(list) = self.config.lists.last_mut() {
            list.resources.push(Resource {
                name: tags::attribute(tag, "name").unwrap_or_default(),
                cut: tags::attribute(tag, "cut").unwrap_or_default(),
            });
        }
    }
}
