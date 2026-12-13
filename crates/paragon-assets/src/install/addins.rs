use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use paragon_formats::{addins, xml};

use super::paths::{find_ci, folders_sorted};

/// An add-in or offer record parsed from `AddIns.xml` or `offers.xml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AddInEntry {
    /// Unique identifier (`UID` attribute, e.g. `"DAO_PRC_CP_1"`).
    pub uid: String,
    /// Record name (`Name` attribute, e.g. `"PRC_CP1_Cailan"`).
    pub name: String,
    /// `<Title DefaultText="...">`.
    pub title: String,
    /// `<Title>` localized slots in [`addins::TITLE_LANGUAGES`] order.
    pub titles: [String; 10],
    /// Module extended (`ExtendedModuleUID`, e.g. `"Single Player"`).
    pub extends: String,
    /// `<Type>` element value (0 when absent: 1 = standalone campaign, 2 = content add-in).
    pub kind: i32,
    /// `Priority` attribute, if present.
    pub priority: Option<i32>,
    /// `Enabled` attribute, if present (`None` for offers).
    pub enabled: Option<bool>,
    /// `State` attribute, if present.
    pub state: Option<i32>,
    /// `BioWare` attribute.
    pub bioware: bool,
    /// Source selected at discovery for both placement and authorization.
    pub source: Option<u32>,
}

impl AddInEntry {
    fn priority(&self) -> i32 {
        self.priority.unwrap_or(-1)
    }

    /// LoadAddIns rejects the unset priority before mounting an enabled add-in.
    pub(super) fn active(&self) -> bool {
        self.enabled == Some(true) && self.priority() != -1
    }

    /// Returns the add-in's title in `locale` matching `AddInRecord::GetLocalizedText` (0x005EDEE0) /
    /// DAOLib's `TitleIn`: ASCII-lowercases `locale`, takes the matching language slot or `"en-us"` for an
    /// unknown locale, never falls back to `DefaultText`, and returns `""` when that slot is empty.
    pub(crate) fn title_in(&self, locale: &str) -> &str {
        let slot = addins::TITLE_LANGUAGES
            .iter()
            .position(|lang| lang.eq_ignore_ascii_case(locale))
            .unwrap_or(0);
        &self.titles[slot]
    }
}

// ---------------------------------------------------------------------------
// MSVC 2005 std::sort (AddInOrder.h) for exact add-in / offer priority slots
// ---------------------------------------------------------------------------

pub(super) fn slots(items: &[AddInEntry], enabled_only: bool) -> HashMap<String, i32> {
    let order = addin_order(items, enabled_only);
    let mut map = HashMap::with_capacity(order.len());
    for (slot, idx) in order.into_iter().enumerate() {
        map.entry(items[idx].uid.to_ascii_lowercase()).or_insert(slot as i32);
    }
    map
}

pub(super) fn addin_order(items: &[AddInEntry], enabled_only: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len())
        .rev()
        .filter(|&i| !enabled_only || items[i].active())
        .collect();
    let mut sorter = Vc8Sorter {
        a: &mut order,
        less: |a: usize, b: usize| items[a].priority() > items[b].priority(),
    };
    sorter.sort();
    order
}

struct Vc8Sorter<'a, F> {
    a: &'a mut [usize],
    less: F,
}

