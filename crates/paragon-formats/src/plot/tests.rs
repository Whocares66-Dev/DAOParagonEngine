use super::*;
use crate::gff4::test_file::{GENERIC_REFS, Gff4, S32, STRING, STRUCT_REFS, TLK, U8, U32};
use crate::gff4::{GENERIC, LIST, STRUCT};

#[test]
fn proof_plot_loader_reads_the_list_without_a_plts_tag() {
    // PlotManager::LoadPlotResources (0x0075DB80) selects .plo names and counts
    // PlotPlots in the root. Plots::GetPlotStruct (0x0075C1B0) reads that list.
    let mut b = Gff4::new(*b"TEST", *b"V1.0");
    let top = b.template(*b"PLTS", &[(PLOTS, 1, LIST | STRUCT)]);
    let plot = b.template(*b"PLOT", &[(GUID, STRING, 0)]);
    let root = b.add(top);
    let row = b.inline_list(root, PLOTS, plot, 1)[0];
    b.string(row, GUID, "7F0D8B7B630644D3BB8DC50023550AB7");
    assert_eq!(plots(&b.bytes()).ok().map(|v| v.len()), Some(1));
}

/// The templates of a plot file: the top struct, a plot, a flag and an assist.
fn shapes(b: &mut Gff4) -> (u16, u16, u16, u16) {
    // Templates refer to one another by index: the top is 0, the plot 1, the flag 2, the assist 3.
    let top = b.template(*b"PLTS", &[(PLOTS, 1, STRUCT_REFS)]);
    let plot = b.template(
        *b"PLOT",
        &[
            (TEMPLATE_RES_REF, STRING, 0),
            (GUID, STRING, 0),
            (NAME, TLK, 0),
            (SCRIPT, STRING, 0),
            (PRIORITY, S32, 0),
            (STORED, U32, 0),
            (STORED + 1, U32, 0),
            (STORED + 2, U32, 0),
            (STORED + 3, U32, 0),
            (PARENT, STRING, 0),
            (ENTRY_TYPE, S32, 0),
            (ALLOW_PAUSING, U8, 0),
            (FLAGS, 2, STRUCT_REFS),
        ],
    );
    let flag = b.template(
        *b"FLAG",
        &[
            (FLAG_ID, S32, 0),
            (FLAG_NAME, STRING, 0),
            (FLAG_REWARD, S32, 0),
            (FLAG_JOURNAL, TLK, 0),
            (FLAG_ENDS_PLOT, U8, 0),
            (ASSISTS, 3, STRUCT_REFS),
        ],
    );
    let assist = b.template(*b"ASST", &[(ASSIST_TAG, STRING, 0), (ASSIST_ADVANCES, U8, 0)]);
    (top, plot, flag, assist)
}

/// A plot file of one plot, its stored state, two flags (one stored and set, one defined) and an assist.
fn one_plot() -> Vec<u8> {
    let mut b = Gff4::new(*b"PLTS", *b"V1.0");
    let (top, plot, flag, assist) = shapes(&mut b);
    let root = b.add(top);
    let p = b.add(plot);
    let stored = b.add(flag);
    let defined = b.add(flag);
    let mark = b.add(assist);
    b.words(root, PLOTS, &[p.offset]);
    b.string(p, TEMPLATE_RES_REF, "aoa100pt_gens");
    b.string(p, GUID, "7F0D8B7B630644D3BB8DC50023550AB7");
    b.tlk(p, NAME, 1234);
    b.string(p, SCRIPT, "plot_core");
    b.u32(p, PRIORITY, 3);
    b.u32(p, STORED, 1 << 5);
    b.u32(p, STORED + 1, 1);
    b.string(p, PARENT, "");
    b.u32(p, ENTRY_TYPE, 2);
    b.u8(p, ALLOW_PAUSING, 1);
    b.words(p, FLAGS, &[stored.offset, defined.offset]);
    b.u32(stored, FLAG_ID, 5);
    b.string(stored, FLAG_NAME, "AOA_GENS_STARTED");
    b.u32(stored, FLAG_REWARD, 7);
    b.tlk(stored, FLAG_JOURNAL, 99);
    b.u8(stored, FLAG_ENDS_PLOT, 0);
    b.words(stored, ASSISTS, &[mark.offset]);
    b.string(mark, ASSIST_TAG, "ao_mark");
    b.u8(mark, ASSIST_ADVANCES, 255);
    b.u32(defined, FLAG_ID, 256);
    b.string(defined, FLAG_NAME, "AOA_GENS_DONE");
    b.u8(defined, FLAG_ENDS_PLOT, 255);
    b.words(defined, ASSISTS, &[]);
    b.bytes()
}

/// A plot shall give its resref, GUID, name, script, priority, parent, entry type and pausing as the file has
/// them, and each flag its number, name, reward, journal text, whether it ends the plot, and its assists.
#[test]
fn a_plot_and_its_flags_are_read_as_the_file_has_them() {
    let read = plots(&one_plot()).unwrap();
    assert_eq!(read.len(), 1);
    let p = &read[0];
    assert_eq!(p.resref.as_deref(), Some("aoa100pt_gens"));
    assert_eq!(p.guid.as_deref(), Some("7F0D8B7B630644D3BB8DC50023550AB7"));
    assert_eq!(p.name.as_ref().map(|n| (n.strref, n.text.as_str())), Some((1234, "")));
    assert_eq!(
        (
            p.script.as_deref(),
            p.priority,
            p.parent.as_deref(),
            p.entry_type,
            p.allow_pausing
        ),
        (Some("plot_core"), Some(3), Some(""), Some(2), Some(1))
    );
    let flag = &p.flags[0];
    assert_eq!(flag.id, Some(5));
    assert_eq!(
        (
            flag.name.as_deref(),
            flag.reward,
            flag.ends_plot,
            flag.journal.as_ref().map(|j| j.strref)
        ),
        (Some("AOA_GENS_STARTED"), Some(7), Some(0), Some(99))
    );
    assert_eq!(
        flag.assists,
        [Assist {
            tag: Some("ao_mark".into()),
            advances_plot: Some(255)
        }]
    );
    assert_eq!(p.flags.len(), 2);
    assert_eq!((p.flags[1].id, p.flags[1].ends_plot), (Some(256), Some(255)));
    assert!(p.flag(6).is_none());
}

