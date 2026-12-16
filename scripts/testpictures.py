# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow==13.0.0"]
# ///
"""Writes the pictures the decoders' tests read into crates/funcore/assets/pictures, each with the gray it stands for as raw bytes beside it, and the lead image of a fixture article."""

import io
import math
import struct
import zlib
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates" / "funcore" / "assets" / "pictures"
LEAD = ROOT / "fixtures" / "library" / "aeon" / "2026-12-14-the-patience-of-rivers.jpg"
LEAD_SIZE = (1600, 900)
JPEG_SIZE = (72, 52)
PNG_SIZE = (9, 7)
# The seven passes of an interlaced PNG: first column, first row, columns apart, rows apart.
PASSES = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]


def scene() -> Image.Image:
    """Ramps, a dark box, a light box and a diagonal: edges and flats for every block."""
    width, height = JPEG_SIZE
    image = Image.new("RGB", JPEG_SIZE)
    for y in range(height):
        for x in range(width):
            red, green, blue = x * 255 // (width - 1), y * 255 // (height - 1), (x + y) * 255 // (width + height - 2)
            if 8 <= x < 28 and 6 <= y < 22:
                red, green, blue = 20, 30, 40
            if 40 <= x < 66 and 28 <= y < 46:
                red, green, blue = 240, 230, 90
            if abs(x - y) < 2:
                red, green, blue = 255 - red, 255 - green, 255 - blue
            image.putpixel((x, y), (red, green, blue))
    return image


