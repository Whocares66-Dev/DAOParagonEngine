use crate::MorphConfig;

// The eleven shared lists recognized by CharGenMorphConfig::HandleElement (0x00800B20).
// Keep the XML spellings independent of the parser's own table.
const SHARED: [&str; 11] = [
    "hair_colors",
    "skin_colors",
    "eyes_colors",
    "eyes_makeup_colors",
    "blush_makeup_colors",
    "lip_makeup_colors",
    "brow_stubble_colors",
    "crew_cut_colors",
    "tattoo_colors",
    "tattoos",
    "skins",
];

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
    assert_eq!(config.list("hairs", 2), ["a", "b", "c"]);
    assert_eq!(config.list("hairs", 3), ["d"]);
    assert_eq!(config.list("tattoos", 0), ["t"]);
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
    assert_eq!(config.list("heads", 4), ["a", "b"]);
    assert_eq!(config.list("skins", 0), ["s"]);
}

/// LookupKeyword (0x007FFD70) takes the first case-insensitive match, with character
/// references already expanded by the parser (StartElementCallback 0x00802260).
#[test]
fn resource_names_use_the_first_matching_attribute() {
    for (resources, expected) in [
        (
            r#"<resource name="a"/><resource NAME="b"/><resource Name="c"/>"#,
            &["a", "b", "c"][..],
        ),
        (
            r#"<resource name="a" NAME="b"/><resource NAME="c" name="d"/>"#,
            &["a", "c"],
        ),
        (
            r#"<resource label="x" cut = '1' name="a&amp;b"/><resource other='y' name = 'c&#100;&lt;'/>"#,
            &["a&b", "cd<"],
        ),
    ] {
        let xml = format!("<morph_config><skins>{resources}</skins></morph_config>");
        let config = MorphConfig::load(xml.as_bytes());
        assert_eq!(config.list("skins", 0), expected, "{resources}");
    }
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
    assert_eq!(config.list("heads", 0), ["a", "b"]);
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
    assert_eq!(config.list("heads", 0), ["a"]);
    assert_eq!(config.list("skins", 0), ["s"]);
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
    assert_eq!(config.list("tattoos", 0), [""]);
    assert_eq!(config.list("skins", 0), [""]);
    assert_eq!(config.list("heads", 0), [""]);
    assert_eq!(config.list("hair_colors", 0), [""]);
    assert_eq!(config.list("eyes_colors", 0), ["e"]);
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
    assert_eq!(config.list("heads", 0), ["a"]);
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
    assert_eq!(config.list("skins", 0), ["a", "b"]);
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
    assert_eq!(config.list("tattoos", 0), [""]);
    assert_eq!(config.list("skins", 0), ["s"]);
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
    assert_eq!(config.list("skins", 0), ["s"]);
    assert_eq!(config.list("heads", 0), ["h"]);
    assert_eq!(config.list("heads", 1), [""]);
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
        assert_eq!(config.list("heads", race_gender as u8), [name]);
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
    assert_eq!(config.list("beards", 2), ["b1", "b2"]);
    assert_eq!(config.list("beards", 0), ["b3"]);
    assert!(config.list("beards", 4).is_empty());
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
        assert_eq!(config.list("heads", race_gender), [""]);
        assert_eq!(config.list("hairs", race_gender), [""]);
        assert!(config.list("beards", race_gender).is_empty());
    }
}

