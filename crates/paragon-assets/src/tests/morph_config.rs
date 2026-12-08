use crate::MorphConfig;

fn entries(config: &MorphConfig, kind: &str, race_gender: u8) -> Vec<String> {
    config.list(kind, race_gender).to_vec()
}

/// `HandleEndElement` (0x007FF990): a closing tag pops the innermost open element, so the elements after it are
/// read against its parent again. After `</human_male>` a sibling `human_female` is read under `heads` (a race
/// element is taken only under a list, 0x00800B20); after `</heads>`, `hair_colors` is read under `morph_config` (a
/// list for all is taken only under the root, 6).
#[test]
fn a_closing_tag_returns_to_the_parent_element() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <heads>
                <human_male><resource name="a"/></human_male>
                <human_female><resource name="b"/></human_female>
            </heads>
            <hair_colors><resource name="c"/></hair_colors>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 0), ["a"]);
    assert_eq!(entries(&config, "heads", 1), ["b"]);
    assert_eq!(entries(&config, "hair_colors", 0), ["c"]);
}

/// `HandleEndElement` (0x007FF990) pops one element whatever closes: an element `HandleElement` does not know still
/// pushes one (0x16, when nothing else was pushed), so its closing tag pops only it and the list it sits in is
/// still the open one. The resource after it is the list's, and the list after the list is read under the root.
#[test]
fn a_closing_tag_pops_only_the_innermost_element() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <heads>
                <human_male>
                    <resource name="a"/>
                    <unknown><other/></unknown>
                    <resource name="b"/>
                </human_male>
            </heads>
            <skins><resource name="s"/></skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 0), ["a", "b"]);
    assert_eq!(entries(&config, "skins", 0), ["s"]);
}

/// `EndElementCallback` (0x007FFA60) hands every closing tag to `HandleEndElement` (0x007FF990), whatever it
/// closes: a `resource` (self-closed or not), an unknown element two deep, a race, a list. Each pops one element,
/// so the resources after each are read against the same race, the next race under the same list, and the list
/// after it under the root.
#[test]
fn every_closing_tag_pops_one_element_whatever_it_closes() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <hairs>
                <dwarf_male>
                    <resource name="a" cut="0"></resource>
                    <resource name="b" cut="0"/>
                    <unknown><deeper><deepest/></deeper></unknown>
                    <resource name="c" cut="0"/>
                </dwarf_male>
                <dwarf_female><resource name="d" cut="0"/></dwarf_female>
            </hairs>
            <tattoos><resource name="t"/></tattoos>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 2), ["a", "b", "c"]);
    assert_eq!(entries(&config, "hairs", 3), ["d"]);
    assert_eq!(entries(&config, "tattoos", 0), ["t"]);
}

/// The parser that calls `EndElementCallback` (0x007FFA60) is made with no encoding named (0x008514F8), so it takes
/// the file's own: a UTF-16 file's closing tags are reported and pop as an 8-bit file's do, and a hexadecimal
/// character reference in a name is read as its character.
#[test]
fn closing_tags_of_a_utf16_file_pop_as_an_8_bit_files_do() {
    let text = r#"<morph_config><heads><elf_male><resource name="&#x61;"/><other></other><resource name="b"/></elf_male></heads><skins><resource name="s"/></skins></morph_config>"#;
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let config = MorphConfig::load(&bytes);
    assert_eq!(entries(&config, "heads", 4), ["a", "b"]);
    assert_eq!(entries(&config, "skins", 0), ["s"]);
}

/// `LookupKeyword` (0x007FFD70) finds a resource's `name` among its attributes in any case (`String::EqualsNoCase`
/// 0x00851E00): `NAME` and `Name` give the entry as `name` does.
#[test]
fn a_resources_name_is_found_in_any_case() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <resource name="a"/>
                <resource NAME="b"/>
                <resource Name="c"/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["a", "b", "c"]);
}

