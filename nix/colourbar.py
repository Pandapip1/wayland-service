import colorsys
from itertools import groupby

from PIL import Image


ORDER = (60.0, 180.0, 120.0, 300.0, 0.0, 240.0)
MIN_BAR_WIDTH = 3
MIN_TOTAL_WIDTH = 48
MAX_GAP = 4


def colour(red, green, blue):
    hue, saturation, value = colorsys.rgb_to_hsv(red / 255, green / 255, blue / 255)
    if saturation < 0.4 or value < 0.25:
        return None
    hue *= 360.0
    nearest = min(ORDER, key=lambda expected: min(abs(hue - expected), 360.0 - abs(hue - expected)))
    return nearest if min(abs(hue - nearest), 360.0 - abs(hue - nearest)) <= 25.0 else None


def colourbar_visible(path):
    image = Image.open(path).convert("RGB")
    for row in range(image.height):
        values = tuple(colour(*image.getpixel((column, row))) for column in range(image.width))
        runs = []
        offset = 0
        for value, group in groupby(values):
            length = len(tuple(group))
            if value is not None and length >= MIN_BAR_WIDTH:
                runs.append((value, offset, offset + length))
            offset += length
        for first in range(len(runs) - len(ORDER) + 1):
            sequence = runs[first : first + len(ORDER)]
            if (
                tuple(value for value, _, _ in sequence) == ORDER
                and all(right[1] - left[2] <= MAX_GAP for left, right in zip(sequence, sequence[1:]))
                and sequence[-1][2] - sequence[0][1] >= MIN_TOTAL_WIDTH
            ):
                print(f"colour bars in {path.name}: row {row}, x {sequence[0][1]} to {sequence[-1][2]}")
                return True
    print(f"colour bars in {path.name}: no matching row")
    return False
