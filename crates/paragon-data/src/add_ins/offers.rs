//! The offline journal's offers from `OfferManager::LoadOffers` (0x004A3D40).

use std::path::Path;

use paragon_core::app::add_ins::{EXECUTABLE_VERSION, check_game_version, resolve_content_image};
use paragon_core::gui::panels::content::Offer;
use paragon_core::gui::panels::datetime::format_localized_number;
use paragon_core::scripting::strings::wcstol;
use paragon_formats::{addins::read_localized_text, xml};

use super::{SETTINGS_FOLDER, TRIM, find_dir_ci, find_file_ci, find_userdocs_file};

/// The profile's local offers in priority order, falling back to `<game>/__support/userdocs/offers.xml`
/// when `<profile>/Settings/offers.xml` is absent.
pub fn load_offers(
    profile: Option<&Path>,
    game: &Path,
    locale: &str,
    release_date: impl Fn(&str) -> Option<String>,
    number_separators: [char; 2],
    has_resource: impl Fn(&str) -> bool,
) -> Vec<Offer> {
    let path = profile
        .and_then(|p| find_dir_ci(p, SETTINGS_FOLDER))
        .and_then(|settings| find_file_ci(&settings, "offers.xml"))
        .or_else(|| find_userdocs_file(game, "offers.xml"));
    let Some(bytes) = path.and_then(|p| std::fs::read(p).ok()) else {
        return Vec::new();
    };
    let Some(root) = xml::read(&bytes).filter(|root| root.name == "OfferList") else {
        return Vec::new();
    };
    let locale = locale.to_ascii_lowercase();
    // ParseXml (0x004A1080) sends incomplete offers to a separate list. LoadOffers sorts the complete ones.
    let mut items: Vec<_> = root
        .child_elements("OfferItem")
        .filter_map(|item| {
            let id = item.attribute("UID")?.trim_matches(TRIM);
            let attr = |name| wcstol(item.attribute(name).filter(|s| !s.is_empty()).unwrap_or("-1"));
            let number = |name| {
                item.first_child_element(name)
                    .map(|field| wcstol(field.text().unwrap_or_default()))
            };
            let (priority, presentation, price) = (attr("Priority"), attr("Presentation"), number("Price")?);
            let complete = !id.is_empty() && ![priority, presentation, price, number("Type")?].contains(&-1);
            complete.then_some((priority, id, presentation, price, item))
        })
        .collect();
    paragon_core::msvc_sort::sort(&mut items, |a, b| a.0 < b.0);

    items
        .into_iter()
        .map(|(_, id, presentation_flags, price, item)| {
            let localized = |name| super::trimmed(&read_localized_text(item.first_child_element(name), &locale));
            let plain = |name| {
                item.first_child_element(name)
                    .and_then(xml::Element::text)
                    .unwrap_or_default()
                    .trim_matches(TRIM)
            };
            let mut image = plain("Image").to_owned();
            resolve_content_image(&mut image, &has_resource);
            let date = plain("ReleaseDate");
            let game_version = plain("GameVersion");
            let size = localized("Size");
            let formatted_size = format_localized_number(2, &size, number_separators);
            // ParsePRCItem (0x0049E130) needs both attributes and ignores extras such as Version.
            let add_in_uids = item
                .first_child_element("PRCList")
                .into_iter()
                .flat_map(|list| list.child_elements("PRCItem"))
                .filter_map(|item| {
                    item.attribute("ProductID")?;
                    item.attribute("microContentID").map(str::to_owned)
                })
                .collect();
            Offer {
                id: id.to_owned(),
                title: localized("Title"),
                release_date: release_date(date).unwrap_or_else(|| date.to_owned()),
                version: plain("Version").to_owned(),
                publisher: localized("Publisher"),
                rating: localized("Rating"),
                rating_description: localized("RatingDescription"),
                description: localized("Description"),
                image,
                price,
                presentation_flags,
                bioware: item.attribute("BioWare").is_some_and(|value| wcstol(value) != 0),
                meets_requirements: check_game_version(game_version, EXECUTABLE_VERSION),
                game_version: game_version.to_owned(),
                file_size: if formatted_size.is_empty() {
                    size
                } else {
                    formatted_size
                },
                add_in_uids,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use paragon_core::app::add_ins::{AddInRecord, DEFAULT_IMAGE};
    use paragon_core::gui::tree::Tree;

    use super::*;

    const OFFERS: &str = r#"<OfferList>
<OfferItem UID="owned" Presentation="4" Priority="10"><Type>1</Type><Price>100</Price>
    <PRCList><PRCItem ProductID="1" microContentID="installed"/></PRCList>
</OfferItem>
<OfferItem UID="repair" Presentation="4" Priority="30"><Type>1</Type><Price>100</Price>
    <PRCList><PRCItem ProductID="2" microContentID="unauthorized"/></PRCList>
</OfferItem>
<OfferItem UID=" available " Presentation="0x4" Priority="20" BioWare="1">
    <Type>1</Type><Price>560</Price><GameVersion>1.04</GameVersion>
    <Title DefaultText="Available"><fr-fr><![CDATA[ Offre ]]></fr-fr></Title>
    <Description DefaultText="Description"/><Publisher DefaultText="Publisher"/>
    <Rating DefaultText="M"/><RatingDescription DefaultText="Rating details"/>
    <ReleaseDate>03/11/2009</ReleaseDate><Version>1.0</Version>
    <Image>offer_image</Image><Size>1234.5</Size>
    <PRCList>
        <PRCItem ProductID="1" microContentID="installed"/>
        <PRCItem ProductID="3" microContentID="missing" Version="1.0"/>
    </PRCList>
</OfferItem>
<OfferItem UID="incomplete" Priority="40"><Type>1</Type><Price>100</Price>
    <PRCList><PRCItem ProductID="4" microContentID="missing"/></PRCList>
</OfferItem>
<OfferItem UID="invalid-product" Priority="50" Presentation="4"><Type>1</Type><Price>100</Price>
    <PRCList><PRCItem microContentID="missing"/></PRCList>
</OfferItem>
</OfferList>"#;

    #[test]
    fn the_journal_reads_eligible_offers_from_profile_settings() {
        let root = std::env::temp_dir().join(format!("paragon-journal-offers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let profile = root.join("profile");
        let game = root.join("game");
        let settings = profile.join(SETTINGS_FOLDER);
        std::fs::create_dir_all(&settings).unwrap();
        let xml = settings.join("offers.xml");
        let load = || {
            load_offers(
                Some(&profile),
                &game,
                "FR-FR",
                |date| (date == "03/11/2009").then(|| "3/11/2009".to_owned()),
                [' ', ','],
                |name| name == "offer_image.png",
            )
        };

        let mut tree = Tree::default();
        assert!(load().is_empty());
        std::fs::write(&xml, "<AddInsList/>").unwrap();
        assert!(load().is_empty());
        std::fs::write(&xml, "<OfferList>").unwrap();
        assert!(load().is_empty());
        std::fs::write(&xml, OFFERS).unwrap();
        let offers = load();

        // Fallback to `<game>/__support/userdocs/offers.xml` when profile has no `Settings/offers.xml`.
        std::fs::remove_file(&xml).unwrap();
        let userdocs = game.join("__support/userdocs");
        std::fs::create_dir_all(&userdocs).unwrap();
        std::fs::write(userdocs.join("offers.xml"), OFFERS).unwrap();
        let fallback_offers = load_offers(
            None,
            &game,
            "FR-FR",
            |date| (date == "03/11/2009").then(|| "3/11/2009".to_owned()),
            [' ', ','],
            |name| name == "offer_image.png",
        );
        assert_eq!(fallback_offers.len(), offers.len());

        std::fs::remove_dir_all(&root).unwrap();

        let mut records = [
            AddInRecord {
                uid: "installed".into(),
                requires_authorization: true,
                authorized: true,
                ..AddInRecord::default()
            },
            AddInRecord {
                uid: "unauthorized".into(),
                requires_authorization: true,
                ..AddInRecord::default()
            },
        ];
        tree.content.refresh_offline(&records, &offers);

        let list = "ContentManager.PRCOffersList";
        let dirty = "ContentManager.DirtyOfferCount";
        assert_eq!(tree.count(list), 2);
        assert_eq!(tree.get(dirty).as_deref(), Some("1"));
        for (member, expected) in [
            ("UniqueId", "2"),
            ("DirtyFlags", "3"),
            ("DetailsViewed", "0"),
            ("BioWareContent", "1"),
            ("MeetsRequirements", "1"),
            ("GameVersion", "1.04"),
            ("ID", "available"),
            ("Title", "Offre"),
            ("ReleaseDate", "3/11/2009"),
            ("Languages", "0"),
            ("Version", "1.0"),
            ("Publisher", "Publisher"),
            ("Rating", "M"),
            ("RatingDescription", "Rating details"),
            ("Description", "Description"),
            ("Image", "offer_image"),
            ("Price", "560"),
            ("PresentationFlags", "4"),
            ("Comments", ""),
            ("FileSize", "1 234,50"),
        ] {
            assert_eq!(
                tree.get(&format!("{list}.0.{member}")).as_deref(),
                Some(expected),
                "{member}"
            );
        }
        assert_eq!(tree.get(&format!("{list}.1.ID")).as_deref(), Some("repair"));
        assert_eq!(tree.get(&format!("{list}.1.Image")).as_deref(), Some(DEFAULT_IMAGE));
        assert_eq!(tree.get(&format!("{list}.2.ID")), None);
        assert_eq!(tree.get(&format!("{list}.0.PRCMicroContentIDs.0")), None);

        tree.content.refresh_offline(&records, &offers);
        assert_eq!(tree.get(dirty).as_deref(), Some("1"));
        records[1].authorized = true;
        tree.content.refresh_offline(&records, &offers);
        assert_eq!(tree.count(list), 1);
        assert_eq!(tree.get(dirty).as_deref(), Some("2"));
        assert_eq!(tree.get(&format!("{list}.0.UniqueId")).as_deref(), Some("2"));
        tree.content.refresh_offline(&records, &load());
        assert_eq!(tree.count(list), 0);
        assert_eq!(tree.get(dirty).as_deref(), Some("3"));
    }
}
