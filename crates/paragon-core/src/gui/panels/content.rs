//! The content manager (`ContentManager`, the `ContentManager` root of the data tree): the add-ins the journal's
//! available-content page (journal.gfx's PRCScrollWindow, PRCOfferDetails, PRCList, PRCEntry) and the content manager's
//! own screen list, the wallet and the purchase in hand. `OnlineFeatures::Initialize` (0x0048AA40) makes it
//! (`ContentManager::ContentManager` 0x004AE9B0) and refreshes it at once (`Refresh(1, 1)`, 0x004B0660): the installed
//! list from the add-in manager's records (`UpdateInstalledContentList` 0x004B0120), the offers from the offer
//! manager's, and the wallet asked of the store.
//!
//! Paragon makes no online connection, as the exe without one: the wallet request is not sent (`OfferManager::
//! RequestWalletBalance` 0x004A1380 sends only with the store there), so the balance stays the constructor's; no
//! download is under way, so that list stays empty; no entitlement comes back (`ParseEntitlementListResponse`
//! 0x0049E6D0).
//!
//! Local offers come from the profile's offers.xml (`OfferManager::LoadOffers` 0x004A3D40).
//! The prerequisite and product arrays use SmartData's NoMemberLookup.

use paragon_formats::addins::AddInRecord;

/// `WalletBalance` as the constructor sets it (+0x18C, `Set(-2)`): no balance asked yet (the movies'
/// `WalletBalanceDisplay.WALLET_BALANCE_DEFAULT`).
pub const WALLET_BALANCE_DEFAULT: i32 = -2;

/// A new entry's `DirtyFlags` (`PRCContent::PRCContent` 0x004A98E0, `Set(3)`): its content and its status both new (the
/// movies' `PRCUtils.CONTENT_DIRTY` 1 and `STATUS_DIRTY` 2).
pub const NEW_CONTENT_DIRTY_FLAGS: i32 = 3;

/// An installed add-in as the list holds it (`PRCInstalledContent`, 0x2DC bytes, made by 0x004ACB90 from a record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledContent {
    /// `UniqueId` (+0x58): the content's number, from `PRCContent::s_nextId`, counted up from 0 by every content made.
    pub unique_id: i32,
    /// `DirtyFlags` (+0x68).
    pub dirty_flags: i32,
    /// `DetailsViewed` (+0x78), `BioWareContent` (+0x88), `MeetsRequirements` (+0x98), `GameVersion` (+0xA8).
    pub details_viewed: bool,
    pub bioware: bool,
    pub meets_requirements: bool,
    pub game_version: String,
    /// `Name` and `MicroContentID`, both one attribute (+0xD0, the record's title: the constructor files the two names
    /// over the same attribute).
    pub name: String,
    /// The record's UID (+0xF8), which the list's update matches records by; no name files it.
    pub uid: String,
    /// The record's `Type` (+0x14C): 1 a content add-in, 2 a standalone campaign.
    pub kind: i32,
    /// `Status` (+0x120, the record's enabled), `HadAuthenticationFailures` (+0x130), `RequiresAuthorization` (+0x140),
    /// `Authorized` (+0x150).
    pub status: bool,
    pub had_authentication_failures: bool,
    pub requires_authorization: bool,
    pub authorized: bool,
    /// `ReleaseDate` (+0x160), `Version` (+0x188), `Publisher` (+0x1B0), `Rating` (+0x1D8), `RatingDescription`
    /// (+0x200), `Description` (+0x228), `Image` (+0x250).
    pub release_date: String,
    pub version: String,
    pub publisher: String,
    pub rating: String,
    pub rating_description: String,
    pub description: String,
    pub image: String,
    /// `UpdateAvailable` (+0x2CC): false as made.
    pub update_available: bool,
}

