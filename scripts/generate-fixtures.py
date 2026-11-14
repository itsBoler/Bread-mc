#!/usr/bin/env python3
"""Generate BREAD's synthetic test-fixture textures (16×16 tiles).

Deterministic output — regenerate and diff to verify. These are our own
fixtures, freely usable, shipped in the APK's assets/ and used by the golden
rendering regression tests.

Run with any Python 3 + Pillow:
    android-testing-venv/bin/python scripts/generate-fixtures.py
"""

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
    OUT.mkdir(parents=True, exist_ok=True)
    path = OUT / name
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


def main():
    save(face_top(), "face_top.png")
    save(face_side(), "face_side.png")
    save(face_bottom(), "face_bottom.png")
    save(missing(), "missing_texture.png")


if __name__ == "__main__":
    main()