def landscape() -> Image.Image:
    """A sky that lightens to the horizon, a sun, two ranges of hills and a river: ramps for the dither, edges for the scaler."""
    width, height = LEAD_SIZE
    image = Image.new("RGB", LEAD_SIZE)
    draw = ImageDraw.Draw(image)
    horizon = height * 5 // 9
    for y in range(horizon):
        shade = 70 + 170 * y // horizon
        draw.line([(0, y), (width, y)], fill=(shade, shade, min(255, shade + 15)))
    draw.ellipse([width * 2 // 3, height // 8, width * 2 // 3 + height // 5, height // 8 + height // 5], fill=(255, 250, 235))
    for base, swing, period, shade in ((horizon - 40, 90, 520, 120), (horizon + 30, 60, 330, 75)):
        ridge = [(x, base - swing * (1 + math.sin(x / period * math.tau)) / 2) for x in range(0, width + 20, 20)]
        draw.polygon([(0, height), *ridge, (width, height)], fill=(shade, shade + 8, shade))
    for y in range(horizon + 60, height):
        shade = 40 + 60 * (y - horizon - 60) // (height - horizon - 60)
        draw.line([(0, y), (width, y)], fill=(shade, shade + 10, shade))
    left = [(width * 0.55 + 180 * math.sin(y / 70) - (y - horizon) * 0.5, y) for y in range(horizon + 60, height, 6)]
    right = [(x + 40 + (y - horizon) * 0.9, y) for x, y in left]
    draw.polygon(left + right[::-1], fill=(215, 225, 235))
    return image


def jpeg(name: str, image: Image.Image, **options) -> None:
    held = io.BytesIO()
    image.save(held, "JPEG", quality=90, **options)
    (OUT / f"{name}.jpg").write_bytes(held.getvalue())
    decoded = Image.open(io.BytesIO(held.getvalue()))
    decoded.draft("L", decoded.size)
    (OUT / f"{name}.gray").write_bytes(decoded.convert("L").tobytes())


def webp(name: str, image: Image.Image, **options) -> None:
    held = io.BytesIO()
    image.save(held, "WEBP", **options)
    (OUT / f"{name}.webp").write_bytes(held.getvalue())
    (OUT / f"{name}.gray").write_bytes(Image.open(io.BytesIO(held.getvalue())).convert("L").tobytes())


def luma(red: int, green: int, blue: int) -> int:
    return (77 * red + 150 * green + 29 * blue) >> 8


def on_white(gray: int, opacity: int) -> int:
    return (gray * opacity + 255 * (255 - opacity) + 127) // 255


def paeth(left: int, above: int, corner: int) -> int:
    guess = left + above - corner
    to_left, to_above, to_corner = abs(guess - left), abs(guess - above), abs(guess - corner)
    if to_left <= to_above and to_left <= to_corner:
        return left
    return above if to_above <= to_corner else corner


def filtered(rows: list[bytes], step: int) -> bytes:
    """Each row behind its filter byte, the five filters in turn."""
    out, above = bytearray(), bytes(len(rows[0])) if rows else b""
    for number, row in enumerate(rows):
        kind = number % 5
        out.append(kind)
        for at, byte in enumerate(row):
            left = row[at - step] if at >= step else 0
            corner = above[at - step] if at >= step else 0
            foretold = [0, left, above[at], (left + above[at]) // 2, paeth(left, above[at], corner)][kind]
            out.append((byte - foretold) & 0xFF)
        above = row
    return bytes(out)


def packed(samples: list[int], depth: int) -> bytes:
    """A row's samples as bytes: the first in the highest bits, 16 bits high byte first."""
    if depth == 16:
        return b"".join(struct.pack(">H", sample * 257) for sample in samples)
    bits = "".join(format(sample, f"0{depth}b") for sample in samples)
    bits += "0" * (-len(bits) % 8)
    return bytes(int(bits[at : at + 8], 2) for at in range(0, len(bits), 8))


def png(name: str, kind: int, depth: int, pixel, grays, interlaced: bool = False, extra: list[tuple[bytes, bytes]] = ()) -> None:
    """`pixel(x, y)` gives a pixel's samples, `grays(samples)` the gray they stand for."""
    width, height = PNG_SIZE
    count = len(pixel(0, 0))
    data = b""
    for left, top, across, down in PASSES if interlaced else [(0, 0, 1, 1)]:
        rows = [
            packed([sample for x in range(left, width, across) for sample in pixel(x, y)], depth)
            for y in range(top, height, down)
        ]
        if rows and rows[0]:
            data += filtered(rows, max(1, count * depth // 8))
    chunks = [(b"IHDR", struct.pack(">IIBBBBB", width, height, depth, kind, 0, 0, int(interlaced))), *extra]
    chunks += [(b"IDAT", zlib.compress(data, 9)), (b"IEND", b"")]
    file = b"\x89PNG\r\n\x1a\n"
    for tag, body in chunks:
        file += struct.pack(">I", len(body)) + tag + body + struct.pack(">I", zlib.crc32(tag + body))
    (OUT / f"{name}.png").write_bytes(file)
    (OUT / f"{name}.gray").write_bytes(bytes(grays(pixel(x, y)) for y in range(height) for x in range(width)))


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    image = scene()
    jpeg("baseline_420", image, subsampling="4:2:0")
    jpeg("baseline_444", image, subsampling="4:4:4")
    jpeg("baseline_restarts", image, subsampling="4:2:0", restart_marker_blocks=3)
    jpeg("progressive_420", image, subsampling="4:2:0", progressive=True)
    jpeg("progressive_restarts", image, subsampling="4:2:2", progressive=True, restart_marker_rows=1)
    jpeg("progressive_gray", image.convert("L"), progressive=True)
    # In gray the light alone makes the picture, so that the decoder's is the same to the pixel.
    gray = image.convert("L").convert("RGB")
    webp("lossy_fine", gray, quality=90)
    webp("lossy_coarse", gray, quality=10)
    clear = gray.copy()
    clear.putalpha(Image.linear_gradient("L").resize(JPEG_SIZE).point(lambda level: max(level, 1)))
    webp("lossy_clear", clear, quality=60, exact=True)
    landscape().save(LEAD, "JPEG", quality=80, progressive=True)

    colour = lambda x, y: ((x * 31) % 256, (y * 41 + x) % 256, (x * y * 7) % 256)
    opacity = lambda x, y: (x * 37 + y * 11) % 256
    palette = [((n * 53) % 256, (n * 97) % 256, (n * 151) % 256) for n in range(16)]
    clear = [(n * 17) % 256 for n in range(12)]
    entry = lambda x, y: (x + 3 * y) % 16
    png("colour", 2, 8, colour, lambda samples: luma(*samples))
    png("colour_clear_16", 6, 16, lambda x, y: (*colour(x, y), opacity(x, y)), lambda s: on_white(luma(*s[:3]), s[3]), True)
    png("gray_clear", 4, 8, lambda x, y: ((x * 29 + y) % 256, opacity(x, y)), lambda s: on_white(s[0], s[1]))
    png("gray_2", 0, 2, lambda x, y: ((x + y) % 4,), lambda s: s[0] * 85, True)
    png(
        "palette_4",
        3,
        4,
        lambda x, y: (entry(x, y),),
        lambda s: on_white(luma(*palette[s[0]]), clear[s[0]] if s[0] < len(clear) else 255),
        extra=[(b"PLTE", bytes(part for rgb in palette for part in rgb)), (b"tRNS", bytes(clear))],
    )


if __name__ == "__main__":
    main()