/// `HandleElement` (0x00800B20) puts a resource straight under a list for all in that list (+0x190 + (kind - 0xB) *
/// 0x10), in the file's order: each of the eleven its own.
#[test]
fn a_resource_under_a_list_for_all_goes_to_that_list() {
    let mut text = String::from("<morph_config>");
    for kind in SHARED {
        text += &format!(r#"<{kind}><resource name="{kind}1"/><resource name="{kind}2"/></{kind}>"#);
    }
    text += "</morph_config>";
    let config = MorphConfig::load(text.as_bytes());
    for kind in SHARED {
        assert_eq!(config.list(kind, 0), [format!("{kind}1"), format!("{kind}2")]);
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
    assert_eq!(config.list("skins", 0), ["a", "b"]);
    assert_eq!(config.list("heads", 0), [""]);
}

/// HandleElement (0x00800B20) expands a hair once per cut digit 0..4, keeping
/// repetitions and ignoring other characters. An empty cut appends only a hair.
/// Load (0x00802290) pads the cuts with zeros at the end, even for gaps in the middle.
#[test]
fn hair_choices_follow_cut_order_then_pad_to_the_hair_count() {
    for (race, slot, resources, hairs, cuts) in [
        (
            "elf_female",
            5,
            r#"<resource name="a" CUT="01"/><resource Cut="2" NAME="b" cut="34"/>"#,
            &["a", "a", "b"][..],
            &["0", "1", "2"][..],
        ),
        (
            "elf_male",
            4,
            r#"<resource name="a" cut="4x05"/><resource name="b" cut="11"/>"#,
            &["a", "a", "b", "b"],
            &["4", "0", "1", "1"],
        ),
        (
            "human_female",
            1,
            r#"<resource name="a" cut="1"/><resource name="b" cut="59z"/><resource name="c" cut="2"/>"#,
            &["a", "c"],
            &["1", "2"],
        ),
        ("dwarf_female", 3, r#"<resource name="a" cut=""/>"#, &["a"], &["0"]),
        (
            "dwarf_male",
            2,
            r#"<resource name="a" cut=""/><resource name="b" cut="3"/>
            <resource name="c" cut=""/><resource name="d" cut="12"/>"#,
            &["a", "b", "c", "d", "d"],
            &["3", "1", "2", "0", "0"],
        ),
    ] {
        let xml = format!("<morph_config><hairs><{race}>{resources}</{race}></hairs></morph_config>");
        let config = MorphConfig::load(xml.as_bytes());
        assert_eq!(config.list("hairs", slot), hairs, "{race}");
        assert_eq!(config.list("hair_cuts", slot), cuts, "{race}");
    }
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
    assert_eq!(config.list("heads", 2), ["a", "b", "c", "d"]);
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
    assert_eq!(config.list("skins", 0), ["a", "b"]);
}

/// Load (0x00802290) fills only empty lists, even when the file is absent.
/// Empty heads, hairs and shared lists get one blank name, hair cuts get zero,
/// and beards stay empty.
#[test]
fn missing_lists_receive_the_defaults_for_their_kind() {
    for (xml, populated) in [
        ("", false),
        (
            r#"<morph_config>
            <heads><elf_male><resource name="a"/><resource name="b"/></elf_male></heads>
            <hairs><human_female><resource name="a" cut="23"/></human_female></hairs>
            <beards><human_male><resource name="b"/></human_male></beards>
            <tattoos><resource name="t"/></tattoos>
            <skin_colors><resource name="s"/></skin_colors>
        </morph_config>"#,
            true,
        ),
    ] {
        let config = MorphConfig::load(xml.as_bytes());
        for race in 0..6 {
            for (kind, slot, values, fallback) in [
                ("heads", 4, &["a", "b"][..], &[""][..]),
                ("hairs", 1, &["a", "a"], &[""]),
                ("hair_cuts", 1, &["2", "3"], &["0"]),
                ("beards", 0, &["b"], &[]),
            ] {
                let expected = if populated && race == slot { values } else { fallback };
                assert_eq!(config.list(kind, race), expected, "{kind} for {race} in {xml}");
            }
        }
        for kind in SHARED {
            let expected = match (populated, kind) {
                (true, "tattoos") => "t",
                (true, "skin_colors") => "s",
                _ => "",
            };
            assert_eq!(config.list(kind, 0), [expected], "{kind} in {xml}");
        }
    }
}

/// `Load` does not look at the parser's answer (0x0080233B): a text with no `morph_config` root is still a config,
/// its lists filled; a text that goes wrong partway keeps what was read before the fault.
#[test]
fn a_text_without_a_root_or_gone_wrong_still_gives_the_lists() {
    let rootless = MorphConfig::load(br#"<other><skins><resource name="x"/></skins></other>"#);
    assert_eq!(rootless.list("skins", 0), [""]);
    assert_eq!(rootless.list("heads", 0), [""]);
    let broken = MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins><tattoos><resource name="t"#);
    assert_eq!(broken.list("skins", 0), ["s"]);
    assert_eq!(broken.list("tattoos", 0), [""]);
    assert!(broken.list("beards", 0).is_empty());
}