impl<F: Fn(usize, usize) -> bool> Vc8Sorter<'_, F> {
    const INSERTION_MOST: usize = 32;
    const NINTHER_PAST: usize = 40;

    fn sort(&mut self) {
        let len = self.a.len();
        self.range(0, len, len);
    }

    fn less_at(&self, i: usize, j: usize) -> bool {
        (self.less)(self.a[i], self.a[j])
    }

    fn equal(&self, i: usize, j: usize) -> bool {
        !self.less_at(i, j) && !self.less_at(j, i)
    }

    fn median3(&mut self, first: usize, mid: usize, last: usize) {
        if self.less_at(mid, first) {
            self.a.swap(mid, first);
        }
        if self.less_at(last, mid) {
            self.a.swap(last, mid);
        }
        if self.less_at(mid, first) {
            self.a.swap(mid, first);
        }
    }

    fn median(&mut self, first: usize, mid: usize, last: usize) {
        if Self::NINTHER_PAST < last - first {
            let step = (last - first + 1) / 8;
            self.median3(first, first + step, first + 2 * step);
            self.median3(mid - step, mid, mid + step);
            self.median3(last - 2 * step, last - step, last);
            self.median3(first + step, mid, last - step);
        } else {
            self.median3(first, mid, last);
        }
    }

    fn partition(&mut self, first: usize, last: usize) -> (usize, usize) {
        let mid = first + (last - first) / 2;
        self.median(first, mid, last - 1);
        let mut p_first = mid;
        let mut p_last = mid + 1;
        while first < p_first && self.equal(p_first - 1, p_first) {
            p_first -= 1;
        }
        while p_last < last && self.equal(p_last, p_first) {
            p_last += 1;
        }
        let mut g_first = p_last;
        let mut g_last = p_first;
        loop {
            while g_first < last {
                if self.less_at(p_first, g_first) {
                    g_first += 1;
                } else if self.less_at(g_first, p_first) {
                    break;
                } else {
                    self.a.swap(p_last, g_first);
                    p_last += 1;
                    g_first += 1;
                }
            }
            while first < g_last {
                if self.less_at(g_last - 1, p_first) {
                    g_last -= 1;
                } else if self.less_at(p_first, g_last - 1) {
                    break;
                } else {
                    p_first -= 1;
                    g_last -= 1;
                    self.a.swap(p_first, g_last);
                }
            }
            if g_last == first && g_first == last {
                return (p_first, p_last);
            }
            if g_last == first {
                if p_last != g_first {
                    self.a.swap(p_first, p_last);
                }
                p_last += 1;
                self.a.swap(p_first, g_first);
                p_first += 1;
                g_first += 1;
            } else if g_first == last {
                g_last -= 1;
                p_first -= 1;
                if g_last != p_first {
                    self.a.swap(g_last, p_first);
                }
                p_last -= 1;
                self.a.swap(p_first, p_last);
            } else {
                g_last -= 1;
                self.a.swap(g_first, g_last);
                g_first += 1;
            }
        }
    }

    fn insertion(&mut self, first: usize, last: usize) {
        for next in (first + 1)..last {
            let value = self.a[next];
            let mut at = next;
            if (self.less)(value, self.a[first]) {
                while at > first {
                    self.a[at] = self.a[at - 1];
                    at -= 1;
                }
            } else {
                while (self.less)(value, self.a[at - 1]) {
                    self.a[at] = self.a[at - 1];
                    at -= 1;
                }
            }
            self.a[at] = value;
        }
    }

    fn range(&mut self, mut first: usize, mut last: usize, mut ideal: usize) {
        while Self::INSERTION_MOST < last - first && 0 < ideal {
            let (pivots, after) = self.partition(first, last);
            ideal /= 2;
            ideal += ideal / 2;
            if pivots - first < last - after {
                self.range(first, pivots, ideal);
                first = after;
            } else {
                self.range(after, last, ideal);
                last = pivots;
            }
        }
        if 1 < last - first {
            self.insertion(first, last);
        }
    }
}

// ---------------------------------------------------------------------------
// AddIns.xml and offers.xml parsing (using paragon_formats::xml)
// ---------------------------------------------------------------------------

pub(super) fn parse_addins_xml(bytes: &[u8], tag: &str) -> Vec<AddInEntry> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let Some(root) = xml::read(bytes) else {
        return Vec::new();
    };
    root.child_elements(tag).filter_map(parse_addin_element).collect()
}

pub(super) fn parse_manifest_xml(bytes: &[u8], list_tag: &str, item_tag: &str) -> Vec<AddInEntry> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let Some(root) = xml::read(bytes) else {
        return Vec::new();
    };
    if root.name != "Manifest" {
        return Vec::new();
    }
    let Some(list) = root.child_elements(list_tag).next() else {
        return Vec::new();
    };
    list.child_elements(item_tag).filter_map(parse_addin_element).collect()
}

pub(super) fn scan_manifests(roots: &[PathBuf], list_tag: &str, item_tag: &str) -> Vec<AddInEntry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for root in roots {
        for (_, folder) in folders_sorted(root) {
            let manifest = find_ci(&folder, "manifest.xml");
            let Ok(bytes) = fs::read(&manifest) else {
                continue;
            };
            for item in parse_manifest_xml(&bytes, list_tag, item_tag) {
                let key = item.uid.to_ascii_lowercase();
                if !key.is_empty() && seen.insert(key) {
                    entries.push(item);
                }
            }
        }
    }
    entries
}

fn parse_addin_element(e: &xml::Element) -> Option<AddInEntry> {
    let uid = e.attribute("UID").unwrap_or_default().to_owned();
    if uid.is_empty() {
        return None;
    }
    let name = e.attribute("Name").unwrap_or_default().to_owned();
    let extends = addins::extended_module(e).to_owned();
    let kind = e
        .first_child_element("Type")
        .and_then(xml::Element::text)
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(0);
    let priority = addins::number(e, "Priority");
    let state = addins::number(e, "State");
    let enabled = addins::number(e, "Enabled").map(|v| v != 0);
    let bioware = addins::number(e, "BioWare").is_some_and(|v| v != 0);

    let mut title = String::new();
    let mut titles: [String; 10] = Default::default();
    if let Some(title_el) = e.first_child_element("Title") {
        title = title_el.attribute("DefaultText").unwrap_or_default().to_owned();
        for (slot, lang) in titles.iter_mut().zip(addins::TITLE_LANGUAGES) {
            if let Some(child) = title_el.first_child_element(lang)
                && let Some(text) = child.text()
            {
                *slot = text.to_owned();
            }
        }
    }

    Some(AddInEntry {
        uid,
        name,
        title,
        titles,
        extends,
        kind,
        priority,
        enabled,
        state,
        bioware,
        source: None,
    })
}
