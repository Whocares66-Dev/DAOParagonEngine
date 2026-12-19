//! The settings' `AddIns.xml` (Documents\BioWare\Dragon Age\Settings): the add-ins the game knows of, each item as the
//! add-in manager reads it into its working entry (`AddInsManager::LoadAddIns` 0x005FA760, `ParseAddInItem` 0x005F65C0,
//! `ParsePrereqItem` 0x005F3690, `ReadLocalizedText` 0x005F1530), before `ToAddInRecord` (0x005F3AB0) makes the record
//! of it. The document through [`crate::xml`], TinyXML's reading.
//!
//! Left unread of an item of `Format` 0 (`ParseAddInItemWithStrref` 0x005F6C30): the `strref`s `ToAddInRecord` looks
//! its texts up by in the add-in's own talk table, and its prerequisites; every item of the installs' AddIns.xml is of
//! format 1 (the format the add-ins' installer writes, DAOLib's DaZip.cpp).

use crate::xml::Element;

/// The language codes of an item's ten titles, in the working entry's order (+0x17C to +0x278 of the record: the
/// `FirstChildElement` names of `ParseAddInItem`, 0x005F65C0).
pub const TITLE_LANGUAGES: [&str; 10] = [
    "en-us", "fr-fr", "it-it", "de-de", "es-es", "pl-pl", "ru-ru", "pseudo", "cs-cz", "hu-hu",
];

/// `Type`'s text before an item gives one (`ResetWorkingEntry` 0x005F1BC0 sets the working entry's `w12` to "-1").
const NO_TYPE: &str = "-1";

/// An item's working entry (`AddInXmlEntry`), its texts as read (untrimmed: `ToAddInRecord` trims them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddInItem {
    /// The `UID` attribute (`w0`).
    pub uid: String,
    /// The module it extends (`w1`): `ExtendedModuleUID`, else `ExtendedModuleName`, else `ModuleName`.
    pub module: String,
    /// `Priority`, -1 where it has none (`atoi` of a non-empty value).
    pub priority: i32,
    /// `Enabled`: a non-zero `atoi`; false where it has none.
    pub enabled: bool,
    /// `State`, 0 where it has none.
    pub state: i32,
    /// `BioWare` and `RequiresAuthorization`: a non-zero `atoi`.
    pub bioware: bool,
    pub requires_authorization: bool,
    /// `Format` (`wcstol` of the attribute; 0 where it has none).
    pub format: i32,
    /// The localized texts ([`read_localized_text`]): `Title` (`w2`), `Description` (`w3`), `Rating` (`w5`),
    /// `RatingDescription` (`w6`), `URL` (`w7`), `Publisher` (`w11`).
    pub title: String,
    pub description: String,
    pub rating: String,
    pub rating_description: String,
    pub url: String,
    pub publisher: String,
    /// The plain elements' texts: `Image` (`w4`), `ReleaseDate` (`w8`, as written: the exe's `ParseReleaseDate`
    /// 0x004AA890 reformats it after, a rule of core's), `Version` (`w9`), `GameVersion` (`w10`), `Type` (`w12`, "-1"
    /// where it has none).
    pub image: String,
    pub release_date: String,
    pub version: String,
    pub game_version: String,
    pub kind: String,
    /// The `Title`'s text in each of [`TITLE_LANGUAGES`] (`w13` to `w22`), empty where it has none.
    pub titles: [String; 10],
    /// The `PrereqList`'s items that read whole ([`Prereq`]).
    pub prereqs: Vec<Prereq>,
}

/// A prerequisite (`PrereqItem`, an `EntitlementInfo`): its `ProductID`, `microContentID` and title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prereq {
    pub product_id: i32,
    pub micro_content_id: String,
    pub title: String,
}

/// Part of `AddInsManager::LoadAddIns` (0x005FA760). Only the first document element can be the list.
pub fn list_root(bytes: &[u8]) -> Option<Element> {
    crate::xml::read(bytes).filter(|root| root.name == "AddInsList")
}

/// The items of an AddIns.xml, in the file's order, their localized texts in `locale` (the options' Locale); none where
/// the document does not parse or its first element is not `AddInsList` (`LoadAddIns` 0x005FA760 returns false and
/// keeps no item).
pub fn read(bytes: &[u8], locale: &str) -> Option<Vec<AddInItem>> {
    let root = list_root(bytes)?;
    let locale = locale.to_ascii_lowercase();
    Some(root.child_elements("AddInItem").map(|e| item(e, &locale)).collect())
}

