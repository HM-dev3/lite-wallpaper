"""Build packaging/rust/LiteWallpaper.Cursors.pak from the 8 user-supplied cursor ZIPs.

Optimizes multi-resolution CUR/ANI frames to crisp single-64x64 entries (preserving exact
hotspots, timing, rates, and lossless PNG/BMP pixels), deduplicates identical animation
frames via ANI `seq ` chunks, and verifies every single entry with Win32 LoadImageW.

Binary format (LWCURPK1):
  Header:
    magic:  8 bytes = b"LWCURPK1"
    count:  u32 LE
  Index entries (repeated `count` times):
    pack_id_len: u8
    pack_id:     [u8; pack_id_len] (ASCII)
    role_id:     u32 LE (Windows OCR_* cursor ID)
    is_ani:      u8 (1 = .ani, 0 = .cur)
    offset:      u32 LE (absolute byte offset from start of file)
    length:      u32 LE (byte length)
  Payload: raw .ani / .cur bytes at each [offset .. offset + length]
"""

from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
import hashlib
import os
import pathlib
import re
import struct
import sys
import tempfile
import zipfile

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT_PAK = REPO_ROOT / "packaging" / "rust" / "LiteWallpaper.Cursors.pak"

DEFAULT_SOURCE_DIR = REPO_ROOT / "cursor-sources"

SOURCES: list[tuple[str, str]] = [
    ("azure_chrome", "Azure-Chrome-Aura-Cursor-Set.zip"),
    ("sakura_petal", "Sakura-Petal-Aurora-White.zip"),
    ("my_melody", "My-Melody-Ver-2-0-Cursor-Set.zip"),
    ("matrix", "Matrix-Cursor-Set.zip"),
    ("kagamine_rin", "Kagamine-Rin-Vocaloid-Cursor-Set.zip"),
    ("cartoon_cat", "Cartoon-Cat-Cute-Black-Cat-Animated-Cursor-Set.zip"),
    ("floating_pixel", "Floating-Pixel-Cursor-Set.zip"),
    ("oss_old_school", "O-S-S-Old-School-Style.zip"),
]

ROLE_IDS: dict[str, int] = {
    "Arrow": 32512,
    "IBeam": 32513,
    "Wait": 32514,
    "Crosshair": 32515,
    "UpArrow": 32516,
    "NWPen": 32631,
    "SizeNWSE": 32642,
    "SizeNESW": 32643,
    "SizeWE": 32644,
    "SizeNS": 32645,
    "SizeAll": 32646,
    "No": 32648,
    "Hand": 32649,
    "AppStarting": 32650,
    "Help": 32651,
    "Pin": 32671,
    "Person": 32672,
}

AF_ICON = 0x1
AF_SEQUENCE = 0x2
IMAGE_CURSOR = 2
LR_LOADFROMFILE = 0x0010

user32 = ctypes.windll.user32
user32.LoadImageW.argtypes = [
    wintypes.HINSTANCE,
    wintypes.LPCWSTR,
    wintypes.UINT,
    ctypes.c_int,
    ctypes.c_int,
    wintypes.UINT,
]
user32.LoadImageW.restype = wintypes.HANDLE
user32.DestroyCursor.argtypes = [wintypes.HANDLE]
user32.DestroyCursor.restype = wintypes.BOOL


def verify_cursor_bytes(data: bytes, suffix: str) -> bool:
    fd, path = tempfile.mkstemp(suffix=suffix)
    try:
        os.write(fd, data)
        os.close(fd)
        fd = -1
        h = user32.LoadImageW(None, path, IMAGE_CURSOR, 48, 48, LR_LOADFROMFILE)
        if not h:
            h = user32.LoadImageW(None, path, IMAGE_CURSOR, 0, 0, LR_LOADFROMFILE)
        if not h:
            return False
        user32.DestroyCursor(h)
        return True
    finally:
        if fd >= 0:
            os.close(fd)
        try:
            os.unlink(path)
        except OSError:
            pass


def riff_chunk(tag: bytes, body: bytes) -> bytes:
    pad = b"\x00" if (len(body) & 1) else b""
    return tag + struct.pack("<I", len(body)) + body + pad


