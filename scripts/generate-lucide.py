#!/usr/bin/env python3
"""Regenerate the uic icon catalog from the pinned lucide-static npm archive."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import tarfile
import xml.etree.ElementTree as ET

from fontTools.svgLib.path import parse_path
from fontTools.svgLib.path.shapes import PathBuilder

VERSION = "1.89.0"
SHA256 = "48d3567cd108d28ce6ac71d088d68e5e9aa672eb46443d66c62d736db620b606"
PACKAGE = Path(__file__).resolve().parents[1] / "pkgs/uic"
NS = "{http://www.w3.org/2000/svg}"
# Preserve the original public enum discriminants.
LEGACY = """
Search Check X Plus Minus ChevronRight ChevronDown ChevronUp ChevronLeft
ArrowRight ArrowLeft Sun Moon Settings Home Folder File Code Terminal Copy
Trash Bell Info AlertTriangle AlertCircle CheckCircle Sparkles Palette
Sliders Layers Globe Cpu Download ExternalLink Refresh Command
""".split()
ATTRIBUTES = {
    "path": {"d"},
    "circle": {"cx", "cy", "r", "fill"},
    "ellipse": {"cx", "cy", "rx", "ry"},
    "line": {"x1", "y1", "x2", "y2"},
    "polyline": {"points"},
    "rect": {"x", "y", "width", "height", "rx", "ry"},
}
PRECISION = 1024
CIRCLE = -32768
MAX_ERROR = 0.045


def midpoint(a, b):
    return ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)


def distance_to_segment(point, start, end):
    dx, dy = end[0] - start[0], end[1] - start[1]
    px, py = point[0] - start[0], point[1] - start[1]
    length_squared = dx * dx + dy * dy
    if length_squared == 0:
        return math.hypot(px, py)
    t = max(0, min(1, (px * dx + py * dy) / length_squared))
    return math.hypot(px - t * dx, py - t * dy)


class StrokePen:
    """Flatten each curve by de Casteljau subdivision in viewBox coordinates."""

    def __init__(self):
        self.strokes = []
        self.start = self.current = (0, 0)

    def moveTo(self, point):
        self.start = self.current = point

    def lineTo(self, point):
        self.strokes.append((*self.current, *point))
        self.current = point

    def closePath(self):
        if self.current != self.start:
            self.lineTo(self.start)

    def endPath(self):
        pass

    def curveTo(self, a, b, end):
        self.flatten((self.current, a, b, end))

    def qCurveTo(self, a, end):
        self.flatten((self.current, a, end))

    def flatten(self, points):
        if all(distance_to_segment(p, points[0], points[-1]) <= MAX_ERROR
               for p in points[1:-1]):
            self.lineTo(points[-1])
            return
        left, right = [points[0]], [points[-1]]
        while len(points) > 1:
            points = [midpoint(a, b) for a, b in zip(points, points[1:])]
            left.append(points[0])
            right.append(points[-1])
        self.flatten(left)
        self.flatten(right[::-1])


def convert(root):
    expected = {"viewBox": "0 0 24 24", "width": "24", "height": "24",
                "fill": "none", "stroke": "currentColor", "stroke-width": "2",
                "stroke-linecap": "round", "stroke-linejoin": "round"}
    if root.tag != NS + "svg" or {k: v for k, v in root.attrib.items() if k != "class"} != expected:
        raise ValueError(f"Unexpected SVG root: {root.attrib}")

    pen = StrokePen()
    paths, filled_paths = [], []
    for shape in root:
        kind = shape.tag.removeprefix(NS)
        attrs = shape.attrib
        if kind not in ATTRIBUTES or attrs.keys() - ATTRIBUTES[kind] or len(shape):
            raise ValueError(f"Unsupported SVG shape: {shape.tag} {attrs}")
        filled = "fill" in attrs
        if filled and attrs["fill"] != "currentColor":
            raise ValueError(f"Unsupported fill: {attrs}")

        if kind == "rect":
            # Resolve SVG's radius defaults and clamp to half the side length.
            rx = float(attrs.get("rx", attrs.get("ry", "0")))
            ry = float(attrs.get("ry", attrs.get("rx", "0")))
            rx = min(rx, float(attrs["width"]) / 2)
            ry = min(ry, float(attrs["height"]) / 2)
            if rx == 0 or ry == 0:
                rx = ry = 0
            shape = ET.Element(shape.tag, attrs | {"rx": str(rx), "ry": str(ry)})

        builder = PathBuilder()
        builder.add_path_from_element(shape)
        path, = builder.paths
        path = path.strip()
        if kind in {"circle", "ellipse"}:
            path += "z"
        # A relative moveto in a standalone SVG element starts at the origin.
        web_path = "M0 0 " + path if path.startswith("m") else path
        (filled_paths if filled else paths).append(web_path)

        if kind == "circle":
            x, y, radius = (float(attrs[key]) for key in ("cx", "cy", "r"))
            pen.strokes.append((x, y, -radius if filled else radius, None))
        else:
            parse_path(path, pen)

    if not pen.strokes:
        raise ValueError("Empty icon")
    packed = bytearray()
    for stroke in pen.strokes:
        coords = [round(coord * PRECISION) if coord is not None else CIRCLE for coord in stroke]
        if any(value == CIRCLE and source is not None for source, value in zip(stroke, coords)):
            raise ValueError(f"Coordinate collides with circle marker: {stroke}")
        packed.extend(struct.pack("<hhhh", *coords))
    return bytes(packed), " ".join(paths), " ".join(filled_paths)


def variant(name):
    name = re.sub(r"(?<=\d)-(?=\d)", "_", name)
    return "".join(part[0].upper() + part[1:] for part in name.split("-"))


def generate(archive):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise ValueError(f"Expected the official lucide-static {VERSION} archive")

    identifiers, icons, geometry, binary = {}, {}, [], bytearray()
    with tarfile.open(archive, "r:gz") as source:
        members = sorted(m for m in source.getnames()
                         if re.fullmatch(r"package/icons/[^/]+\.svg", m))
        for member in members:
            name = Path(member).stem
            identifier = variant(name)
            if not re.fullmatch(r"[A-Z][A-Za-z0-9_]*", identifier) or identifier in identifiers:
                raise ValueError(f"Invalid or duplicate Vex identifier: {identifier}")
            shape = convert(ET.fromstring(source.extractfile(member).read()))
            if shape not in icons:
                strokes, path, filled_path = shape
                icons[shape] = len(geometry)
                geometry.append((len(binary), len(strokes) // 8, path, filled_path))
                binary.extend(strokes)
            identifiers[identifier] = icons[shape]
        canonical = json.load(source.extractfile("package/icon-nodes.json"))
        if any(variant(name) not in identifiers for name in canonical):
            raise ValueError("Missing canonical icon SVG")
        license_text = source.extractfile("package/LICENSE").read()

    identifiers["Refresh"] = identifiers["RefreshCw"]
    order = LEGACY + [name for name in identifiers if name not in LEGACY]
    enum = "pub enum LucideIcon {\n" + "".join(f"    {name},\n" for name in order) + "}"
    icon_module = PACKAGE / "src/icons.vx"
    module, replaced = re.subn(r"pub enum LucideIcon \{[^}]*\}", enum, icon_module.read_text())
    if replaced != 1:
        raise ValueError("Expected one LucideIcon enum")

    lines = [
        f"// Generated by scripts/generate-lucide.py from lucide-static {VERSION}.",
        "// See LICENSE-LUCIDE for the upstream license.",
        "/// Geometry behind the Lucide icon catalog.",
        "module uic.lucide_data;",
        "",
        "/// One icon's byte offset and stroke count in lucide_strokes.bin, plus SVG path data.",
        "pub struct Geometry {",
        "    pub usize offset;",
        "    pub usize count;",
        "    pub string path;",
        "    pub string filled_path;",
        "}",
        "",
        f"Geometry[{len(geometry)}] icons = [",
    ]
    for offset, count, path, filled_path in geometry:
        fields = f"offset: {offset}, count: {count}, path: {json.dumps(path)}"
        if filled_path:
            fields += f", filled_path: {json.dumps(filled_path)}"
        lines.append(f"    Geometry {{ {fields} }},")
    lines += ["];", "", f"u16[{len(order)}] indices = ["]
    for i in range(0, len(order), 16):
        entries = ", ".join(str(identifiers[name]) for name in order[i:i + 16])
        lines.append(f"    {entries},")
    lines += [
        "];",
        "",
        "/// Look up the geometry shared by a canonical icon and its aliases.",
        "pub Geometry geometry(usize index) { return icons[indices[index] as usize]; }",
        "",
    ]

    icon_module.write_text(module)
    (PACKAGE / "src/lucide_data.vx").write_text("\n".join(lines))
    (PACKAGE / "src/lucide_strokes.bin").write_bytes(binary)
    (PACKAGE / "src/LICENSE-LUCIDE").write_bytes(license_text)
    print(f"Generated {len(canonical)} canonical icons and {len(order) - len(canonical)} aliases.")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path, help=f"lucide-static-{VERSION}.tgz from npm")
    generate(cli.parse_args().archive)
