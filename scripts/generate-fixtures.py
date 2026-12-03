#!/usr/bin/env python3
"""Generate BREAD's synthetic test-fixture textures (16×16 tiles).

Deterministic output — regenerate and diff to verify. These are our own
fixtures, freely usable, shipped in the APK's assets/ and used by the golden
rendering regression tests.

Run with any Python 3 + Pillow:
    android-testing-venv/bin/python scripts/generate-fixtures.py
"""

import json
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "tests" / "reference" / "assets" / "fixtures"

# Every tile is 16x16. The white/red/blue corner dot marks the texture's
# top-left as seen by the sampler (v=0), so orientation bugs are visible.
def base(fill):
    return Image.new("RGBA", (16, 16), fill)


def dot(img, xy, color, size=3):
    for dy in range(size):
        for dx in range(size):
            x, y = xy[0] + dx, xy[1] + dy
            if 0 <= x < 16 and 0 <= y < 16:
                img.putpixel((x, y), color)


def save(img, name):
    path = OUT / name
    path.parent.mkdir(parents=True, exist_ok=True)
    img.save(path)
    print(f"wrote {path}")


def face_top():
    img = base((34, 120, 58, 255))          # deep grass green
    # diagonal stripe so UVs/orientation are unambiguous
    for i in range(16):
        for d in (-2, -1, 0, 1):
            y = i + d
            if 0 <= y < 16:
                img.putpixel((i, y), (52, 166, 74, 255))
    dot(img, (0, 0), (255, 255, 255, 255), 4)   # white: THIS is v=0 corner
    dot(img, (12, 12), (20, 80, 34, 255), 4)    # dark bottom-right
    return img