/// `LookupKeyword` (0x007FFD70) answers at the first attribute whose name matches (0x007FFEBF): of `name` and
/// `NAME` on one resource, the one written first gives the entry.
#[test]
fn the_first_attribute_of_the_name_gives_the_entry() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <resource name="a" NAME="b"/>
                <resource NAME="c" name="d"/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["a", "c"]);
}

/// With no attribute of the key's name `LookupKeyword` (0x007FFD70) answers 0 (0x007FFED6), and `HandleElement`
/// (0x00800B20) then adds nothing: a resource without a `name`, in any case, is no entry of its list.
#[test]
fn a_resource_without_a_name_adds_no_entry() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <heads>
                <human_male>
                    <resource name="a"/>
                    <resource label="x"/>
                    <resource/>
                    <resource name="b"/>
                </human_male>
            </heads>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 0), ["a", "b"]);
}

/// `HandleElement` (0x00800B20) finds a hair's `cut` by `LookupKeyword` (0x007FFD70) too (0x00801D40): `CUT` is
/// found as `cut` is, and of `cut` and `CUT` on one hair the one written first gives the cuts.
#[test]
fn a_hairs_cut_is_found_in_any_case_the_first_written() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <hairs>
                <elf_female>
                    <resource name="a" CUT="01"/>
                    <resource Cut="2" NAME="b" cut="34"/>
                </elf_female>
            </hairs>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 5), ["a", "a", "b"]);
    assert_eq!(entries(&config, "hair_cuts", 5), ["0", "1", "2"]);
}

/// `HandleElement` (0x00800B20) matches element names in any case (`String::EqualsNoCase` 0x00851E00): the root, a
/// list, a race and a resource in capitals or mixed case read as their lower-case forms.
#[test]
fn element_names_are_matched_in_any_case() {
    let config = MorphConfig::load(
        br#"<MORPH_CONFIG>
            <Heads><Human_Male><RESOURCE name="a"/></Human_Male></Heads>
            <SKINS><Resource name="s"/></SKINS>
        </MORPH_CONFIG>"#,
    );
    assert_eq!(entries(&config, "heads", 0), ["a"]);
    assert_eq!(entries(&config, "skins", 0), ["s"]);
}

/// `HandleElement` (0x00800B20) takes a list (a list for all, heads, hairs, beards) only directly under the root
/// (`== 6`, 0x008012D6 and the like): one nested in another list reads nothing, and the list around it gets nothing
/// of what is inside either.
#[test]
fn a_list_is_read_only_directly_under_the_root() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <tattoos><resource name="x"/></tattoos>
            </skins>
            <hair_colors>
                <heads><human_male><resource name="y"/></human_male></heads>
            </hair_colors>
            <eyes_colors><resource name="e"/></eyes_colors>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "tattoos", 0), [""]);
    assert_eq!(entries(&config, "skins", 0), [""]);
    assert_eq!(entries(&config, "heads", 0), [""]);
    assert_eq!(entries(&config, "hair_colors", 0), [""]);
    assert_eq!(entries(&config, "eyes_colors", 0), ["e"]);
}

/// `HandleElement` (0x00800B20) takes a race element only under a list (8 to 0x15): straight under the root it is
/// not, and the resources inside it add nothing.
#[test]
fn a_race_is_read_only_under_a_list() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <human_male><resource name="x"/></human_male>
            <heads><human_male><resource name="a"/></human_male></heads>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 0), ["a"]);
}

/// `HandleElement` (0x00800B20) takes a `resource` only under a race (0 to 5) or a list (8 to 0x15): one inside a
/// resource, or straight under the root, adds nothing.
#[test]
fn a_resource_is_read_only_under_a_race_or_a_list() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <resource name="root"/>
            <skins>
                <resource name="a"><resource name="inner"/></resource>
                <resource name="b"/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
}

