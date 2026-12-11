#!/usr/bin/env python3
import argparse
import json
import re
import sys

ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
ISO_BY_ADMIN3 = {"CYN": "CY", "SOL": "XS"}
NAME_BY_CODE = {"CY": "Cyprus", "XS": "Somaliland", "XK": "Kosovo"}
POLE_LATITUDE = 89.9


def zigzag(value):
    return value * 2 if value >= 0 else -value * 2 - 1


def varint(value):
    digits = []
    number = zigzag(value)
    while True:
        chunk = number & 31
        number >>= 5
        if number:
            digits.append(ALPHABET[chunk | 32])
        else:
            digits.append(ALPHABET[chunk])
            break
    return "".join(digits)


def wrap_degrees(delta):
    while delta > 180:
        delta -= 360
    while delta <= -180:
        delta += 360
    return delta


def code_of(properties):
    for key in ("ISO_A2", "ISO_A2_EH"):
        value = properties.get(key) or ""
        if re.fullmatch(r"[A-Z]{2}", value):
            return value
    return ISO_BY_ADMIN3[properties["ADM0_A3"]]


def unwrapped(ring):
    points = [(float(lon), float(lat)) for lon, lat in ring if abs(float(lat)) < POLE_LATITUDE]
    if len(points) > 1 and points[0] == points[-1]:
        points.pop()
    out = []
    lon_previous = None
    for lon, lat in points:
        if lon_previous is None:
            lon_value = lon
        else:
            lon_value = lon_previous + wrap_degrees(lon - lon_previous)
        out.append((lon_value, lat))
        lon_previous = lon_value
    return out


def encode_ring(ring, hole, unit):
    quantised = [(round(lon / unit), round(lat / unit)) for lon, lat in ring]
    digits = [varint(1 if hole else 0), varint(len(quantised))]
    previous_x = previous_y = 0
    for x, y in quantised:
        digits.append(varint(x - previous_x))
        digits.append(varint(y - previous_y))
        previous_x, previous_y = x, y
    return "".join(digits), len(quantised)


def country_records(document, unit):
    records = {}
    for feature in document["features"]:
        properties = feature["properties"]
        code = code_of(properties)
        name = NAME_BY_CODE.get(code) or properties.get("NAME_LONG") or properties["NAME"]
        geometry = feature["geometry"]
        polygons = [geometry["coordinates"]] if geometry["type"] == "Polygon" else geometry["coordinates"]
        record = records.setdefault(code, {"name": name, "rings": []})
        for polygon in polygons:
            for index, ring in enumerate(polygon):
                record["rings"].append((index > 0, unwrapped(ring)))
    return records


def main():
    parser = argparse.ArgumentParser(
        description="Writes tsx/geo-data.ts from Natural Earth 1:110m admin-0 countries (public domain)."
    )
    parser.add_argument("geojson", help="ne_110m_admin_0_countries.geojson")
    parser.add_argument("--unit", type=float, default=0.1, help="quantisation in degrees (default 0.1)")
    arguments = parser.parse_args()
    with open(arguments.geojson, encoding="utf-8") as handle:
        document = json.load(handle)
    records = country_records(document, arguments.unit)
    lines = []
    points = 0
    for code in sorted(records):
        record = records[code]
        body = [varint(len(record["rings"]))]
        for hole, ring in record["rings"]:
            encoded, count = encode_ring(ring, hole, arguments.unit)
            body.append(encoded)
            points += count
        lines.append('  "%s|%s|%s",' % (code, record["name"], "".join(body)))
    text = [
        "export const GEO_DATA_UNIT_DEGREES = %s;" % repr(arguments.unit),
        "",
        "export const GEO_COUNTRY_DATA: readonly string[] = [",
    ] + lines + ["];", ""]
    sys.stdout.write("\n".join(text))
    sys.stderr.write("countries %d, rings %d, points %d\n" % (
        len(records), sum(len(record["rings"]) for record in records.values()), points))


if __name__ == "__main__":
    main()
