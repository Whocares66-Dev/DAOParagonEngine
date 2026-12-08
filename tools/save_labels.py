"""Writes crates/paragon-core/src/save/labels.rs: one constant a label of the save's struct templates.

    python tools/save_labels.py [DAOLIB_CHECKOUT]

The labels are those of DAOLib's generated/SaveTemplates.h (the 78 templates of a saved game, the same in every save),
at the commit native/daolib.rev pins; each named as DAOLib's dev/gff4_fields.csv names it, its "Savegame" prefix dropped
and the rest in upper snake case (SavegameObjectPickLock is OBJECT_PICK_LOCK). Both files are read from the DAOLib
checkout by `git show <pin>:<path>` (C:\\project\\DAOLib unless one is given). Run it again when the pin moves.
"""
import os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "crates", "paragon-core", "src", "save", "labels.rs")


def show(checkout, pin, path):
    return subprocess.run(["git", "-C", checkout, "show", f"{pin}:{path}"], check=True, capture_output=True,
                          encoding="utf-8").stdout


def snake(name):
    if name.startswith("Savegame") and len(name) > len("Savegame"):
        name = name[len("Savegame"):]
    name = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name)
    name = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
    return re.sub(r"[^A-Za-z0-9]+", "_", name).upper().strip("_")


def main():
    checkout = sys.argv[1] if len(sys.argv) > 1 else r"C:\project\DAOLib"
    pin = open(os.path.join(ROOT, "native", "daolib.rev"), encoding="utf-8").read().strip()
    templates = show(checkout, pin, "src/dao/core/generated/SaveTemplates.h")
    labels = sorted({int(m) for m in re.findall(r"\{(\d+),\s*\d+,\s*0x[0-9A-Fa-f]+,\s*\d+\}", templates)})
    names = {}
    for line in show(checkout, pin, "dev/gff4_fields.csv").splitlines():
        if line.startswith("#") or "," not in line:
            continue
        number, name = line.split(",", 1)
        if number.strip().isdigit():
            names[int(number)] = name.strip()
    consts, seen = [], {}
    for label in labels:
        name = names.get(label)
        # A label the list does not name keeps its number as its name.
        const = snake(name) if name else f"LABEL_{label}"
        name = name or "No name in dev/gff4_fields.csv"
        if const in seen:
            sys.exit(f"{const} names both {seen[const]} and {label}")
        seen[const] = label
        consts.append(f"/// {name}.\npub const {const}: u32 = {label};\n")
    body = (
        "//! The labels of the save's struct templates, one constant each, named as DAOLib's dev/gff4_fields.csv names\n"
        "//! them without their \"Savegame\" prefix: what a record's declaration names a saved field by.\n"
        f"//! Written by tools/save_labels.py from DAOLib {pin[:8]} ({len(labels)} labels); do not edit.\n\n"
        + "".join(consts)
    )
    tmp = OUT + ".tmp"
    with open(tmp, "w", encoding="utf-8", newline="\n") as f:
        f.write(body)
    os.replace(tmp, OUT)
    print(f"{len(labels)} labels -> {OUT}")


if __name__ == "__main__":
    main()