/// `HandleElement` (0x00800B20) takes `morph_config` as the root only when no element is open (0x00801B99): one
/// inside a list is no root, so a list inside it is pushed as 0x16 (0x00801BCD) and its resources add nothing, and
/// its closing tag returns to the list around it.
#[test]
fn morph_config_is_the_root_only_when_nothing_is_open() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <morph_config>
                    <tattoos><resource name="x"/></tattoos>
                    <resource name="y"/>
                </morph_config>
                <resource name="s"/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "tattoos", 0), [""]);
    assert_eq!(entries(&config, "skins", 0), ["s"]);
}

/// An element `HandleElement` (0x00800B20) does not take is still one open element (0x16, 0x00801BCD): a resource
/// inside it is pushed as 0x16 too and adds nothing to the list or the race around it, and so is a race inside it.
#[test]
fn what_is_inside_an_element_not_taken_is_not_read() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <unknown><resource name="x"/></unknown>
                <resource name="s"/>
            </skins>
            <heads>
                <human_male>
                    <unknown><resource name="y"/></unknown>
                    <resource name="h"/>
                </human_male>
                <unknown><human_female><resource name="z"/></human_female></unknown>
            </heads>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["s"]);
    assert_eq!(entries(&config, "heads", 0), ["h"]);
    assert_eq!(entries(&config, "heads", 1), [""]);
}

/// `HandleElement` (0x00800B20) puts a resource under a race under `heads` in that race's list ((race + 1) * 0x10),
/// the races numbered human_male 0, human_female 1, dwarf_male 2, dwarf_female 3, elf_male 4, elf_female 5.
#[test]
fn a_head_goes_to_its_races_list() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <heads>
                <elf_female><resource name="ef"/></elf_female>
                <human_male><resource name="hm"/></human_male>
                <dwarf_female><resource name="df"/></dwarf_female>
                <human_female><resource name="hf"/></human_female>
                <elf_male><resource name="em"/></elf_male>
                <dwarf_male><resource name="dm"/></dwarf_male>
            </heads>
        </morph_config>"#,
    );
    for (race_gender, name) in ["hm", "hf", "dm", "df", "em", "ef"].into_iter().enumerate() {
        assert_eq!(entries(&config, "heads", race_gender as u8), [name]);
    }
}

/// `HandleElement` (0x00800B20) puts a resource under a race under `beards` in that race's beards ((race + 0x13) *
/// 0x10); the other races' beards stay empty (the one list `Load` gives no empty entry).
#[test]
fn a_beard_goes_to_its_races_list() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <beards>
                <dwarf_male><resource name="b1"/><resource name="b2"/></dwarf_male>
                <human_male><resource name="b3"/></human_male>
            </beards>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "beards", 2), ["b1", "b2"]);
    assert_eq!(entries(&config, "beards", 0), ["b3"]);
    assert!(entries(&config, "beards", 4).is_empty());
}

/// A resource straight under `heads`, `hairs` or `beards`, with no race between, adds nothing: its parent (8 to 10)
/// is no case of `HandleElement`'s switch (0x00801C85).
#[test]
fn a_resource_under_a_list_by_race_with_no_race_adds_nothing() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <heads><resource name="h"/></heads>
            <hairs><resource name="r" cut="0"/></hairs>
            <beards><resource name="b"/></beards>
        </morph_config>"#,
    );
    for race_gender in 0..6u8 {
        assert_eq!(entries(&config, "heads", race_gender), [""]);
        assert_eq!(entries(&config, "hairs", race_gender), [""]);
        assert!(entries(&config, "beards", race_gender).is_empty());
    }
}