/// The items of an add-in folder's `manifest.xml` (`<Manifest><AddInsList><AddInItem .../>...</AddInsList></Manifest>`),
/// read in `locale`; none where the document does not parse or lacks `Manifest`/`AddInsList`.
pub fn read_manifest(bytes: &[u8], locale: &str) -> Option<Vec<AddInItem>> {
    let root = crate::xml::read(bytes)?;
    if root.name != "Manifest" {
        return None;
    }
    let list = root.child_elements("AddInsList").next()?;
    let locale = locale.to_ascii_lowercase();
    Some(list.child_elements("AddInItem").map(|e| item(e, &locale)).collect())
}

/// `atoi` of an attribute's value where it has a non-empty one.
pub fn number(e: &Element, name: &str) -> Option<i32> {
    e.attribute(name).filter(|v| !v.is_empty()).map(atoi)
}

/// `atoi`: blanks, a sign, decimal digits as far as they go; 0 for none.
fn atoi(s: &str) -> i32 {
    let s = s.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let (negative, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let value = digits
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0i64, |v, d| (v * 10 + i64::from(d - b'0')).min(i64::from(i32::MAX) + 1));
    let value = if negative { -value } else { value };
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// The first nonempty module attribute, including the legacy names read by LoadAddIns.
pub fn extended_module(e: &Element) -> &str {
    ["ExtendedModuleUID", "ExtendedModuleName", "ModuleName"]
        .into_iter()
        .filter_map(|name| e.attribute(name))
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

/// One `AddInItem` (the loop body of 0x005FA760, after `ResetWorkingEntry` 0x005F1BC0).
pub fn item(e: &Element, locale: &str) -> AddInItem {
    let format = atoi_base0(e.attribute("Format").unwrap_or_default());
    let mut it = AddInItem {
        uid: e.attribute("UID").unwrap_or_default().to_owned(),
        module: extended_module(e).to_owned(),
        priority: number(e, "Priority").unwrap_or(-1),
        enabled: number(e, "Enabled").is_some_and(|v| v != 0),
        state: number(e, "State").unwrap_or(0),
        bioware: number(e, "BioWare").is_some_and(|v| v != 0),
        requires_authorization: number(e, "RequiresAuthorization").is_some_and(|v| v != 0),
        format,
        title: String::new(),
        description: String::new(),
        rating: String::new(),
        rating_description: String::new(),
        url: String::new(),
        publisher: String::new(),
        image: String::new(),
        release_date: String::new(),
        version: String::new(),
        game_version: String::new(),
        kind: NO_TYPE.to_owned(),
        titles: Default::default(),
        prereqs: Vec::new(),
    };
    parse_add_in_item(e, locale, &mut it);
    it
}

/// `wcstol(s, 0, 0)` (`ECString::WideToLongSigned` 0x004C0950) for the `Format` value: blanks, a sign, a `0x` or `0`
/// prefix choosing the base; 0 for none.
fn atoi_base0(s: &str) -> i32 {
    let s = s.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (radix, digits) = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        (16, hex)
    } else if s.starts_with('0') {
        (8, s)
    } else {
        (10, s)
    };
    let len = digits.find(|c: char| !c.is_digit(radix)).unwrap_or(digits.len());
    let value = i64::from_str_radix(&digits[..len], radix).unwrap_or(0);
    let value = if negative { -value } else { value };
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// `ParseAddInItem` (0x005F65C0): the localized texts, the ten titles, the plain elements and the prerequisites. An
/// item of `Format` 0 is read by `ParseAddInItemWithStrref` (0x005F6C30) instead: each text the element's own text,
/// no titles, the same plain elements. Left of that path: the texts' `strref` attributes (no talk table is read for an
/// add-in here) and its prerequisites (`ParsePrereqItemWithStrref`), so such an item has none.
fn parse_add_in_item(e: &Element, locale: &str, it: &mut AddInItem) {
    let strref = it.format == 0;
    let text = |name: &str| {
        let element = e.first_child_element(name);
        if strref {
            element.and_then(Element::text).unwrap_or_default().to_owned()
        } else {
            read_localized_text(element, locale)
        }
    };
    it.title = text("Title");
    it.description = text("Description");
    it.rating = text("Rating");
    it.rating_description = text("RatingDescription");
    it.url = text("URL");
    it.publisher = text("Publisher");
    if !strref && let Some(title) = e.first_child_element("Title") {
        for (slot, language) in it.titles.iter_mut().zip(TITLE_LANGUAGES) {
            if let Some(child) = title.first_child_element(language) {
                *slot = child.text().unwrap_or_default().to_owned();
            }
        }
    }
    let plain = |name: &str, slot: &mut String| {
        if let Some(child) = e.first_child_element(name) {
            *slot = child.text().unwrap_or_default().to_owned();
        }
    };
    plain("Image", &mut it.image);
    plain("ReleaseDate", &mut it.release_date);
    plain("Version", &mut it.version);
    plain("GameVersion", &mut it.game_version);
    plain("Type", &mut it.kind);
    if !strref && let Some(list) = e.first_child_element("PrereqList") {
        it.prereqs = list
            .child_elements("PrereqItem")
            .filter_map(|p| parse_prereq_item(p, locale))
            .collect();
    }
}

/// `ParsePrereqItem` (0x005F3690): a prerequisite whose attributes are `ProductID` (`atol`), `microContentID` and
/// `Title` (its localized text where that is not empty), each once and nothing else (the flags must be exactly 7: any
/// other attribute sets 0x10); none otherwise (`ReportInvalidPrereq`).
fn parse_prereq_item(e: &Element, locale: &str) -> Option<Prereq> {
    const PRODUCT_ID: u32 = 1;
    const MICRO_CONTENT_ID: u32 = 2;
    const TITLE: u32 = 4;
    const OTHER: u32 = 0x10;
    let mut p = Prereq {
        product_id: 0,
        micro_content_id: String::new(),
        title: String::new(),
    };
    let mut flags = 0;
    for (name, value) in &e.attributes {
        match name.as_str() {
            "ProductID" => {
                p.product_id = atoi(value);
                flags |= PRODUCT_ID;
            }
            "microContentID" => {
                p.micro_content_id = value.clone();
                flags |= MICRO_CONTENT_ID;
            }
            "Title" => {
                p.title = value.clone();
                let text = read_localized_text(Some(e), locale);
                if !text.is_empty() {
                    p.title = text;
                }
                flags |= TITLE;
            }
            _ => flags |= OTHER,
        }
    }
    (flags == PRODUCT_ID | MICRO_CONTENT_ID | TITLE).then_some(p)
}

/// `ReadLocalizedText` (0x005F1530): an element's text in `locale` (lower case): its child element named for the locale
/// gives its text (none, the empty string, where that child has no text); without such a child its `DefaultText`
/// attribute, else its own text. Empty where there is no element.
pub fn read_localized_text(e: Option<&Element>, locale: &str) -> String {
    let Some(e) = e else {
        return String::new();
    };
    let text = match e.first_child_element(locale) {
        Some(child) => child.text(),
        None => e.attribute("DefaultText").or_else(|| e.text()),
    };
    text.unwrap_or_default().to_owned()
}

/// The image an add-in shows where its own is not a resource (`ResolveAddInImageName` 0x005F1350, and `ToAddInRecord`
/// 0x005F3AB0 for an item with no `Image`): L"DefaultAddIn".
pub const DEFAULT_IMAGE: &str = "DefaultAddIn";

/// An add-in record (`AddInRecord`, 0x2A4 bytes): what the content manager and the rules read of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddInRecord {
    /// The module it extends (+0x00).
    pub module: String,
    /// Its UID (+0x1C).
    pub uid: String,
    /// Its title in the game's language (+0x38).
    pub title: String,
    /// Its title in each of the ten languages (+0x17C to +0x278, [`TITLE_LANGUAGES`] order),
    /// which `AddInRecord::GetLocalizedText` (0x005EDEE0) picks from.
    pub titles: [String; 10],
    /// Its description (+0x54), image (+0x70), rating (+0x8C), rating's description (+0xA8), URL (+0xC4), release date
    /// (+0xE0, as `ParseReleaseDate` 0x004AA890 left it), version (+0xFC), the game version it needs (+0x118) and
    /// publisher (+0x134).
    pub description: String,
    pub image: String,
    pub rating: String,
    pub rating_description: String,
    pub url: String,
    pub release_date: String,
    pub version: String,
    pub game_version: String,
    pub publisher: String,
    /// Its type (+0x14C, `Type` read by `WideToLongSigned`): 1 an add-in of content, 2 a campaign.
    pub kind: i32,
    /// Its `Priority` (+0x154), the key of the load's sort.
    pub priority: i32,
    /// BioWare content (+0x15C), enabled (+0x15D), requires authorization (+0x15E), authorized (+0x15F), had
    /// authentication failures (+0x160).
    pub bioware: bool,
    pub enabled: bool,
    pub requires_authorization: bool,
    pub authorized: bool,
    pub had_authentication_failures: bool,
    /// Its `State` (+0x170), copied from [`AddInItem::state`].
    pub state: i32,
    /// Its details viewed (+0x174), from the profile's saved add-in state.
    pub details_viewed: bool,
    /// The manager's core and module mounts (+0x175, +0x176).
    pub core_mounted: bool,
    pub module_mounted: bool,
    /// The game version check's result (+0x177, `CheckGameVersion` 0x005EDDE0).
    pub meets_requirements: bool,
    /// Its prerequisites (+0x294): each one's product id, micro-content id and title.
    pub prereqs: Vec<(i32, String, String)>,
}

/// `AddInsManager::IsComplete` (0x005EE150): the working entry has a UID, a type other than -1 (its text read by
/// `WideToLongSigned`) and a priority other than -1.
pub fn is_complete(uid: &str, kind: &str, priority: i32) -> bool {
    const UNSET: i32 = -1;
    !uid.is_empty() && atoi_base0(kind) != UNSET && priority != UNSET
}

/// The characters `ToAddInRecord` (0x005F3AB0) trims from both ends of a text (`Trim(L"\t\n ")`).
const TRIM: [char; 3] = ['\t', '\n', ' '];

fn trimmed(s: &str) -> String {
    s.trim_matches(TRIM).to_owned()
}

/// `AddInsManager::ToAddInRecord` (0x005F3AB0): the working entry made a record. The UID, the module, the title, the
/// description, the rating and its description, the URL and the release date trimmed; the image trimmed, or
/// [`DEFAULT_IMAGE`] where the item named none; the version, the game version, the publisher and the ten titles as
/// they are; the type by `wcstol`; the priority, state and switches as read. `release_date` is the item's date as
/// `ParseReleaseDate` (0x004AA890) leaves it, read only for an item of a non-zero format (`ParseAddInItem` 0x005F65C0
/// calls it).
pub fn to_add_in_record(item: &AddInItem, release_date: impl Fn(&str) -> Option<String>) -> AddInRecord {
    let date = if item.format != 0 {
        release_date(&item.release_date).unwrap_or_else(|| item.release_date.clone())
    } else {
        item.release_date.clone()
    };
    AddInRecord {
        module: trimmed(&item.module),
        uid: trimmed(&item.uid),
        title: trimmed(&item.title),
        titles: item.titles.clone(),
        description: trimmed(&item.description),
        image: if item.image.is_empty() {
            DEFAULT_IMAGE.to_owned()
        } else {
            trimmed(&item.image)
        },
        rating: trimmed(&item.rating),
        rating_description: trimmed(&item.rating_description),
        url: trimmed(&item.url),
        release_date: trimmed(&date),
        version: item.version.clone(),
        game_version: item.game_version.clone(),
        publisher: item.publisher.clone(),
        kind: atoi_base0(&item.kind),
        priority: item.priority,
        bioware: item.bioware,
        enabled: item.enabled,
        requires_authorization: item.requires_authorization,
        state: item.state,
        prereqs: item
            .prereqs
            .iter()
            .map(|p| (p.product_id, p.micro_content_id.clone(), p.title.clone()))
            .collect(),
        ..AddInRecord::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: an AddIns.xml of two items, the first with every field the manager reads, the second an item with no
    /// format, read by `ParseAddInItemWithStrref` (0x005F6C30).
    const FIXTURE: &str = r#"<?xml version="1.0" encoding="utf-8" ?>
<!--   AddIn information -->
<AddInsList>
    <AddInItem UID="DAO_PRC_CP_1" Name="PRC_CP1_Cailan" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" State="2" Format="1" BioWare="1" RequiresAuthorization="1">
        <Title DefaultText="The King's Armor">
            <en-us>
                <![CDATA[The King's Armor]]>
</en-us>
            <fr-fr>
                <![CDATA[L'armure du roi]]>
</fr-fr>
        </Title>
        <Description DefaultText="Default description"><en-us><![CDATA[An armor.]]></en-us></Description>
        <Rating DefaultText="M" />
        <Publisher DefaultText="BioWare">Ignored</Publisher>
        <Image>prc_cp1</Image>
        <ReleaseDate>03/11/2009</ReleaseDate>
        <Version>1.0</Version>
        <GameVersion>1.0</GameVersion>
        <Type>1</Type>
        <PrereqList>
            <PrereqItem ProductID="7" microContentID="DAO_PRC_EP_1" Title="Awakening"/>
            <PrereqItem ProductID="8" microContentID="X" Title="Spoilt" Extra="1"/>
        </PrereqList>
    </AddInItem>
    <AddInItem UID="old" ModuleName="Single Player" Enabled="0">
        <Title DefaultText="Skipped"/>
    </AddInItem>
</AddInsList>"#;

    /// `LoadAddIns` (0x005FA760) reads each `AddInItem` of an `AddInsList` in order: its attributes (the module from
    /// `ExtendedModuleUID`, else `ExtendedModuleName`, else `ModuleName`; `Priority` -1 and the switches false where
    /// absent), and, for an item of a non-zero `Format`, `ParseAddInItem`'s (0x005F65C0) texts in the locale (its child
    /// element, else `DefaultText`), the ten titles, the plain elements, and the prerequisites that read whole.
    #[test]
    fn load_add_ins_0x005fa760_reads_each_item() {
        let items = read(FIXTURE.as_bytes(), "EN-US").unwrap();
        assert_eq!(items.len(), 2);
        let a = &items[0];
        assert_eq!(
            (
                a.uid.as_str(),
                a.module.as_str(),
                a.priority,
                a.enabled,
                a.state,
                a.format
            ),
            ("DAO_PRC_CP_1", "Single Player", 200, true, 2, 1)
        );
        assert!(a.bioware && a.requires_authorization);
        assert_eq!(a.title, "The King's Armor");
        assert_eq!(a.titles[1], "L'armure du roi");
        assert_eq!(a.titles[2], "");
        assert_eq!(a.description, "An armor.");
        assert_eq!(a.rating, "M");
        assert_eq!(a.publisher, "BioWare", "DefaultText before the element's own text");
        assert_eq!(a.url, "", "no URL element");
        assert_eq!(
            (
                a.image.as_str(),
                a.release_date.as_str(),
                a.version.as_str(),
                a.game_version.as_str(),
                a.kind.as_str()
            ),
            ("prc_cp1", "03/11/2009", "1.0", "1.0", "1")
        );
        assert_eq!(
            a.prereqs,
            [Prereq {
                product_id: 7,
                micro_content_id: "DAO_PRC_EP_1".into(),
                title: "Awakening".into()
            }]
        );
        let b = &items[1];
        assert_eq!(
            (b.module.as_str(), b.priority, b.enabled, b.format),
            ("Single Player", -1, false, 0)
        );
        assert_eq!((b.title.as_str(), b.kind.as_str()), ("", "-1"));
    }

    /// `ReadLocalizedText` (0x005F1530): the locale's child gives the text even where it has none (an empty text then),
    /// before `DefaultText`; the locale is matched in lower case.
    #[test]
    fn read_localized_text_0x005f1530_takes_the_locales_child_first() {
        let items = read(FIXTURE.as_bytes(), "fr-FR").unwrap();
        assert_eq!(items[0].title, "L'armure du roi");
        assert_eq!(
            items[0].description, "Default description",
            "no fr-fr child: the DefaultText"
        );
        let e = crate::xml::read(b"<T DefaultText=\"d\"><de-de/></T>").unwrap();
        assert_eq!(read_localized_text(Some(&e), "de-de"), "");
    }

    /// A document whose first element is not `AddInsList` gives no item list (`LoadAddIns` returns false).
    #[test]
    fn load_add_ins_0x005fa760_refuses_another_root() {
        assert_eq!(read(b"<OfferList/>", "en-us"), None);
    }

    /// `IsComplete` (0x005EE150): a UID, a type other than -1 and a priority other than -1.
    #[test]
    fn is_complete_0x005ee150_needs_uid_type_and_priority() {
        assert!(is_complete("x", "1", 100));
        assert!(!is_complete("", "1", 100));
        assert!(!is_complete("x", "-1", 100));
        assert!(!is_complete("x", "1", -1));
    }

    /// Converting an `AddInItem` via `to_add_in_record` preserves `state` (+0x170) alongside priority and switches.
    #[test]
    fn to_add_in_record_copies_state() {
        let items = read(FIXTURE.as_bytes(), "en-us").unwrap();
        let first = to_add_in_record(&items[0], |_| None);
        assert_eq!(first.state, 2);
        assert_eq!(first.priority, 200);
        assert!(first.enabled && first.bioware && first.requires_authorization);
        let second = to_add_in_record(&items[1], |_| None);
        assert_eq!(second.state, 0);
        assert_eq!(second.image, DEFAULT_IMAGE);
    }
}