def optimize_cur(cur: bytes) -> bytes:
    if len(cur) < 22:
        return cur
    reserved, rtype, count = struct.unpack_from("<HHH", cur, 0)
    if reserved != 0 or rtype != 2 or count == 0:
        return cur
    entries: list[tuple[int, int, int, int, bytes]] = []
    for i in range(count):
        off = 6 + i * 16
        if off + 16 > len(cur):
            return cur
        w = cur[off] or 256
        h = cur[off + 1] or 256
        hx, hy, isz, ioff = struct.unpack_from("<HHII", cur, off + 4)
        if ioff + isz > len(cur) or isz == 0:
            return cur
        entries.append((w, h, hx, hy, cur[ioff : ioff + isz]))
    # Pick crisp 64x64 entry first; else largest <= 64; else last entry (e.g., 50x50).
    chosen = next((e for e in entries if e[0] == 64 and e[1] == 64), None)
    if chosen is None:
        le64 = [e for e in entries if e[0] <= 64 and e[1] <= 64]
        chosen = max(le64, key=lambda e: e[0] * e[1]) if le64 else entries[-1]
    w, h, hx, hy, img = chosen
    hdr = struct.pack(
        "<HHHBBBBHHII",
        0,
        2,
        1,
        w % 256,
        h % 256,
        0,
        0,
        hx,
        hy,
        len(img),
        22,
    )
    return hdr + img


def optimize_ani(data: bytes) -> bytes:
    if len(data) < 12 or data[:4] != b"RIFF" or data[8:12] != b"ACON":
        return data
    pos = 12
    anih: bytes | None = None
    rate: bytes | None = None
    seq: bytes | None = None
    icons: list[bytes] = []
    while pos + 8 <= len(data):
        cid = data[pos : pos + 4]
        csz = struct.unpack_from("<I", data, pos + 4)[0]
        body = data[pos + 8 : pos + 8 + csz]
        if cid == b"anih":
            anih = body
        elif cid == b"rate":
            rate = body
        elif cid == b"seq ":
            seq = body
        elif cid == b"LIST" and len(body) >= 4 and body[:4] == b"fram":
            p2 = 4
            while p2 + 8 <= len(body):
                sub = body[p2 : p2 + 4]
                ssz = struct.unpack_from("<I", body, p2 + 4)[0]
                if sub == b"icon":
                    icons.append(optimize_cur(body[p2 + 8 : p2 + 8 + ssz]))
                p2 += 8 + ssz + (ssz & 1)
        pos += 8 + csz + (csz & 1)
    if anih is None or len(anih) < 36 or not icons:
        return data
    cb, c_frames, c_steps, cx, cy, c_bc, c_planes, i_disp_rate, bf_attr = struct.unpack_from(
        "<9I", anih, 0
    )
    # Deduplicate byte-identical icon frames losslessly via `seq ` chunk.
    dedup_icons: list[bytes] = []
    digest_to_idx: dict[bytes, int] = {}
    old_to_new: list[int] = []
    for ic in icons:
        dg = hashlib.sha256(ic).digest()
        if dg in digest_to_idx:
            old_to_new.append(digest_to_idx[dg])
        else:
            idx = len(dedup_icons)
            digest_to_idx[dg] = idx
            dedup_icons.append(ic)
            old_to_new.append(idx)

    orig_seq_indices: list[int] | None = None
    if seq is not None and len(seq) >= 4 and len(seq) % 4 == 0:
        orig_seq_indices = list(struct.unpack(f"<{len(seq) // 4}I", seq))
        if any(i >= len(old_to_new) for i in orig_seq_indices):
            orig_seq_indices = None

    use_dedup = len(dedup_icons) < len(icons)
    if use_dedup:
        final_icons = dedup_icons
        if orig_seq_indices is not None:
            final_seq = [old_to_new[i] for i in orig_seq_indices]
        else:
            final_seq = old_to_new
        final_steps = len(final_seq)
        final_attr = bf_attr | AF_ICON | AF_SEQUENCE
        seq_chunk = struct.pack(f"<{len(final_seq)}I", *final_seq)
    else:
        final_icons = icons
        final_steps = c_steps
        final_attr = bf_attr | AF_ICON
        seq_chunk = seq

    new_anih = struct.pack(
        "<9I",
        36,
        len(final_icons),
        final_steps,
        cx,
        cy,
        c_bc,
        c_planes,
        i_disp_rate,
        final_attr,
    )
    if len(anih) > 36:
        new_anih += anih[36:]

    fram_body = b"fram" + b"".join(riff_chunk(b"icon", ic) for ic in final_icons)
    inner = b"ACON" + riff_chunk(b"anih", new_anih)
    if rate is not None:
        inner += riff_chunk(b"rate", rate)
    if seq_chunk is not None:
        inner += riff_chunk(b"seq ", seq_chunk)
    inner += riff_chunk(b"LIST", fram_body)
    return b"RIFF" + struct.pack("<I", len(inner)) + inner