/// `HandleElement` (0x00800B20) puts a resource straight under a list for all in that list (+0x190 + (kind - 0xB) *
/// 0x10), in the file's order: each of the eleven its own.
#[test]
fn a_resource_under_a_list_for_all_goes_to_that_list() {
    let mut text = String::from("<morph_config>");
    for kind in MorphConfig::FOR_ALL {
        text += &format!(r#"<{kind}><resource name="{kind}1"/><resource name="{kind}2"/></{kind}>"#);
    }
    text += "</morph_config>";
    let config = MorphConfig::load(text.as_bytes());
    for kind in MorphConfig::FOR_ALL {
        assert_eq!(entries(&config, kind, 0), [format!("{kind}1"), format!("{kind}2")]);
    }
}

/// A race inside a list for all is taken (it is under a list), but the resources under it add nothing: their
/// grandparent (0xB to 0x15) is no list by race (0x00801CB3).
#[test]
fn a_race_inside_a_list_for_all_adds_nothing() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <resource name="a"/>
                <human_male><resource name="x"/></human_male>
                <resource name="b"/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
    assert_eq!(entries(&config, "heads", 0), [""]);
}

/// Under a race under `hairs`, each character '0' to '4' of the resource's `cut` makes one hair of its name and one
/// cut of that digit, in the cut's order, a repeat again (0x00801DFD, 0x00801E14); any other character is skipped.
#[test]
fn each_cut_digit_makes_one_hair() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <hairs>
                <elf_male>
                    <resource name="a" cut="4x05"/>
                    <resource name="b" cut="11"/>
                </elf_male>
            </hairs>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 4), ["a", "a", "b", "b"]);
    assert_eq!(entries(&config, "hair_cuts", 4), ["4", "0", "1", "1"]);
}

/// A hair whose `cut` has characters but none '0' to '4' makes no hair at all (the loop at 0x00801DF0 pushes only
/// for those digits).
#[test]
fn a_cut_with_no_digit_0_to_4_makes_no_hair() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <hairs>
                <human_female>
                    <resource name="a" cut="1"/>
                    <resource name="b" cut="59z"/>
                    <resource name="c" cut="2"/>
                </human_female>
            </hairs>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 1), ["a", "c"]);
    assert_eq!(entries(&config, "hair_cuts", 1), ["1", "2"]);
}

/// A hair with an empty `cut` makes one hair of its name and no cut (0x00801D6A: the name alone pushed to the
/// hairs, nothing to the cuts at (race + 0xD) * 0x10); `Load` (0x00802473) then gives the race a cut per hair, so
/// its cut is 0.
#[test]
fn an_empty_cut_makes_one_hair_whose_cut_is_0() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <hairs>
                <dwarf_female><resource name="a" cut=""/></dwarf_female>
            </hairs>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 3), ["a"]);
    assert_eq!(entries(&config, "hair_cuts", 3), ["0"]);
}

/// `StartElementCallback` (0x00802260) hands every opening tag to `HandleElement` (0x00800B20) once, in the text's
/// order, a self-closed one as one written open and closed: the resources' entries keep the file's order whichever
/// way each is written.
#[test]
fn every_opening_tag_is_handed_on_once_in_order() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <heads>
                <dwarf_male>
                    <resource name="a"/>
                    <resource name="b"></resource>
                    <resource name="c" />
                    <resource name="d"></resource>
                </dwarf_male>
            </heads>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 2), ["a", "b", "c", "d"]);
}

/// `StartElementCallback` (0x00802260) hands on the tag's attributes as the parser read them, character references
/// read and either quote taken: a resource's `name` is found after any other attributes, its value as written.
#[test]
fn the_name_is_found_after_other_attributes_its_references_read() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <skins>
                <resource label="x" cut = '1' name="a&amp;b"/>
                <resource other='y' name = 'c&#100;&lt;'/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["a&b", "cd<"]);
}

