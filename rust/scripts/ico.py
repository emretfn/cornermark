"""Packs PNGs into a Windows .ico (PNG-compressed entries, Windows Vista and later), as Pano does.
usage: python3 -I scripts/ico.py out.ico 16.png 24.png 32.png 48.png 256.png"""
import struct, sys

out, pngs = sys.argv[1], sys.argv[2:]
blobs = [open(p, "rb").read() for p in pngs]
head = struct.pack("<HHH", 0, 1, len(blobs))
offset = 6 + 16 * len(blobs)
entries = b""
for b in blobs:
    w, h = struct.unpack(">II", b[16:24])
    entries += struct.pack("<BBBBHHII", w % 256, h % 256, 0, 0, 1, 32, len(b), offset)
    offset += len(b)
open(out, "wb").write(head + entries + b"".join(blobs))
