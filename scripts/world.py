#!/usr/bin/env python3
"""Makes src/modules/radar/world.bin, the map that `radar` draws, from Natural Earth's files.

Natural Earth is in the public domain: https://www.naturalearthdata.com/about/terms-of-use/
Only needed to change the map. Get the files that LAYERS names from
https://github.com/nvkelso/natural-earth-vector/tree/master/geojson, and then:

    scripts/world.py FOLDER src/modules/radar/world.bin

The file has four layers of lines, and then the places. A layer is its number of lines, and a line is
its number of points and the steps between them. Every number is a varint, and steps are zigzagged.
"""

import json
import sys

# Parts of a degree that a step can be, and how far a line may be off, in degrees. One is about 110 km.
STEPS = 400
OFF = 0.006
LAYERS = [
    ("ne_10m_land", lambda about: True),
    ("ne_10m_lakes", lambda about: about["scalerank"] <= 6),
    ("ne_10m_admin_0_boundary_lines_land", lambda about: True),
    ("ne_10m_admin_1_states_provinces_lines", lambda about: about["SCALERANK"] <= 4),
]
PLACES = "ne_10m_populated_places_simple"


def simpler(line):
    """Leaves out the points that a straight line is close to (Douglas and Peucker)."""
    keep = {0, len(line) - 1}
    todo = [(0, len(line) - 1)]
    while todo:
        first, last = todo.pop()
        (ax, ay), (bx, by) = line[first], line[last]
        dx, dy = bx - ax, by - ay
        long = dx * dx + dy * dy
        worst, at = OFF * OFF, None
        for i in range(first + 1, last):
            x, y = line[i][0] - ax, line[i][1] - ay
            along = max(0, min(1, (x * dx + y * dy) / long)) if long else 0
            far = (x - along * dx) ** 2 + (y - along * dy) ** 2
            if far > worst:
                worst, at = far, i
        if at:
            keep.add(at)
            todo += [(first, at), (at, last)]
    return [line[i] for i in sorted(keep)]


def lines(shape):
    kind, parts = shape["type"], shape["coordinates"]
    if kind == "LineString":
        return [parts]
    if kind in ("MultiLineString", "Polygon"):
        return parts
    assert kind == "MultiPolygon", kind
    return [ring for polygon in parts for ring in polygon]


def varint(number):
    out = bytearray()
    while number > 127:
        out.append(number & 127 | 128)
        number >>= 7
    return bytes(out) + bytes([number])


def zigzag(number):
    return varint(number * 2 if number >= 0 else -number * 2 - 1)


def read(folder, name):
    with open(f"{folder}/{name}.json", encoding="utf-8") as file:
        return json.load(file)["features"]


def layer(features, wanted):
    written = []
    for feature in features:
        if not feature["geometry"] or not wanted(feature["properties"]):
            continue
        for line in lines(feature["geometry"]):
            points = [(round(p[0] * STEPS), round(p[1] * STEPS)) for p in simpler(line)]
            points = [p for i, p in enumerate(points) if i == 0 or p != points[i - 1]]
            if len(points) < 2 or points[0] == points[-1] and len(points) < 4:
                continue
            out, x, y = varint(len(points)), 0, 0
            for px, py in points:
                out += zigzag(px - x) + zigzag(py - y)
                x, y = px, py
            written.append(out)
    return varint(len(written)) + b"".join(written)


def main(folder, to):
    out = b""
    for name, wanted in LAYERS:
        data = layer(read(folder, name), wanted)
        print(f"{name}: {len(data)} bytes")
        out += data
    places = [feature["properties"] for feature in read(folder, PLACES)]
    places.sort(key=lambda place: (place["scalerank"], -place["pop_max"]))
    out += varint(len(places))
    for place in places:
        name = " ".join(place["name"].split()).encode()
        out += zigzag(round(place["longitude"] * STEPS)) + zigzag(round(place["latitude"] * STEPS))
        out += varint(len(name)) + name
    with open(to, "wb") as file:
        file.write(out)
    print(f"{to}: {len(out)} bytes")


if __name__ == "__main__":
    main(*sys.argv[1:])