def parse_inf_roles(inf_text: str) -> dict[str, str]:
    roles: dict[str, str] = {}
    pat = re.compile(
        r'Control Panel\\Cursors"\s*,\s*"([^"]+)"\s*,\s*,\s*"([^"]+)"',
        re.IGNORECASE,
    )
    for line in inf_text.splitlines():
        m = pat.search(line)
        if not m:
            continue
        role_name = m.group(1).strip()
        raw_path = m.group(2).strip().strip('"')
        filename = raw_path.replace("/", "\\").rsplit("\\", 1)[-1].strip()
        if role_name in ROLE_IDS and filename:
            roles[role_name] = filename
    return roles


def main() -> int:
    parser = argparse.ArgumentParser(description="Build packaging/rust/LiteWallpaper.Cursors.pak")
    parser.add_argument(
        "--source-dir",
        type=pathlib.Path,
        default=pathlib.Path(os.environ.get("LITEWALL_CURSOR_SOURCE_DIR", DEFAULT_SOURCE_DIR)),
        help="Directory containing the 8 source cursor ZIP archives.",
    )
    args = parser.parse_args()
    source_dir: pathlib.Path = args.source_dir

    records: list[tuple[str, int, int, bytes]] = []
    for pack_id, filename in SOURCES:
        zip_path = source_dir / filename
        if not zip_path.is_file():
            print(f"ERROR: missing source zip: {zip_path}", file=sys.stderr)
            return 1
        pack_raw = 0
        pack_opt = 0
        pack_count = 0
        with zipfile.ZipFile(zip_path) as zf:
            names = {n.lower(): n for n in zf.namelist()}
            inf_key = next((n for n in zf.namelist() if n.lower().endswith(".inf")), None)
            if inf_key is None:
                print(f"ERROR: no install.inf in {zip_path}", file=sys.stderr)
                return 1
            inf_text = zf.read(inf_key).decode("utf-8", "replace")
            role_map = parse_inf_roles(inf_text)
            if "Arrow" not in role_map:
                print(f"ERROR: no Arrow role parsed in {pack_id}", file=sys.stderr)
                return 1
            for role_name, filename in sorted(role_map.items(), key=lambda kv: ROLE_IDS[kv[0]]):
                zip_entry = names.get(filename.lower())
                if zip_entry is None:
                    # Also handle nested folders in case ZIP has subdirectories.
                    base = filename.lower()
                    zip_entry = next(
                        (orig for low, orig in names.items() if low.endswith("/" + base)),
                        None,
                    )
                if zip_entry is None:
                    print(f"WARN: {pack_id} missing {filename} for {role_name}", file=sys.stderr)
                    continue
                raw = zf.read(zip_entry)
                is_ani = 1 if zip_entry.lower().endswith(".ani") or raw[:4] == b"RIFF" else 0
                suffix = ".ani" if is_ani else ".cur"
                opt = optimize_ani(raw) if is_ani else optimize_cur(raw)
                if not verify_cursor_bytes(opt, suffix):
                    print(
                        f"WARN: {pack_id}/{role_name} optimized failed LoadImageW; trying raw",
                        file=sys.stderr,
                    )
                    if not verify_cursor_bytes(raw, suffix):
                        print(
                            f"ERROR: {pack_id}/{role_name} raw ALSO failed LoadImageW!",
                            file=sys.stderr,
                        )
                        return 1
                    opt = raw
                pack_raw += len(raw)
                pack_opt += len(opt)
                pack_count += 1
                records.append((pack_id, ROLE_IDS[role_name], is_ani, opt))
        print(
            f"{pack_id:16s}: roles={pack_count:2d} raw={pack_raw/1e6:5.2f} MB -> opt={pack_opt/1e6:5.2f} MB"
        )

    # Build LWCURPK1 binary archive.
    header_size = 8 + 4
    index_size = sum(1 + len(pid.encode("ascii")) + 4 + 1 + 4 + 4 for pid, _, _, _ in records)
    data_offset = header_size + index_size
    index_buf = bytearray()
    payload_buf = bytearray()
    for pid, role_id, is_ani, blob in records:
        pid_b = pid.encode("ascii")
        cur_off = data_offset + len(payload_buf)
        index_buf += struct.pack("<B", len(pid_b)) + pid_b
        index_buf += struct.pack("<IBII", role_id, is_ani, cur_off, len(blob))
        payload_buf += blob

    OUT_PAK.parent.mkdir(parents=True, exist_ok=True)
    pak_bytes = b"LWCURPK1" + struct.pack("<I", len(records)) + bytes(index_buf) + bytes(payload_buf)
    OUT_PAK.write_bytes(pak_bytes)
    print(f"Wrote {OUT_PAK} ({len(pak_bytes):,} bytes, {len(pak_bytes)/1e6:.2f} MB, {len(records)} cursors)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
