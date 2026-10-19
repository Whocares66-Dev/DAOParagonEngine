"""Compiles crates/paragon-gui/as/bridge.as to crates/paragon-gui/src/bridge.bin: the ActionScript 2 actions that bridge.rs
puts at the head of every movie. FFDec's compiler does it (a JDK and FFDec's jar: FFDEC names the jar, else
C:/Modding/ffdec_26.3.0/ffdec.jar). Run after any change to bridge.as, and commit both files.

    python tools/bridge_as.py
"""
import os, shutil, struct, subprocess, sys, tempfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
source = os.path.join(root, "crates", "paragon-gui", "as", "bridge.as")
target = os.path.join(root, "crates", "paragon-gui", "src", "bridge.bin")
ffdec = os.environ.get("FFDEC", "C:/Modding/ffdec_26.3.0/ffdec.jar")


def tag(code, data):
    return struct.pack("<H", (code << 6) | 63) + struct.pack("<I", len(data)) + data


def minimal_swf():
    body = bytes([0x78, 0, 5, 0x5F, 0, 0, 0x0F, 0xA0, 0, 0, 0x0C, 1, 0])  # a frame rectangle, rate, one frame
    body += tag(12, b"\0") + tag(1, b"") + tag(0, b"")
    return b"FWS" + bytes([8]) + struct.pack("<I", len(body) + 8) + body


def first_do_action(swf):
    at = 8 + (5 + 4 * (swf[8] >> 3) + 7) // 8 + 4
    while at < len(swf):
        head = struct.unpack("<H", swf[at:at + 2])[0]
        code, length, hlen = head >> 6, head & 63, 2
        if length == 63:
            length, hlen = struct.unpack("<I", swf[at + 2:at + 6])[0], 6
        if code == 12:
            return swf[at + hlen:at + hlen + length]
        at += hlen + length
    raise SystemExit("no DoAction in the output")


work = tempfile.mkdtemp(prefix="bridge_as_")
try:
    base = os.path.join(work, "base.swf")
    with open(base, "wb") as f:
        f.write(minimal_swf())
    scripts = os.path.join(work, "scripts", "frame_1")
    os.makedirs(scripts)
    shutil.copy(source, os.path.join(scripts, "DoAction.as"))
    out = os.path.join(work, "out.swf")
    done = subprocess.run(["java", "-jar", ffdec, "-cli", "-importScript", base, out, os.path.join(work, "scripts")],
                          capture_output=True, text=True)
    sys.stdout.write(done.stdout + done.stderr)
    with open(out, "rb") as f:
        swf = f.read()
    if swf[:3] == b"CWS":
        import zlib
        swf = swf[:3].replace(b"C", b"F") + swf[3:8] + zlib.decompress(swf[8:])
    actions = first_do_action(swf)
    if len(actions) < 100:
        raise SystemExit("the compiled script is too short: " + str(len(actions)) + " bytes")
    with open(target + ".tmp", "wb") as f:
        f.write(actions)
    os.replace(target + ".tmp", target)
    print("wrote", target, len(actions), "bytes")
finally:
    shutil.rmtree(work, ignore_errors=True)