def face_side():
    img = base((96, 66, 38, 255))           # dirt brown
    for y in range(16):
        if (y // 4) % 2 == 0:
            for x in range(16):
                p = img.getpixel((x, y))
                img.putpixel((x, y), (p[0] + 14, p[1] + 10, p[2] + 6, 255))
    dot(img, (0, 0), (255, 64, 64, 255), 4)     # red: THIS is v=0 corner
    dot(img, (12, 12), (64, 44, 24, 255), 4)    # dark bottom-right
    return img


def face_bottom():
    img = base((58, 58, 60, 255))           # stone gray
    for y in range(16):
        for x in range(16):
            if (x * 7 + y * 13) % 11 == 0:
                img.putpixel((x, y), (74, 74, 78, 255))
    dot(img, (0, 0), (64, 160, 255, 255), 4)    # blue: THIS is v=0 corner
    dot(img, (12, 12), (38, 38, 40, 255), 4)    # dark bottom-right
    return img


def missing():
    img = base((0, 0, 0, 255))
    for y in range(16):
        for x in range(16):
            if ((x // 4) + (y // 4)) % 2 == 0:
                img.putpixel((x, y), (200, 0, 200, 255))   # magenta checker
    return img


def face_grass_tint():
    """Grayscale grass-like mask: Bedrock tints grass textures by biome colour."""
    img = base((146, 146, 146, 255))
    for i in range(16):
        for d in (-1, 0, 1):
            y = i + d
            if 0 <= y < 16:
                v = 120 + i * 3
                img.putpixel((i, y), (v, v, v, 255))
    dot(img, (0, 0), (255, 255, 255, 255), 3)
    return img


def face_leaves_tint():
    """Grayscale foliage-like mask (tinted by the biome's foliage colour)."""
    img = base((118, 118, 118, 255))
    for y in range(16):
        for x in range(16):
            if (x * 3 + y * 5) % 7 < 3:
                v = 96 + ((x * 7 + y * 13) % 40)
                img.putpixel((x, y), (v, v, v, 255))
    return img


def face_top_mers():
    """Authored MER map: R=metalness, G=emissive, B=roughness, A=subsurface.

    Base: matte dielectric (metal 0, rough 200). A 2x2 polished-metal patch
    (metal 255, rough 40) and one emissive texel (G=255) make every channel
    observable in tests.
    """
    img = Image.new("RGBA", (16, 16), (0, 0, 200, 0))
    for y in range(2):
        for x in range(2):
            img.putpixel((x, y), (255, 0, 40, 0))
    img.putpixel((8, 8), (0, 255, 200, 0))
    return img


def face_top_normal():
    """Flat tangent-space normal (0.5, 0.5, 1.0) in 8-bit channels."""
    return Image.new("RGBA", (16, 16), (128, 128, 255, 255))


def _checker(base, alt, size=16, step=4):
    img = Image.new("RGBA", (size, size), base)
    for y in range(size):
        for x in range(size):
            if ((x // step) + (y // step)) % 2 == 0:
                img.putpixel((x, y), alt)
    return img


def pbr_foliage():
    """Grayscale foliage mask with a PBR texture set (tint × material)."""
    return face_leaves_tint()


def pbr_metal():
    return _checker((150, 150, 155, 255), (120, 120, 128, 255))


def pbr_rough():
    return _checker((196, 164, 118, 255), (176, 142, 96, 255))


def pbr_emissive():
    img = Image.new("RGBA", (16, 16), (40, 70, 40, 255))
    for y in range(16):
        for x in range(16):
            if (x * 5 + y * 3) % 11 < 4:
                img.putpixel((x, y), (70, 120, 70, 255))
    return img


def pbr_normal_albedo():
    return _checker((170, 170, 175, 255), (140, 140, 148, 255), step=2)


def pbr_metal_mers():
    return Image.new("RGBA", (16, 16), (230, 0, 60, 0))


def pbr_rough_mers():
    return Image.new("RGBA", (16, 16), (0, 0, 240, 0))


def pbr_emissive_mers():
    return Image.new("RGBA", (16, 16), (0, 255, 220, 0))


def pbr_normal_mers():
    return Image.new("RGBA", (16, 16), (0, 0, 200, 0))


def pbr_normal_map():
    """Deterministic bumpy tangent-space normal map (OpenGL +Y convention)."""
    img = Image.new("RGBA", (16, 16), (128, 128, 255, 255))
    for y in range(16):
        for x in range(16):
            nx = ((x % 4) - 1.5) / 3.5
            ny = ((y % 4) - 1.5) / 3.5
            nz = max(0.05, (1.0 - nx * nx - ny * ny) ** 0.5)
            img.putpixel(
                (x, y),
                (
                    int(round(128 + nx * 127)),
                    int(round(128 + ny * 127)),
                    int(round(nz * 255)),
                    255,
                ),
            )
    return img


def face_anim():
    """BREAD-authored 4-frame vertical animation strip (16x64)."""
    img = Image.new("RGBA", (16, 64), (0, 0, 0, 0))
    colors = [(220, 60, 40, 255), (240, 150, 40, 255), (80, 200, 80, 255), (60, 120, 240, 255)]
    for frame, color in enumerate(colors):
        for y in range(16):
            for x in range(16):
                # A moving diagonal band makes frames visually distinct.
                if (x + y + frame * 4) % 8 < 4:
                    img.putpixel((x, frame * 16 + y), color)
                else:
                    img.putpixel((x, frame * 16 + y), (30, 30, 30, 255))
    return img


def solid_strip(colors, size=16, band=False):
    """Vertical animation strip; each frame a solid colour (optionally banded)."""
    img = Image.new("RGBA", (size, size * len(colors)), (0, 0, 0, 0))
    for frame, color in enumerate(colors):
        for y in range(size):
            for x in range(size):
                if band and (x + y + frame * 3) % 8 < 4:
                    img.putpixel((x, frame * size + y), color)
                elif not band:
                    img.putpixel((x, frame * size + y), color)
                else:
                    img.putpixel((x, frame * size + y), (24, 24, 24, 255))
    return img


def fine_checker_strip(colors, size=32):
    """1px checker frames: makes replicate's pixel-size change observable."""
    img = Image.new("RGBA", (size, size * len(colors)), (0, 0, 0, 0))
    for frame, (even, odd) in enumerate(colors):
        for y in range(size):
            for x in range(size):
                img.putpixel(
                    (x, frame * size + y),
                    even if (x + y) % 2 == 0 else odd,
                )
    return img


def s7_animated_strip(frames=32, size=32):
    """BREAD-authored vanilla-shaped 32x1024 fluid-style animation strip."""
    palette = [
        (220, 40, 30), (240, 120, 30), (245, 210, 40), (80, 210, 70),
        (40, 200, 190), (40, 120, 240), (110, 60, 220), (220, 60, 180),
    ]
    img = Image.new("RGBA", (size, size * frames), (0, 0, 0, 255))
    for frame in range(frames):
        base = palette[frame % len(palette)]
        bar = (frame * 2) % size
        for y in range(size):
            for x in range(size):
                color = base
                if bar <= x < bar + 6:
                    color = (245, 245, 235)
                elif (x // 4 + y // 4) % 2 == 0:
                    color = (max(0, base[0] - 45), max(0, base[1] - 45), max(0, base[2] - 45))
                img.putpixel((x, frame * size + y), (*color, 255))
    return img


def face_anim_b():
    """BREAD-authored 3-frame strip with different timing from face_anim."""
    return solid_strip(
        [(190, 40, 210, 255), (40, 190, 210, 255), (210, 190, 40, 255)],
        band=True,
    )


def blend_anim():
    """Four distinct frames used to observe cross-fade blending."""
    return solid_strip(
        [
            (230, 40, 40, 255),
            (230, 160, 40, 255),
            (40, 200, 90, 255),
            (60, 110, 240, 255),
        ],
        band=True,
    )


def rep_anim():
    """Two 32x32 checker frames used to observe replicate pixelation."""
    return fine_checker_strip(
        [((230, 230, 230, 255), (20, 20, 20, 255)),
         ((20, 220, 210, 255), (10, 20, 80, 255))],
        size=32,
    )


def write_s7_fixtures():
    """Derive the isolated S7 scene assets from the normal fixture atlas.

    Only the S7 scene selects this atlas; normal gameplay keeps the static
    face_top tile, so existing goldens are untouched. `face_top` becomes a
    32-frame 32x1024 synthetic fluid-style strip (BREAD-authored, not Mojang
    data) and the flipbook blends adjacent frames.
    """
    base = json.loads((OUT / "atlas.json").read_text())
    s7 = {
        "resource_pack_name": "bread-s7-fixtures",
        "texture_name": "atlas.s7",
        "padding": base["padding"],
        "num_mip_levels": base["num_mip_levels"],
        "texture_data": dict(base["texture_data"]),
    }
    s7["texture_data"]["face_top"] = {"textures": "s7_anim"}
    s7_dir = OUT / "s7"
    s7_dir.mkdir(parents=True, exist_ok=True)
    (s7_dir / "atlas.json").write_text(json.dumps(s7, indent=4) + "\n")
    flipbook = [
        {
            "flipbook_texture": "textures/blocks/s7_anim",
            "atlas_tile": "face_top",
            "ticks_per_frame": 8,
            "blend_frames": True,
        }
    ]
    (s7_dir / "flipbook_textures.json").write_text(
        json.dumps(flipbook, indent=4) + "\n"
    )
    print(f"wrote {s7_dir / 'atlas.json'}")
    print(f"wrote {s7_dir / 'flipbook_textures.json'}")


def colormap_grass():
    """BREAD-authored 16x16 colour map (dry -> lush green ramp).

    Real Bedrock colour maps are 256x256 biome-parameter grids; the fixture
    uses a small authored chromatic ramp so the tinting path is exercised
    (and visually distinguishable from untinted masks) without shipping
    Mojang assets.
    """
    img = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
    for y in range(16):
        for x in range(16):
            r = min(255, 150 + x * 4)
            g = min(255, 168 + x * 5)
            b = min(255, 72 + x * 3)
            img.putpixel((x, y), (r, g, b, 255))
    return img


def main():
    save(face_top(), "face_top.png")
    save(face_side(), "face_side.png")
    save(face_bottom(), "face_bottom.png")
    save(missing(), "missing_texture.png")
    save(face_grass_tint(), "face_grass_tint.png")
    save(face_leaves_tint(), "face_leaves_tint.png")
    save(face_anim(), "face_anim.png")
    save(face_anim_b(), "face_anim_b.png")
    save(blend_anim(), "blend_anim.png")
    save(rep_anim(), "rep_anim.png")
    save(s7_animated_strip(frames=8, size=16), "s7_anim.png")
    save(face_top(), "pbr/face_top.png")
    save(face_top_mers(), "pbr/face_top_mers.png")
    save(face_top_normal(), "pbr/face_top_normal.png")
    save(pbr_metal(), "pbr_metal.png")
    save(pbr_rough(), "pbr_rough.png")
    save(pbr_emissive(), "pbr_emissive.png")
    save(pbr_normal_albedo(), "pbr_normal.png")
    save(pbr_foliage(), "pbr_foliage.png")
    # Texture sets live in `pbr/`; their colour layers resolve next to them.
    save(pbr_metal(), "pbr/pbr_metal.png")
    save(pbr_rough(), "pbr/pbr_rough.png")
    save(pbr_emissive(), "pbr/pbr_emissive.png")
    save(pbr_normal_albedo(), "pbr/pbr_normal.png")
    save(pbr_foliage(), "pbr/pbr_foliage.png")
    save(pbr_metal_mers(), "pbr/pbr_metal_mers.png")
    save(pbr_rough_mers(), "pbr/pbr_rough_mers.png")
    save(pbr_emissive_mers(), "pbr/pbr_emissive_mers.png")
    save(pbr_normal_mers(), "pbr/pbr_normal_mers.png")
    save(pbr_normal_map(), "pbr/pbr_normal_normal.png")
    save(colormap_grass(), "colormap/grass.png")
    write_s7_fixtures()


if __name__ == "__main__":
    main()