impl InstalledContent {
    /// `PRCInstalledContent::PRCInstalledContent` (0x004ACB90) of a record, numbered `unique_id`.
    fn new(record: &AddInRecord, unique_id: i32) -> Self {
        Self {
            unique_id,
            dirty_flags: NEW_CONTENT_DIRTY_FLAGS,
            details_viewed: record.details_viewed,
            bioware: record.bioware,
            meets_requirements: record.meets_requirements,
            game_version: record.game_version.clone(),
            name: record.title.clone(),
            uid: record.uid.clone(),
            kind: record.kind,
            status: record.enabled,
            had_authentication_failures: record.had_authentication_failures,
            requires_authorization: record.requires_authorization,
            authorized: record.authorized,
            release_date: record.release_date.clone(),
            version: record.version.clone(),
            publisher: record.publisher.clone(),
            rating: record.rating.clone(),
            rating_description: record.rating_description.clone(),
            description: record.description.clone(),
            image: record.image.clone(),
            update_available: false,
        }
    }

    /// The text of a member the constructor (0x004ACB90, and `PRCContent`'s 0x004A98E0) files by name.
    fn get(&self, member: &str) -> Option<String> {
        use super::openers::flag;
        match member {
            "UniqueId" => Some(self.unique_id.to_string()),
            "DirtyFlags" => Some(self.dirty_flags.to_string()),
            "DetailsViewed" => Some(flag(self.details_viewed)),
            "BioWareContent" => Some(flag(self.bioware)),
            "MeetsRequirements" => Some(flag(self.meets_requirements)),
            "GameVersion" => Some(self.game_version.clone()),
            "Name" | "MicroContentID" => Some(self.name.clone()),
            "Status" => Some(flag(self.status)),
            "HadAuthenticationFailures" => Some(flag(self.had_authentication_failures)),
            "RequiresAuthorization" => Some(flag(self.requires_authorization)),
            "Authorized" => Some(flag(self.authorized)),
            "ReleaseDate" => Some(self.release_date.clone()),
            "Version" => Some(self.version.clone()),
            "Publisher" => Some(self.publisher.clone()),
            "Rating" => Some(self.rating.clone()),
            "RatingDescription" => Some(self.rating_description.clone()),
            "Description" => Some(self.description.clone()),
            "Image" => Some(self.image.clone()),
            "UpdateAvailable" => Some(flag(self.update_available)),
            _ => None,
        }
    }
}

/// An offline `PRCOffer` (0x004AD8E0) and the add-ins it provides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub title: String,
    pub release_date: String,
    pub version: String,
    pub publisher: String,
    pub rating: String,
    pub rating_description: String,
    pub description: String,
    pub image: String,
    pub price: i32,
    pub presentation_flags: i32,
    pub bioware: bool,
    pub meets_requirements: bool,
    pub game_version: String,
    pub file_size: String,
    pub add_in_uids: Vec<String>,
}

impl Offer {
    fn get(&self, unique_id: i32, member: &str) -> Option<String> {
        use super::openers::flag;
        let text = match member {
            "UniqueId" => return Some(unique_id.to_string()),
            "DirtyFlags" => return Some(NEW_CONTENT_DIRTY_FLAGS.to_string()),
            "DetailsViewed" | "Languages" => "0",
            "BioWareContent" => return Some(flag(self.bioware)),
            "MeetsRequirements" => return Some(flag(self.meets_requirements)),
            "GameVersion" => &self.game_version,
            "ID" => &self.id,
            "Title" => &self.title,
            "ReleaseDate" => &self.release_date,
            "Version" => &self.version,
            "Publisher" => &self.publisher,
            "Rating" => &self.rating,
            "RatingDescription" => &self.rating_description,
            "Description" => &self.description,
            "Image" => &self.image,
            "Price" => return Some(self.price.to_string()),
            "PresentationFlags" => return Some(self.presentation_flags.to_string()),
            "Comments" => "",
            "FileSize" => &self.file_size,
            _ => return None,
        };
        Some(text.to_owned())
    }
}

/// Starting `UniqueId` for entries in the `Paragon Mods` tab so their IDs never collide with `installed` add-ins
/// (`0..`), letting `StatusList.BatchUpdate` cleanly swap all rows when switching tabs.
const PARAGON_MOD_UNIQUE_ID_BASE: i32 = 1_000_000;

/// Active tab of `prccontentmanager.gfx` (`Installed Content` vs `Paragon Mods`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentTab {
    #[default]
    Installed,
    ParagonMods,
}

