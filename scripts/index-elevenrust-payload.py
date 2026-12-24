#!/usr/bin/env python3
"""Append the component index to a linked ElevenRust installer before signing it."""
import argparse
import hashlib
from pathlib import Path
import re
import struct

MAGIC = b"ELEVENRUSTINDEX1"
HEADER = b"elevenrust-payload 1\n"
INDEX_LIMIT = 16 * 1024
ENTRY_LIMIT = 64 * 1024 * 1024
INSTALLER_LIMIT = 128 * 1024 * 1024
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9 _-]*\.exe")
TAG = re.compile(r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)")


def payload_names(manifest: str) -> list[str]:
    names = []
    for raw in manifest.splitlines():
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        name, separator, source = line.partition("=")
        name = name.strip()
        if not separator or not source.strip() or not NAME.fullmatch(name):
            raise ValueError("invalid payload.txt line")
        names.append(name)
    if not names or len({n.lower() for n in names}) != len(names):
        raise ValueError("the payload list is empty or has duplicate names")
    return sorted(names)


def build_index(linked: bytes, version: str, payloads: dict[str, bytes]) -> bytes:
    if not TAG.fullmatch(version) or any(len(n) > 20 or int(n) >= 1 << 64 for n in version[1:].split(".")):
        raise ValueError("the release tag must be a canonical numeric version")
    if not payloads or len({n.lower() for n in payloads}) != len(payloads) or linked.endswith(MAGIC):
        raise ValueError("empty/duplicate payload list or installer is already indexed")
    rows = []
    for name, data in sorted(payloads.items()):
        if not NAME.fullmatch(name) or not 0 < len(data) <= ENTRY_LIMIT:
            raise ValueError("invalid payload name or empty payload")
        offset = linked.find(data)
        if offset < 64 or linked.find(data, offset + 1) >= 0:
            raise ValueError(f"payload must occur exactly once: {name}")
        rows.append((name, offset, len(data), hashlib.sha256(data).hexdigest()))
    stop = 0
    for name, offset, size, _ in sorted(rows, key=lambda row: row[1]):
        if offset < stop:
            raise ValueError(f"overlapping payload range: {name}")
        stop = offset + size
    table = HEADER + f"version {version}\n".encode("ascii")
    table += "".join(f"{name}\t{offset}\t{size}\t{sha}\n" for name, offset, size, sha in rows).encode("ascii")
    if len(table) > INDEX_LIMIT or len(linked) + len(table) + 4 + len(MAGIC) > INSTALLER_LIMIT:
        raise ValueError("indexed installer exceeds the release channel size limit")
    return table + struct.pack("<I", len(table)) + MAGIC


def is_x64_pe(data: bytes) -> bool:
    if len(data) < 64 or not data.startswith(b"MZ"):
        return False
    at = struct.unpack_from("<I", data, 60)[0]
    return data[at:at + 6] == b"PE\0\0\x64\x86"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("linked_exe", type=Path)
    parser.add_argument("payload_dir", type=Path)
    parser.add_argument("payload_txt", type=Path)
    parser.add_argument("tag")
    parser.add_argument("output", type=Path, help="a new file; never modified in place")
    args = parser.parse_args()
    if args.linked_exe.stat().st_size > INSTALLER_LIMIT:
        parser.error("linked installer exceeds the release channel size limit")
    linked = args.linked_exe.read_bytes()
    if not is_x64_pe(linked):
        parser.error("expected a linked x64 PE executable")
    names = payload_names(args.payload_txt.read_text(encoding="utf-8"))
    paths = {name: args.payload_dir / name for name in names}
    if any(not path.is_file() or path.stat().st_size > len(linked) for path in paths.values()):
        parser.error("expected a file for every payload, no larger than the installer")
    payloads = {name: path.read_bytes() for name, path in paths.items()}
    if any(not is_x64_pe(data) for data in payloads.values()):
        parser.error("expected x64 PE files in the payload")
    index = build_index(linked, args.tag, payloads)
    with args.output.open("xb") as file:
        file.write(linked)
        file.write(index)
    print(f"Indexed {len(names)} embedded components ({len(index)} bytes); sign {args.output.name} as the release asset.")


if __name__ == "__main__":
    main()
