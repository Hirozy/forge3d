"""Build a disposable Forge3D gallery. Prints its new root."""

import argparse
from functools import lru_cache
from math import ceil, cos, hypot, sin, tau
from pathlib import Path
import shutil
from struct import pack
from tempfile import mkdtemp
from uuid import NAMESPACE_URL, uuid5
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo
from zlib import compress, crc32

# Radius and height pairs along each print's outer profile (millimeters).
SHAPES = [
    ("Spiral Vase", "螺旋花瓶", "家居 Home", [(18, 0), (26, 15), (23, 30), (13, 50), (16, 64)]),
    ("Drive Gear", "传动齿轮", "零件 Parts", [(32, 0), (32, 12)]),
    ("Pleated Shade", "折纸灯罩", "灯具 Lighting", [(36, 0), (30, 25), (13, 39), (13, 48)]),
    ("Hex Planter", "六角花盆", "家居 Home", [(22, 0), (32, 29), (32, 39)]),
    ("Desk Cup", "桌面笔筒", "收纳 Storage", [(20, 0), (23, 4), (23, 56)]),
    ("Ripple Bowl", "波纹碗", "收纳 Storage", [(16, 0), (19, 6), (33, 20), (35, 28)]),
]
COLORS = ["E08759", "8698DE", "65B7A3", "627FA1", "DA8DA5", "E5AB4F"]
SIZE = 320


@lru_cache(None)
def mesh(kind):
    """Make the project mesh and a shaded, indexed preview from the same triangles."""
    profile = SHAPES[kind][3]
    sides = [72, 56, 36, 6, 48, 64][kind]
    vertices, triangles = [], []
    # Return down the inner wall. Leave a through-hole in the gear.
    if kind == 1:
        profile = profile + [(10, 12), (10, 0)]
    else:
        profile = profile + [(r - 3, max(3, z)) for r, z in reversed(profile)]
    for r, z in profile:
        for i in range(sides):
            a = i * tau / sides
            ridge = [
                sin(12 * a) * 2,
                5 * (i % 4 < 2 and r > 10),
                3 * (i % 2),
                0,
                1.5 * (i % 2),
                2 * sin(8 * a),
            ][kind]
            a += 0.28 + (z / 55 if kind == 0 else 0)
            vertices.append(((r + ridge) * cos(a), (r + ridge) * sin(a), z))
    for j in range(0, len(vertices) if kind == 1 else len(vertices) - sides, sides):
        for i in range(sides):
            a, b = j + i, j + (i + 1) % sides
            c, d = (a + sides) % len(vertices), (b + sides) % len(vertices)
            triangles.extend([(a, b, c), (c, b, d)])
    if kind != 1:
        for start, z in [(0, 0), (len(vertices) - sides, 3)]:
            center = len(vertices)
            vertices.append((0, 0, z))
            for i in range(sides):
                a, b = start + i, start + (i + 1) % sides
                triangles.append((center, a, b) if z else (center, b, a))
    points = "".join(f'<vertex x="{x:.3f}" y="{y:.3f}" z="{z}"/>' for x, y, z in vertices)
    faces = "".join(f'<triangle v1="{i}" v2="{j}" v3="{k}"/>' for i, j, k in triangles)
    xml = f"<vertices>{points}</vertices><triangles>{faces}</triangles>"
    return xml, render(vertices, triangles)


def render(vertices, triangles):
    # Orthographic projection, back-face culling and a simple directional light.
    pixels = bytearray(SIZE * (SIZE + 1))  # include the PNG filter byte on each row
    proj = [(x, -0.5 * y - 0.866 * z, -0.866 * y + 0.5 * z) for x, y, z in vertices]
    xs, ys, _ = zip(*proj)
    scale = SIZE * 0.82 / max(max(xs) - min(xs), max(ys) - min(ys))
    mid = (max(ys) + min(ys)) / 2

    def screen(i):
        x, y, _ = proj[i]
        return ((y - mid) * scale + SIZE / 2, x * scale + SIZE / 2)

    for i, j, k in sorted(triangles, key=lambda tri: sum(proj[t][2] for t in tri)):
        a, b, c = vertices[i], vertices[j], vertices[k]
        u, v, w = [p - q for p, q in zip(b, a)]
        x, y, z = [p - q for p, q in zip(c, a)]
        nx, ny, nz = v * z - w * y, w * x - u * z, u * y - v * x
        if 0.5 * nz <= 0.866 * ny:
            continue
        light = (-0.54 * nx - 0.5 * ny + 0.66 * nz) / hypot(nx, ny, nz)
        tone = bytes([round(141 + 87 * light + 0.3 * a[2])])
        (y0, x0), (y1, x1), (y2, x2) = sorted(map(screen, (i, j, k)))
        for row in range(ceil(y0), ceil(y2)):
            x = x0 + (row - y0) * (x2 - x0) / (y2 - y0)
            edge = (
                x0 + (row - y0) * (x1 - x0) / (y1 - y0)
                if row < y1
                else x1 + (row - y1) * (x2 - x1) / (y2 - y1)
            )
            left, right = sorted((ceil(x), ceil(edge)))
            offset = row * (SIZE + 1) + 1
            pixels[offset + left : offset + right] = tone * (right - left)
    return compress(pixels)