/// Metadata + runtime status for one discovered Paragon mod shown on the `Paragon Mods` tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParagonModEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub link: String,
    /// `img://` resource key (without `img://` prefix) or empty string when the mod provides no preview image.
    pub image: String,
    pub description: String,
    pub enabled: bool,
    pub faulted: Option<String>,
}

/// The content manager's attributes (`ContentManager`, 0x004AE9B0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentManager {
    /// `PRCInstalledContentList` (+0x88) for the `Installed Content` tab.
    pub installed: Vec<InstalledContent>,
    /// Entries served via `PRCInstalledContentList` while the `Paragon Mods` tab is active.
    pub paragon_mods: Vec<InstalledContent>,
    active_tab: ContentTab,
    offers: Vec<(i32, Offer)>,
    /// `PRCContent::s_nextId`: the next content's `UniqueId`, a static the exe starts at 0.
    next_id: i32,
    /// Separate ID sequence for `paragon_mods` starting at [`PARAGON_MOD_UNIQUE_ID_BASE`].
    next_paragon_id: i32,
    /// `WalletBalance` (+0x18C) and `PurchasePrice` (+0x19C).
    pub wallet_balance: i32,
    pub purchase_price: i32,
    /// `PurchaseOfferId` (+0xDC), `PurchaseOfferTitle` (+0x104), `PurchaseOfferImage` (+0x12C),
    /// `PurchaseOfferDescription` (+0x154).
    pub purchase_offer_id: String,
    pub purchase_offer_title: String,
    pub purchase_offer_image: String,
    pub purchase_offer_description: String,
    /// `EntitlementQueryActive` (+0x1AC) and `PurchaseAlreadyOwn` (+0x17C).
    pub entitlement_query_active: bool,
    pub purchase_already_own: bool,
    /// `DirtyOfferCount` (+0x58), `DirtyProgressCount` (+0x68), `DirtyStatusCount` (+0x78): counted up by each change
    /// of the offers, the downloads and the installed list (`MarkOffersDirty` 0x004AA940, `MarkProgressDirty`
    /// 0x004AA960, `MarkStatusDirty` 0x004AA980).
    pub dirty_offer_count: i32,
    pub dirty_progress_count: i32,
    pub dirty_status_count: i32,
    /// `JournalOfferListVisible` (+0x1BC), `JournalProgressListVisible` (+0x1CC), `JournalEnabledListVisible` (+0x1DC):
    /// the journal's three groups open; its PRCGroup writes each as it folds or opens (a write the tree keeps).
    pub journal_offer_list_visible: bool,
    pub journal_progress_list_visible: bool,
    pub journal_enabled_list_visible: bool,
}

impl Default for ContentManager {
    /// `ContentManager::ContentManager` (0x004AE9B0): the three lists empty, the counts 0, the wallet
    /// [`WALLET_BALANCE_DEFAULT`], the price 0, the purchase's texts empty, its switches clear, and the journal's three
    /// groups open (`Set(true)` of +0x1BC, +0x1CC, +0x1DC).
    fn default() -> Self {
        Self {
            installed: Vec::new(),
            paragon_mods: Vec::new(),
            active_tab: ContentTab::Installed,
            offers: Vec::new(),
            next_id: 0,
            next_paragon_id: PARAGON_MOD_UNIQUE_ID_BASE,
            wallet_balance: WALLET_BALANCE_DEFAULT,
            purchase_price: 0,
            purchase_offer_id: String::new(),
            purchase_offer_title: String::new(),
            purchase_offer_image: String::new(),
            purchase_offer_description: String::new(),
            entitlement_query_active: false,
            purchase_already_own: false,
            dirty_offer_count: 0,
            dirty_progress_count: 0,
            dirty_status_count: 0,
            journal_offer_list_visible: true,
            journal_progress_list_visible: true,
            journal_enabled_list_visible: true,
        }
    }
}

impl ContentManager {
    /// The offline startup refresh (0x004B0660) assigns installed row IDs before offer row IDs.
    pub fn refresh_offline(&mut self, records: &[AddInRecord], offers: &[Offer]) {
        self.update_installed_content_list(records);
        self.update_offer_list(offers, records);
    }