/// A field the file lacks shall be none, apart from a field that is there and holds 0: a plot without a journal
/// image, a parent GUID or a multi-reward flag has none of them.
#[test]
fn a_field_the_file_lacks_is_none_and_a_zero_is_kept() {
    let read = plots(&one_plot()).unwrap();
    let p = &read[0];
    assert_eq!((p.journal_image.as_deref(), p.parent_guid.as_deref()), (None, None));
    let flag = p.flag(5).unwrap();
    assert_eq!(
        (flag.multi_reward, flag.ends_plot, flag.area_location_tag.as_deref()),
        (None, Some(0), None)
    );
    assert_eq!(p.stored, [Some(1 << 5), Some(1), Some(0), Some(0)]);
}

/// Every plot of the list shall be read, as the exe reads them by index, and a flag without a number shall be
/// found as flag 0, as the exe's search finds it.
#[test]
fn every_plot_of_the_list_is_read_and_a_flag_without_a_number_is_flag_zero() {
    // The top's plots are a generic list, so its two plots may be of two templates: the second's flags are of a
    // template without a number.
    let mut b = Gff4::new(*b"PLTS", *b"V1.0");
    let top = b.template(*b"PLTS", &[(PLOTS, GENERIC, GENERIC_REFS)]);
    let plain = b.template(*b"PLOT", &[(GUID, STRING, 0)]);
    let bare = b.template(*b"FLAG", &[(FLAG_NAME, STRING, 0)]);
    let with_flags = b.template(*b"PLOT", &[(GUID, STRING, 0), (FLAGS, bare, STRUCT_REFS)]);
    let root = b.add(top);
    let first = b.add(plain);
    let second = b.add(with_flags);
    let flag = b.add(bare);
    b.generic_structs(root, PLOTS, &[first, second]);
    b.string(first, GUID, "A");
    b.string(second, GUID, "B");
    b.words(second, FLAGS, &[flag.offset]);
    b.string(flag, FLAG_NAME, "NO_NUMBER");
    let read = plots(&b.bytes()).unwrap();
    assert_eq!(
        read.iter().map(|p| p.guid.as_deref()).collect::<Vec<_>>(),
        [Some("A"), Some("B")]
    );
    assert!(read[0].flags.is_empty());
    assert_eq!(read[1].flags.len(), 1);
    assert_eq!(read[1].flags[0].id, None);
    assert_eq!(read[1].flag(0).and_then(|f| f.name.as_deref()), Some("NO_NUMBER"));
}

/// A priority written as U32 reads as S32, while the byte reader at 0x004EBFC0 takes
/// just the low byte of a four-byte pausing field.
#[test]
fn a_number_is_read_by_its_slot_whatever_its_type() {
    let mut b = Gff4::new(*b"PLTS", *b"V1.0");
    let top = b.template(*b"PLTS", &[(PLOTS, 1, STRUCT_REFS)]);
    let plot = b.template(*b"PLOT", &[(PRIORITY, U32, 0), (ALLOW_PAUSING, S32, 0)]);
    let root = b.add(top);
    let p = b.add(plot);
    b.words(root, PLOTS, &[p.offset]);
    b.u32(p, PRIORITY, u32::MAX);
    b.u32(p, ALLOW_PAUSING, 0x0102);
    let read = plots(&b.bytes()).unwrap();
    assert_eq!((read[0].priority, read[0].allow_pausing), (Some(-1), Some(2)));
}

/// The reader shall refuse, with an error and no panic, bytes that are no GFF4, and read a GFF4 of another type as
/// the exe does (0x0075DB80); a file cut short anywhere shall be refused or read without panicking; and a plot list
/// that runs past the bytes shall give no plots.
#[test]
fn no_gff4_or_a_file_cut_short_is_refused_and_nothing_panics() {
    let good = one_plot();
    assert!(plots(b"GFF V3.2UTC ").is_err());
    let mut other = good.clone();
    other[12..16].copy_from_slice(b"CONV");
    assert_eq!(plots(&other).map(|p| p.len()), Ok(1));
    for cut in 0..good.len() {
        let _ = plots(&good[..cut]);
    }
    let mut b = Gff4::new(*b"PLTS", *b"V1.0");
    let top = b.template(*b"PLTS", &[(PLOTS, 1, STRUCT_REFS)]);
    b.template(*b"PLOT", &[(GUID, STRING, 0)]);
    let root = b.add(top);
    b.words(root, PLOTS, &[]);
    let mut bytes = b.bytes();
    // The list's count, the data's last word, made a million.
    let at = bytes.len() - 4;
    bytes[at..].copy_from_slice(&1_000_000u32.to_le_bytes());
    assert_eq!(plots(&bytes).map(|p| p.len()), Ok(0));
}