@lru_cache(None)
def thumbnail(kind, color):
    def chunk(tag, body):
        return pack(">I", len(body)) + tag + body + pack(">I", crc32(tag + body))

    palette = bytes(
        min(255, value * tone // 194) for tone in range(256) for value in bytes.fromhex(color)
    )
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", pack(">IIBBBBB", SIZE, SIZE, 8, 3, 0, 0, 0))
        + chunk(b"PLTE", palette)
        + chunk(b"tRNS", b"\x00")
        + chunk(b"IDAT", mesh(kind)[1])
        + chunk(b"IEND", b"")
    )


def project(path, name, kind, preview, *, album=False):
    types = """<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
<Default Extension="png" ContentType="image/png"/></Types>"""
    relation = '<Relationship Target="/3D/3dmodel.model" Id="m" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>'
    model = f"""<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="millimeter">
<metadata name="Title">{name}</metadata><metadata name="Designer">Studio K</metadata>
<resources><object id="1" type="model"><mesh>{mesh(kind)[0]}</mesh></object></resources>
<build><item objectid="1"/></build></model>"""
    with ZipFile(path, "x") as archive:

        def add(key, data):
            archive.writestr(ZipInfo(key), data, compress_type=ZIP_DEFLATED)

        if preview:
            add("Metadata/thumbnail.png", preview)
            if album:
                add("Auxiliaries/.thumbnails/thumbnail_middle.png", preview)
                add("Auxiliaries/Model Pictures/01.png", thumbnail(kind, COLORS[1]))
                add("Auxiliaries/Model Pictures/02.png", thumbnail(kind, COLORS[4]))
                add("Metadata/plate_2.png", thumbnail(kind, COLORS[3]))
            relation += '<Relationship Target="/Metadata/thumbnail.png" Id="t" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>'
        add("[Content_Types].xml", types)
        add(
            "_rels/.rels",
            f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relation}</Relationships>',
        )
        add("3D/3dmodel.model", model)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--count", type=int, default=200)
    parser.add_argument("--video", type=Path, help="optional local H.264 MP4 for single and multi-video previews")
    args = parser.parse_args()
    if not 1 <= args.count <= 999:
        parser.error("--count must be between 1 and 999")
    if args.video and (
        not args.video.is_file() or args.video.is_symlink() or args.video.suffix.lower() != ".mp4"
    ):
        parser.error("--video must be a regular local MP4 file")

    root = Path(mkdtemp(prefix="forge3d-gpui-")).resolve()
    for n in range(1, args.count + 1):
        series, kind = divmod(n - 1, len(SHAPES))
        title, zh, category, _ = SHAPES[kind]
        name = f"{title} · {zh}" + (f" {series+1:02}" if series else "")
        model = root / name
        (model / "originals").mkdir(parents=True)
        original = f"originals/{title}.3mf"
        preview = thumbnail(kind, COLORS[(kind + series) % len(COLORS)]) if n % 23 else None
        project(model / original, name, kind, preview, album=n == 1)
        metadata = f"""schema_version: 1
id: "{uuid5(NAMESPACE_URL, f'forge3d:fixture/{n}')}"
name: {name}
category: {category}
favorite: {str(n % 4 == 1).lower()}
tags: [PLA, 样件]
notes: Test print · 首次试印
"""
        if n % 3 == 1 or (n == args.count and n != 3):
            (model / "working").mkdir()
            shutil.copyfile(model / original, model / "working/Variant.3mf")
            metadata += f"""preferred: working/Variant.3mf
files:
  - path: working/Variant.3mf
    forked_from: {original}
    notes: 试印版本，检查外壁和底层。
"""
        if preview and n % 5 == 1:
            (model / "assets").mkdir()
            (model / "assets/Detail.png").write_bytes(
                thumbnail(kind, COLORS[(kind + series + 2) % len(COLORS)])
            )
            if n != 1:
                metadata += "cover: assets/Detail.png\n"
        if n == 1 and args.video:
            shutil.copyfile(args.video, model / "assets/Print.mp4")
        # Keep multi-page testing bounded even if given a large external clip.
        if n == 2 and args.video and args.video.stat().st_size <= 8 * 1024 * 1024:
            (model / "assets").mkdir()
            for take in range(1, 8):
                shutil.copyfile(args.video, model / f"assets/Print-{take:02}.mp4")
            (model / "assets/Unsupported.mp4").write_bytes(b"invalid video fixture")
        if n == 3:
            assets = model / "assets"
            assets.mkdir()
            for i, color in enumerate([*COLORS, "9562C5"], start=1):
                (assets / f"Detail-{i:02}.png").write_bytes(thumbnail(kind, color))
            (assets / "Unsupported.png").write_bytes(b"invalid image fixture")
        (model / "model.yaml").write_text(metadata, encoding="utf-8")
    print(root)


if __name__ == "__main__":
    main()