    /// `ContentManager::UpdateInstalledContentList` (0x004B0120): each of the add-in manager's `records`, in its order,
    /// updates the entry of its UID (matched exactly: its status, authentication failures, authorization needed and
    /// authorization) or, where none has it, is added as a new entry at the list's end; then, from the list's end, an
    /// entry whose UID no record has is removed and one a record has takes its details-viewed. A list that gained or
    /// lost an entry counts its status changed once (`MarkStatusDirty` 0x004AA980).
    pub fn update_installed_content_list(&mut self, records: &[AddInRecord]) {
        let mut changed = false;
        for record in records {
            if let Some(c) = self.installed.iter_mut().find(|c| c.uid == record.uid) {
                c.status = record.enabled;
                c.had_authentication_failures = record.had_authentication_failures;
                c.requires_authorization = record.requires_authorization;
                c.authorized = record.authorized;
            } else {
                let id = self.allocate_id();
                self.installed.push(InstalledContent::new(record, id));
                changed = true;
            }
        }
        let listed = self.installed.len();
        self.installed
            .retain_mut(|c| match records.iter().find(|r| r.uid == c.uid) {
                Some(record) => {
                    c.details_viewed = record.details_viewed;
                    true
                }
                None => false,
            });
        changed |= self.installed.len() != listed;
        if changed {
            self.dirty_status_count += 1;
        }
    }

    /// `UpdateOfferList` (0x004AFAE0) with no downloads in progress. Each offer lists the add-in UIDs it
    /// provides. A missing add-in or one awaiting required authorization makes the offer eligible.
    fn update_offer_list(&mut self, items: &[Offer], records: &[AddInRecord]) {
        let mut changed = false;
        for offer in items {
            if offer.add_in_uids.is_empty() {
                continue;
            }
            let eligible = offer.add_in_uids.iter().any(|uid| {
                let mut installed = records.iter().filter(|record| &record.uid == uid).peekable();
                installed.peek().is_none()
                    || installed.any(|record| record.requires_authorization && !record.authorized)
            });
            let existing = self.offers.iter().position(|(_, row)| row.id == offer.id);
            match (eligible, existing) {
                (true, None) => {
                    let id = self.allocate_id();
                    self.offers.push((id, offer.clone()));
                    changed = true;
                }
                (false, Some(index)) => {
                    self.offers.remove(index);
                    changed = true;
                }
                _ => {}
            }
        }
        let listed = self.offers.len();
        self.offers
            .retain(|(_, row)| items.iter().any(|offer| row.id == offer.id));
        if changed || self.offers.len() != listed {
            self.dirty_offer_count += 1;
        }
    }

    fn allocate_id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn allocate_paragon_id(&mut self) -> i32 {
        let id = self.next_paragon_id;
        self.next_paragon_id += 1;
        id
    }

    /// Which tab currently feeds `ContentManager.PRCInstalledContentList`.
    pub fn active_tab(&self) -> ContentTab {
        self.active_tab
    }