/// `HandleElement` (0x00800B20) searches the attributes up to the parser's count of those written in the tag
/// (`XML_GetSpecifiedAttributeCount` 0x008528C0, called at 0x00802268): a resource with none written finds no
/// `name`, even where a doctype gives `name` a default.
#[test]
fn a_resource_with_no_attribute_written_adds_no_entry_whatever_the_doctype() {
    let config = MorphConfig::load(
        br#"<!DOCTYPE morph_config [<!ATTLIST resource name CDATA "dflt">]>
        <morph_config>
            <skins>
                <resource name="a"/>
                <resource/>
                <resource name="b"/>
            </skins>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
}

/// `~CharGenMorphConfig` (0x007FFC10) releases every list the config holds: the lists for all and each race's and
/// gender's heads, hairs and beards. A config read after one is gone holds its own file's entries alone, none of
/// the earlier one's, in any list for any race and gender.
#[test]
fn a_config_read_after_another_holds_none_of_its_entries() {
    let first = MorphConfig::load(
        br#"<morph_config>
            <heads><human_male><resource name="old_head"/></human_male></heads>
            <hairs><elf_female><resource name="old_hair" cut="0"/></elf_female></hairs>
            <beards><dwarf_male><resource name="old_beard"/></dwarf_male></beards>
            <skin_colors><resource name="old_skin"/></skin_colors>
            <tattoos><resource name="old_tattoo"/></tattoos>
        </morph_config>"#,
    );
    assert_eq!(entries(&first, "heads", 0), ["old_head"]);
    drop(first);
    let second = MorphConfig::load(
        br#"<morph_config>
            <heads><human_male><resource name="new_head"/></human_male></heads>
            <tattoos><resource name="new_tattoo"/></tattoos>
        </morph_config>"#,
    );
    assert_eq!(entries(&second, "heads", 0), ["new_head"]);
    assert_eq!(entries(&second, "tattoos", 0), ["new_tattoo"]);
    for kind in MorphConfig::BY_RACE.into_iter().chain(MorphConfig::FOR_ALL) {
        for race_gender in 0..6u8 {
            assert!(
                entries(&second, kind, race_gender)
                    .iter()
                    .all(|e| !e.starts_with("old_")),
                "{kind} for {race_gender} keeps an entry of the config before"
            );
        }
    }
}

/// With no file `Load` (0x00802290) skips the parse (0x008022E3) but still fills the lists: every race's heads and
/// hairs and every list for all one empty name, every race's cuts one cut 0, the beards none.
#[test]
fn without_a_file_every_list_but_the_beards_holds_one_empty_entry() {
    let config = MorphConfig::load(&[]);
    for race_gender in 0..6u8 {
        assert_eq!(entries(&config, "heads", race_gender), [""]);
        assert_eq!(entries(&config, "hairs", race_gender), [""]);
        assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
        assert!(entries(&config, "beards", race_gender).is_empty());
    }
    for kind in MorphConfig::FOR_ALL {
        assert_eq!(entries(&config, kind, 0), [""], "{kind}");
    }
}

/// `Load` (0x00802390) gives a race's heads an empty name only where none was read: a race with heads keeps just
/// its own, the others get the one empty name.
#[test]
fn a_race_without_heads_gets_one_empty_head() {
    let config = MorphConfig::load(
        br#"<morph_config><heads><elf_male><resource name="a"/><resource name="b"/></elf_male></heads></morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 4), ["a", "b"]);
    for race_gender in [0, 1, 2, 3, 5] {
        assert_eq!(entries(&config, "heads", race_gender), [""]);
    }
}

/// `Load` (0x008023DE) gives a race's hairs an empty name where none was read, and then that race's cuts are one
/// cut 0 (0x00802473); a race with hairs keeps its own hairs and cuts.
#[test]
fn a_race_without_hairs_gets_one_empty_hair_of_cut_0() {
    let config = MorphConfig::load(
        br#"<morph_config><hairs><human_female><resource name="a" cut="23"/></human_female></hairs></morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 1), ["a", "a"]);
    assert_eq!(entries(&config, "hair_cuts", 1), ["2", "3"]);
    for race_gender in [0, 2, 3, 4, 5] {
        assert_eq!(entries(&config, "hairs", race_gender), [""]);
        assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
    }
}

/// `Load` makes a race's cuts as many as its hairs (0x00802447, 0x00802473): the hairs with an empty cut made no
/// cut, so cut 0 is added at the end for each, the cuts read keeping their order and not their hairs' places.
#[test]
fn the_cuts_are_made_as_many_as_the_hairs_with_0_at_the_end() {
    let config = MorphConfig::load(
        br#"<morph_config>
            <hairs>
                <dwarf_male>
                    <resource name="a" cut=""/>
                    <resource name="b" cut="3"/>
                    <resource name="c" cut=""/>
                    <resource name="d" cut="12"/>
                </dwarf_male>
            </hairs>
        </morph_config>"#,
    );
    assert_eq!(entries(&config, "hairs", 2), ["a", "b", "c", "d", "d"]);
    assert_eq!(entries(&config, "hair_cuts", 2), ["3", "1", "2", "0", "0"]);
}

/// `Load` (0x008024B4 to 0x00802810) gives each of the eleven lists for all an empty name where none was read; a
/// list with entries keeps just its own.
#[test]
fn a_list_for_all_without_entries_gets_one_empty_entry() {
    let config = MorphConfig::load(
        br#"<morph_config><tattoos><resource name="t"/></tattoos><skin_colors><resource name="s"/></skin_colors></morph_config>"#,
    );
    for kind in MorphConfig::FOR_ALL {
        let want: &[&str] = match kind {
            "tattoos" => &["t"],
            "skin_colors" => &["s"],
            _ => &[""],
        };
        assert_eq!(entries(&config, kind, 0), want, "{kind}");
    }
}

/// `Load` gives the beards no empty entry: a race with none read has none, one with beards keeps just its own.
#[test]
fn a_race_without_beards_has_none() {
    let config = MorphConfig::load(
        br#"<morph_config><beards><human_male><resource name="b"/></human_male></beards></morph_config>"#,
    );
    assert_eq!(entries(&config, "beards", 0), ["b"]);
    for race_gender in 1..6u8 {
        assert!(entries(&config, "beards", race_gender).is_empty());
    }
}

/// The constructor (0x00802CD0) makes every list empty: a file of one head for one race gives that race that head
/// alone, and every other list only what `Load`'s tail puts in (an empty name, a cut 0, no beard).
#[test]
fn a_new_config_holds_only_what_its_file_gives() {
    let config = MorphConfig::load(
        br#"<morph_config><heads><dwarf_female><resource name="h"/></dwarf_female></heads></morph_config>"#,
    );
    assert_eq!(entries(&config, "heads", 3), ["h"]);
    for race_gender in 0..6u8 {
        if race_gender != 3 {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
        }
        assert_eq!(entries(&config, "hairs", race_gender), [""]);
        assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
        assert!(entries(&config, "beards", race_gender).is_empty());
    }
    for kind in MorphConfig::FOR_ALL {
        assert_eq!(entries(&config, kind, 0), [""], "{kind}");
    }
}

/// The constructor (0x00802CFA) starts the element stack empty, so a `morph_config` written first is read with
/// nothing open and taken as the root: the lists in it are read.
#[test]
fn the_first_morph_config_is_the_root() {
    let config = MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins></morph_config>"#);
    assert_eq!(entries(&config, "skins", 0), ["s"]);
}

/// `Load` does not look at the parser's answer (0x0080233B): a text with no `morph_config` root is still a config,
/// its lists filled; a text that goes wrong partway keeps what was read before the fault.
#[test]
fn a_text_without_a_root_or_gone_wrong_still_gives_the_lists() {
    let rootless = MorphConfig::load(br#"<other><skins><resource name="x"/></skins></other>"#);
    assert_eq!(entries(&rootless, "skins", 0), [""]);
    assert_eq!(entries(&rootless, "heads", 0), [""]);
    let broken = MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins><tattoos><resource name="t"#);
    assert_eq!(entries(&broken, "skins", 0), ["s"]);
    assert_eq!(entries(&broken, "tattoos", 0), [""]);
    assert!(entries(&broken, "beards", 0).is_empty());
}
