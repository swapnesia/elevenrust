#!/usr/bin/env python3
"""Rebuild bundled 4K JPEGs, previews and layer-tone maps from the original SVG artwork."""
from io import BytesIO
from pathlib import Path
import re
import xml.etree.ElementTree as ET

from PIL import Image
from resvg_py import svg_to_bytes

ROOT = Path(__file__).resolve().parents[1] / "assets" / "elevenrust-wallpapers"
LEVELS = dict(zip("night shade deep body accent light glint".split(), [0, 34, 72, 118, 166, 213, 255], strict=True))
SVG = "http://www.w3.org/2000/svg"
ET.register_namespace("", SVG)
HEX = re.compile(r"#[0-9a-fA-F]{6}")


def render(xml: str) -> Image.Image:
    png = svg_to_bytes(svg_string=xml, width=3840, height=2160)
    with Image.open(BytesIO(png)) as image:
        if image.size != (3840, 2160) or image.convert("RGBA").getchannel("A").getextrema() != (255, 255):
            raise ValueError("bundled wallpapers must render to a fully opaque 3840 × 2160 image")
        return image.convert("RGB")


def artwork(id: str) -> tuple[str, Image.Image, Image.Image]:
    authored = (ROOT / f"{id}.svg").read_text(encoding="utf-8")
    tree = ET.fromstring(authored)
    tags = {"svg", "title", "desc", "defs", "g", "linearGradient", "radialGradient", "stop", "path", "rect", "ellipse", "circle", "polygon", "polyline", "line"}
    if any(item.tag not in {f"{{{SVG}}}{tag}" for tag in tags} for item in tree.iter()):
        raise ValueError(f"{id}: unexpected element in the local SVG")
    for item in tree.iter():
        for key,value in item.attrib.items():
            if "href" in key.lower() or key.lower().startswith("on") or re.search(r"url\((?!#)", value):
                raise ValueError(f"{id}: only local gradients and paths are allowed")
    name = tree.findtext(f"{{{SVG}}}title", "").strip()
    if not name or "\t" in name or "\n" in name:
        raise ValueError(f"{id}: a single-line title is required")
    full = render(authored)
    paints = 0
    for item in tree.iter():
        role = item.attrib.pop("data-tone", None)
        if role is None:
            continue
        keys = [key for key in ("stop-color", "fill", "stroke") if HEX.fullmatch(item.get(key, ""))]
        if role not in LEVELS or len(keys) != 1:
            raise ValueError(f"{id}: every tone declaration must reference one literal paint")
        item.set(keys[0], "#" + f"{LEVELS[role]:02x}" * 3)
        paints += 1
    if paints < 8:
        raise ValueError(f"{id}: incomplete tone map")
    mask = render(ET.tostring(tree, encoding="unicode")).convert("L")
    return name, full, mask


def main() -> None:
    titles = []
    for value in range(1, 7):
        id = f"{value:02}"
        name, full, mask = artwork(id)
        thumb = full.resize((320, 180), Image.Resampling.LANCZOS)
        small = mask.resize((320, 180), Image.Resampling.LANCZOS)
        (ROOT / "tones" / "thumbs").mkdir(parents=True, exist_ok=True)
        full.save(ROOT / f"{id}.jpg", quality=92, subsampling=0, optimize=True)
        thumb.save(ROOT / "thumbs" / f"{id}.jpg", quality=89, optimize=True)
        mask.save(ROOT / "tones" / f"{id}.png", optimize=True)
        small.save(ROOT / "tones" / "thumbs" / f"{id}.png", optimize=True)
        titles.append(f"{id}\t{name}\tLayers")
    if len(set(titles)) != 6:
        raise ValueError("expected six distinct named wallpapers")
    (ROOT / "manifest.tsv").write_text("\n".join(titles) + "\n", encoding="utf-8", newline="\n")
    print("Rendered six fully opaque original and theme-ready wallpapers and their previews.")


if __name__ == "__main__":
    main()