    /// Switches between `Installed Content` and `Paragon Mods`, bumping `DirtyStatusCount` (PC `StatusList`) and
    /// `DirtyOfferCount` (console `gp_prccontentmanager`'s `OfferGroupList`) when changed.
    pub fn select_tab(&mut self, tab: ContentTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.dirty_status_count += 1;
            self.dirty_offer_count += 1;
        }
    }

    fn active_list(&self) -> &[InstalledContent] {
        match self.active_tab {
            ContentTab::Installed => &self.installed,
            ContentTab::ParagonMods => &self.paragon_mods,
        }
    }

    /// Syncs the `Paragon Mods` tab rows from the discovered WASM/asset-only mod list.
    pub fn update_paragon_mods_list(&mut self, entries: &[ParagonModEntry]) {
        let mut next = Vec::with_capacity(entries.len());
        for entry in entries {
            let existing_id = self
                .paragon_mods
                .iter()
                .find(|existing| existing.uid.eq_ignore_ascii_case(&entry.id))
                .map(|existing| existing.unique_id);
            let unique_id = existing_id.unwrap_or_else(|| self.allocate_paragon_id());
            let description = match &entry.faulted {
                Some(reason) if entry.description.is_empty() => format!("Error: {reason}"),
                Some(reason) => format!("{}\n\nError: {reason}", entry.description),
                None => entry.description.clone(),
            };
            next.push(InstalledContent {
                unique_id,
                dirty_flags: NEW_CONTENT_DIRTY_FLAGS,
                details_viewed: true,
                bioware: false,
                meets_requirements: entry.faulted.is_none(),
                // Mapped onto `GameVersionLabel_mc` (relabeled "Link:" on the Paragon Mods tab).
                game_version: entry
                    .link
                    .strip_prefix("https://")
                    .or_else(|| entry.link.strip_prefix("http://"))
                    .unwrap_or(&entry.link)
                    .to_owned(),
                name: entry.name.clone(),
                uid: entry.id.clone(),
                kind: 0,
                status: entry.enabled,
                had_authentication_failures: false,
                requires_authorization: false,
                authorized: true,
                // Mapped onto `ReleaseDateLabel_mc` (relabeled "Version:" on the Paragon Mods tab).
                release_date: entry.version.clone(),
                version: entry.version.clone(),
                publisher: entry.author.clone(),
                rating: String::new(),
                rating_description: String::new(),
                description,
                image: entry.image.clone(),
                update_available: false,
            });
        }
        if next != self.paragon_mods {
            self.paragon_mods = next;
            if self.active_tab == ContentTab::ParagonMods {
                self.dirty_status_count += 1;
                self.dirty_offer_count += 1;
            }
        }
    }

    /// The entry the console's download screen names in `EmbeddedContentManager.PurchasePRC`, by its `OfferId`: its
    /// index in the list shown, and whether it is now to be on.
    pub fn console_choice(&self, offer: &str) -> Option<(usize, bool)> {
        let index = self.active_list().iter().position(|e| e.uid == offer)?;
        Some((index, !self.active_list()[index].status))
    }

    /// A path below `EmbeddedContentManager`, which the console's download screen (prccontentmanager.gfx) reads its
    /// store's offers from. The exe has none of it and there is no store: `ContentList` is the list shown
    /// ([`Self::active_tab`]), `OfferId` its entry's own id, and no entry is `Installed` or `Owned`, which would turn
    /// its button off.
    pub fn get_embedded(&self, rest: &[&str]) -> Option<String> {
        use super::openers::index;
        let ["ContentList", n, member] = rest else {
            return None;
        };
        let entry = self.active_list().get(index(n)?)?;
        match *member {
            "OfferId" => Some(entry.uid.clone()),
            "Installed" | "Owned" => Some("0".into()),
            member => entry.get(member),
        }
    }

    /// Toggles a Paragon mod entry's UI status in place and returns its mod folder ID.
    pub fn set_paragon_mod_enabled(&mut self, index: usize, enabled: bool) -> Option<String> {
        let entry = self.paragon_mods.get_mut(index)?;
        let id = entry.uid.clone();
        if entry.status != enabled {
            entry.status = enabled;
            if self.active_tab == ContentTab::ParagonMods {
                self.dirty_status_count += 1;
            }
        }
        Some(id)
    }

    /// `PRCContentManager.AddInEnable` / `AddInDisable`: toggles an installed add-in's enabled status and bumps
    /// `DirtyStatusCount` so `prccontentmanager.gfx`'s `StatusList` refreshes.
    pub fn set_add_in_enabled(&mut self, index: usize, enabled: bool) -> bool {
        let Some(entry) = self.installed.get_mut(index) else {
            return false;
        };
        if entry.status != enabled {
            entry.status = enabled;
            self.dirty_status_count += 1;
        }
        true
    }

    /// `PRCGUIShared.SetAddInSeen`: marks an installed add-in's details as viewed.
    pub fn set_add_in_seen(&mut self, index: usize) -> bool {
        if self.active_tab == ContentTab::ParagonMods {
            return index < self.paragon_mods.len();
        }
        let Some(entry) = self.installed.get_mut(index) else {
            return false;
        };
        if !entry.details_viewed {
            entry.details_viewed = true;
            self.dirty_status_count += 1;
        }
        true
    }

    /// A path below `ContentManager`: the attributes the constructor (0x004AE9B0) files by name, and a list's member's
    /// attribute. Unknown names answer nothing (`GuiExternal::GetValue` 0x0051EC60: null).
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        use super::openers::{flag, index};
        match rest {
            ["PRCInstalledContentList", n, member] => self.active_list().get(index(n)?)?.get(member),
            ["ActiveTab"] => Some(
                match self.active_tab {
                    ContentTab::Installed => "Installed",
                    ContentTab::ParagonMods => "ParagonMods",
                }
                .to_owned(),
            ),
            ["PRCOffersList", n, member] => {
                let (id, offer) = self.offers.get(index(n)?)?;
                offer.get(*id, member)
            }
            ["WalletBalance"] => Some(self.wallet_balance.to_string()),
            ["PurchasePrice"] => Some(self.purchase_price.to_string()),
            ["PurchaseOfferId"] => Some(self.purchase_offer_id.clone()),
            ["PurchaseOfferTitle"] => Some(self.purchase_offer_title.clone()),
            ["PurchaseOfferImage"] => Some(self.purchase_offer_image.clone()),
            ["PurchaseOfferDescription"] => Some(self.purchase_offer_description.clone()),
            ["EntitlementQueryActive"] => Some(flag(self.entitlement_query_active)),
            ["PurchaseAlreadyOwn"] => Some(flag(self.purchase_already_own)),
            ["DirtyOfferCount"] => Some(self.dirty_offer_count.to_string()),
            ["DirtyProgressCount"] => Some(self.dirty_progress_count.to_string()),
            ["DirtyStatusCount"] => Some(self.dirty_status_count.to_string()),
            ["JournalOfferListVisible"] => Some(flag(self.journal_offer_list_visible)),
            ["JournalProgressListVisible"] => Some(flag(self.journal_progress_list_visible)),
            ["JournalEnabledListVisible"] => Some(flag(self.journal_enabled_list_visible)),
            _ => None,
        }
    }

    /// How many members a list below `ContentManager` has (`GetNumMembers`).
    pub fn count(&self, path: &str) -> Option<usize> {
        if path == "EmbeddedContentManager.ContentList" {
            return Some(self.active_list().len());
        }
        match path.strip_prefix("ContentManager.")? {
            "PRCInstalledContentList" => Some(self.active_list().len()),
            "PRCOffersList" => Some(self.offers.len()),
            "PRCDownloadingContentList" => Some(0),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a record of a UID and title, enabled.
    fn record(uid: &str, title: &str) -> AddInRecord {
        AddInRecord {
            uid: uid.into(),
            title: title.into(),
            enabled: true,
            ..AddInRecord::default()
        }
    }

    /// The console's download screen reads the list shown as offers, and names the one chosen by its id.
    #[test]
    fn the_consoles_download_screen_lists_what_is_installed() {
        let mut cm = ContentManager::default();
        let off = AddInRecord {
            enabled: false,
            ..record("DAO_PRC_LEL", "Leliana's Song")
        };
        cm.update_installed_content_list(&[record("DAO_PRC_CP_1", "The Stone Prisoner"), off]);
        assert_eq!(cm.count("EmbeddedContentManager.ContentList"), Some(2));
        let read = |n: &str, name: &str| cm.get_embedded(&["ContentList", n, name]);
        let ids: Vec<String> = ["0", "1"].iter().filter_map(|n| read(n, "OfferId")).collect();
        for (n, on) in [("0", "1"), ("1", "0")] {
            assert_eq!(read(n, "Title"), cm.active_list()[usize::from(n == "1")].get("Title"));
            assert_eq!(read(n, "Status").as_deref(), Some(on));
            assert_eq!(read(n, "Owned").as_deref(), Some("0"), "its button stays on");
        }
        assert_eq!(read("2", "OfferId"), None);
        assert_eq!(cm.console_choice(&ids[0]), Some((0, false)));
        assert_eq!(cm.console_choice(&ids[1]), Some((1, true)));
        assert_eq!(cm.console_choice("OFFER_UNKNOWN"), None);
    }

    /// `ContentManager::ContentManager` (0x004AE9B0) makes the journal's three groups open, the wallet -2, the price
    /// and the dirty counts 0, the purchase's texts empty and its switches clear, and its three lists empty; it names
    /// no `DlcEnabled`.
    #[test]
    fn content_manager_0x004ae9b0_sets_its_attributes() {
        let cm = ContentManager::default();
        let read = |name: &str| cm.get(&[name]);
        for name in [
            "JournalOfferListVisible",
            "JournalProgressListVisible",
            "JournalEnabledListVisible",
        ] {
            assert_eq!(read(name).as_deref(), Some("1"), "{name}");
        }
        assert_eq!(read("WalletBalance").as_deref(), Some("-2"));
        for name in [
            "PurchasePrice",
            "DirtyOfferCount",
            "DirtyProgressCount",
            "DirtyStatusCount",
        ] {
            assert_eq!(read(name).as_deref(), Some("0"), "{name}");
        }
        for name in [
            "PurchaseOfferId",
            "PurchaseOfferTitle",
            "PurchaseOfferImage",
            "PurchaseOfferDescription",
        ] {
            assert_eq!(read(name).as_deref(), Some(""), "{name}");
        }
        for name in ["EntitlementQueryActive", "PurchaseAlreadyOwn"] {
            assert_eq!(read(name).as_deref(), Some("0"), "{name}");
        }
        assert_eq!(read("DlcEnabled"), None);
        for list in ["PRCInstalledContentList", "PRCOffersList", "PRCDownloadingContentList"] {
            assert_eq!(cm.count(&format!("ContentManager.{list}")), Some(0), "{list}");
        }
    }

    /// `UpdateInstalledContentList` (0x004B0120) adds an entry per record in the manager's order, each numbered from
    /// `s_nextId` and made by `PRCInstalledContent`'s constructor (0x004ACB90): `Name` and `MicroContentID` both the
    /// record's title, `Status` its enabled, `DirtyFlags` 3; the list's growth counts the status changed once.
    #[test]
    fn update_installed_content_list_0x004b0120_adds_each_record() {
        let mut cm = ContentManager::default();
        let mut disabled = record("DAO_PRC_CP_2", "Shale");
        disabled.enabled = false;
        disabled.requires_authorization = true;
        cm.update_installed_content_list(&[record("DAO_PRC_CP_1", "The King's Armor"), disabled]);
        assert_eq!(cm.count("ContentManager.PRCInstalledContentList"), Some(2));
        let at = |n: usize, member: &str| {
            let n = n.to_string();
            cm.get(&["PRCInstalledContentList", n.as_str(), member])
        };
        assert_eq!(at(0, "UniqueId").as_deref(), Some("0"));
        assert_eq!(at(1, "UniqueId").as_deref(), Some("1"));
        assert_eq!(at(0, "Name").as_deref(), Some("The King's Armor"));
        assert_eq!(at(0, "MicroContentID").as_deref(), Some("The King's Armor"));
        assert_eq!(at(0, "Status").as_deref(), Some("1"));
        assert_eq!(at(1, "Status").as_deref(), Some("0"));
        assert_eq!(at(1, "RequiresAuthorization").as_deref(), Some("1"));
        assert_eq!(at(1, "Authorized").as_deref(), Some("0"));
        assert_eq!(at(0, "DirtyFlags").as_deref(), Some("3"));
        assert_eq!(at(0, "ID"), None, "an installed entry files no ID");
        assert_eq!(at(2, "Name"), None, "past the list");
        assert_eq!(cm.get(&["DirtyStatusCount"]).as_deref(), Some("1"));
    }

    /// `UpdateInstalledContentList` (0x004B0120) a second time: a record already listed updates its entry in place (its
    /// number kept), one no record has is removed, a new one takes the next number; an update that adds or removes
    /// nothing leaves the status count as it is.
    #[test]
    fn update_installed_content_list_0x004b0120_updates_removes_and_numbers_on() {
        let mut cm = ContentManager::default();
        cm.update_installed_content_list(&[record("a", "A"), record("b", "B")]);
        let mut a = record("a", "A");
        a.enabled = false;
        cm.update_installed_content_list(&[a.clone(), record("c", "C")]);
        let listed: Vec<(&str, i32, bool)> = cm
            .installed
            .iter()
            .map(|c| (c.uid.as_str(), c.unique_id, c.status))
            .collect();
        assert_eq!(listed, [("a", 0, false), ("c", 2, true)]);
        assert_eq!(cm.dirty_status_count, 2);
        cm.update_installed_content_list(&[a, record("c", "C")]);
        assert_eq!(cm.dirty_status_count, 2);
    }

    #[test]
    fn add_in_enable_disable_and_seen_update_status_and_dirty_count() {
        let mut cm = ContentManager::default();
        cm.update_installed_content_list(&[record("a", "A")]);
        assert_eq!(cm.dirty_status_count, 1);

        assert!(cm.set_add_in_enabled(0, false));
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "Status"]).as_deref(),
            Some("0")
        );
        assert_eq!(cm.dirty_status_count, 2);
        // No-op when unchanged.
        assert!(cm.set_add_in_enabled(0, false));
        assert_eq!(cm.dirty_status_count, 2);

        assert!(cm.set_add_in_seen(0));
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "DetailsViewed"]).as_deref(),
            Some("1")
        );
        assert_eq!(cm.dirty_status_count, 3);
        assert!(!cm.set_add_in_enabled(9, true));
        assert!(!cm.set_add_in_seen(9));
    }

    #[test]
    fn paragon_mods_tab_switches_active_list_with_disjoint_unique_ids() {
        let mut cm = ContentManager::default();
        cm.update_installed_content_list(&[record("DAO_PRC_CP_1", "The Stone Prisoner")]);
        cm.update_paragon_mods_list(&[ParagonModEntry {
            id: "photocam".into(),
            name: "Photo Cam".into(),
            version: "0.1.0".into(),
            author: "Whocares66-Dev".into(),
            link: "https://example.com/photocam".into(),
            image: "paragon_mod_photocam".into(),
            description: "Free-fly camera.".into(),
            enabled: true,
            faulted: None,
        }]);

        // Default tab is Installed Content; installed list is untouched.
        assert_eq!(cm.active_tab(), ContentTab::Installed);
        assert_eq!(cm.get(&["ActiveTab"]).as_deref(), Some("Installed"));
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "Name"]).as_deref(),
            Some("The Stone Prisoner")
        );
        let dlc_uid: i32 = cm
            .get(&["PRCInstalledContentList", "0", "UniqueId"])
            .unwrap()
            .parse()
            .unwrap();

        // Switching to Paragon Mods bumps DirtyStatusCount + DirtyOfferCount and serves mod rows with disjoint UniqueIds.
        let dirty_status_before = cm.dirty_status_count;
        let dirty_offer_before = cm.dirty_offer_count;
        cm.select_tab(ContentTab::ParagonMods);
        assert_eq!(cm.dirty_status_count, dirty_status_before + 1);
        assert_eq!(cm.dirty_offer_count, dirty_offer_before + 1);
        assert_eq!(cm.get(&["ActiveTab"]).as_deref(), Some("ParagonMods"));
        assert_eq!(cm.count("ContentManager.PRCInstalledContentList"), Some(1));
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "Name"]).as_deref(),
            Some("Photo Cam")
        );
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "ReleaseDate"]).as_deref(),
            Some("0.1.0")
        );
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "GameVersion"]).as_deref(),
            Some("example.com/photocam")
        );
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "BioWareContent"]).as_deref(),
            Some("0")
        );
        let mod_uid: i32 = cm
            .get(&["PRCInstalledContentList", "0", "UniqueId"])
            .unwrap()
            .parse()
            .unwrap();
        assert_ne!(dlc_uid, mod_uid);

        // Toggling a Paragon mod updates only paragon_mods, leaving installed intact.
        assert_eq!(cm.set_paragon_mod_enabled(0, false).as_deref(), Some("photocam"));
        assert_eq!(
            cm.get(&["PRCInstalledContentList", "0", "Status"]).as_deref(),
            Some("0")
        );
        assert!(cm.installed[0].status);
    }
}
