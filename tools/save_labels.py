"""Writes crates/paragon-formats/src/save/labels/*.rs: one constant per label of the save's struct templates.

    python tools/save_labels.py [DAOLIB_CHECKOUT [REV]]

The label IDs are those of the 78 `.das` save struct templates in
`crates/paragon-formats/src/save/write/templates.rs` (`SAVE_FIELDS`, originally from DAOLib's
`generated/SaveTemplates.h`); each is named as DAOLib's `dev/gff4_fields.csv` names it, its
"Savegame" prefix dropped and the rest in upper snake case (`SavegameObjectPickLock` ->
`OBJECT_PICK_LOCK`). `dev/gff4_fields.csv` is read from the DAOLib checkout by `git show
<rev>:dev/gff4_fields.csv` (`C:\\project\\DAOLib` at `HEAD` unless given).

The generated constants are partitioned by field-ID range into four submodules under
`crates/paragon-formats/src/save/labels/`; `labels.rs` and `labels/meta.rs` (the `.das.met` `SVMT`
metadata labels) are left untouched.
"""
import os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TEMPLATES = os.path.join(ROOT, "crates", "paragon-formats", "src", "save", "write", "templates.rs")
OUT_DIR = os.path.join(ROOT, "crates", "paragon-formats", "src", "save", "labels")

PARTITIONS = [
    (
        "area_and_objects.rs",
        16299,
        "Core object, item, campaign, area, placeable, trigger, store, and party save labels (IDs 1..=16299).",
    ),
    (
        "character.rs",
        16499,
        "Character stats, abilities, quickbar, appearance, portrait, plot, addin, and creature save labels (IDs 16300..=16499).",
    ),
    (
        "journal_and_runtime.rs",
        16752,
        "World database, journal, ambient dialog, bodybag, AOE, effect, event, timer, waypoint, and command save labels (IDs 16500..=16752).",
    ),
    (
        "worldmap_and_story.rs",
        None,
        "Build version, worldmap, tactics, plot actions, sound, story-so-far, script var table, and campaign CIF save labels (IDs 16770..=17103).",
    ),
]


def show(checkout, rev, path):
    return subprocess.run(
        ["git", "-C", checkout, "show", f"{rev}:{path}"],
        check=True,
        capture_output=True,
        encoding="utf-8",
    ).stdout


def resolve_rev(checkout, rev):
    return subprocess.run(
        ["git", "-C", checkout, "rev-parse", "--short=8", rev],
        check=True,
        capture_output=True,
        encoding="utf-8",
    ).stdout.strip()


def snake(name):
    if name.startswith("Savegame") and len(name) > len("Savegame"):
        name = name[len("Savegame"):]
    name = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name)
    name = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
    return re.sub(r"[^A-Za-z0-9]+", "_", name).upper().strip("_")


def template_labels():
    text = open(TEMPLATES, encoding="utf-8").read()
    save_section = text.split("const SAVE_FIELDS", 1)[1]
    return sorted({int(m) for m in re.findall(r"rf\((\d+),", save_section)})


def partition_for(label):
    for filename, upper, _ in PARTITIONS:
        if upper is None or label <= upper:
            return filename
    return PARTITIONS[-1][0]


def main():
    checkout = sys.argv[1] if len(sys.argv) > 1 else r"C:\project\DAOLib"
    rev_arg = sys.argv[2] if len(sys.argv) > 2 else "HEAD"
    short_rev = resolve_rev(checkout, rev_arg)
    labels = template_labels()
    names = {}
    for line in show(checkout, rev_arg, "dev/gff4_fields.csv").splitlines():
        if line.startswith("#") or "," not in line:
            continue
        number, name = line.split(",", 1)
        if number.strip().isdigit():
            names[int(number)] = name.strip()

    buckets = {filename: [] for filename, _, _ in PARTITIONS}
    seen = {}
    for label in labels:
        name = names.get(label)
        # A label the list does not name keeps its number as its name.
        const = snake(name) if name else f"LABEL_{label}"
        name = name or "No name in dev/gff4_fields.csv"
        if const in seen:
            sys.exit(f"{const} names both {seen[const]} and {label}")
        seen[const] = label
        buckets[partition_for(label)].append(f"/// {name}.\npub const {const}: u32 = {label};\n")

    os.makedirs(OUT_DIR, exist_ok=True)
    for filename, _, summary in PARTITIONS:
        out_path = os.path.join(OUT_DIR, filename)
        body = (
            f"//! {summary}\n"
            f"//! Written by tools/save_labels.py from DAOLib {short_rev} ({len(buckets[filename])} labels); do not edit.\n\n"
            + "".join(buckets[filename])
        )
        tmp = out_path + ".tmp"
        with open(tmp, "w", encoding="utf-8", newline="\n") as f:
            f.write(body)
        os.replace(tmp, out_path)
    print(f"{len(labels)} labels -> {OUT_DIR}")


if __name__ == "__main__":
    main()
