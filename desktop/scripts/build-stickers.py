#!/usr/bin/env python3
"""Builds assets/stickers/openmoji.tsv from an unpacked OpenMoji npm package.

    curl -L -o om.tgz https://registry.npmjs.org/openmoji/-/openmoji-17.0.0.tgz
    tar xzf om.tgz
    python3 scripts/build-stickers.py package assets/stickers/openmoji.tsv

One sticker per line: code, name, group, SVG (on one line). Skin-tone
variants, flags, people and brand logos are left out.
"""
import json, os, re, sys

pkg, out = sys.argv[1], sys.argv[2]
data = json.load(open(os.path.join(pkg, "data", "openmoji.json")))
HANDS = {"hand-fingers-open", "hand-fingers-partial", "hand-single-finger",
         "hand-fingers-closed", "hands", "body-parts"}
GROUPS = {
    "smileys-emotion": "Smileys", "people-body": "Hands", "animals-nature": "Nature",
    "food-drink": "Food", "travel-places": "Travel", "activities": "Activities",
    "objects": "Objects", "symbols": "Symbols", "extras-openmoji": "Extras",
    "extras-unicode": "Extras",
}
SKIP_SUB = {"brand", "flags", "regional-indicator", "subdivision-flag", "country-flag"}
rows = []
for e in data:
    g, sub = e["group"], e["subgroups"]
    if e.get("skintone") or g not in GROUPS or sub in SKIP_SUB:
        continue
    if g == "people-body" and sub not in HANDS:
        continue
    path = os.path.join(pkg, "color", "svg", e["hexcode"] + ".svg")
    if not os.path.exists(path):
        continue
    svg = open(path, encoding="utf-8").read()
    svg = re.sub(r"<!--.*?-->", "", svg, flags=re.S)
    svg = re.sub(r"\s+", " ", svg).replace("> <", "><").strip()
    name = e["annotation"].replace("\t", " ")
    rows.append(f"{e['hexcode']}\t{name}\t{GROUPS[g]}\t{svg}")
with open(out, "w", encoding="utf-8") as f:
    f.write("\n".join(rows) + "\n")
print(len(rows), "stickers")
