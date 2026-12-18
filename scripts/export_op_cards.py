#!/usr/bin/env python3
"""Exports private card facts, one JSON file per set, from a card catalogue JSON (read only).

The script is public; the catalogue it reads and the files it writes are private and never committed.

  input : a catalogue file with `cards` (per card: `versions`, `printing_ids`) and `printings` (per printing: product id,
          version hash); any catalogue with this shape will do
  output: <private>/cards/<SET>.json, a list of {card_id, name, card_type, colors, traits, cost, life, power, counter,
          effect_text, trigger_text, attribute} plus `text_version_sha256` and, when a card has several printed versions,
          `version_pick` (which rule chose it) and `other_versions` (how many were not chosen).

Version rule when a card has several printed text versions (the catalogue does not know release dates or errata): take the
version carried by the printing from the highest product id (a later product is taken as a later printing), ties broken by
the number of printings carrying it. This is a heuristic and is written into the file, never silent.

Usage: scripts/export_op_cards.py --catalogue FILE --private DIR
"""
import argparse, json, os, re
from collections import defaultdict

FIELDS = ["card_id", "name", "card_type", "colors", "traits", "cost", "life", "power", "counter", "effect_text", "trigger_text", "attribute"]


def set_of(card_id):
    return card_id.split("-")[0]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--catalogue", required=True)
    ap.add_argument("--private", required=True)
    a = ap.parse_args()
    with open(a.catalogue) as f:
        cat = json.load(f)
    printing = {p["printing_id"]: p for p in cat["printings"]}
    sets = defaultdict(list)
    picked_by_rule = 0
    for cid, card in sorted(cat["cards"].items()):
        versions = card["versions"]
        entry = None
        if len(versions) == 1:
            v = versions[0]
            extra = {}
        else:
            score = {}
            for pid in card["printing_ids"]:
                p = printing[pid]
                s = score.setdefault(p["version_sha256"], [0, 0])
                s[0] = max(s[0], int(p["product_id"]))
                s[1] += 1
            best = max(versions, key=lambda x: tuple(score.get(x["text_version_sha256"], [0, 0])))
            v = best
            extra = {"version_pick": "highest-product-id", "other_versions": len(versions) - 1}
            picked_by_rule += 1
        row = {"card_id": cid}
        block = card.get("block") or v.get("block") or v.get("block_icon")
        if block is not None:
            row["block"] = str(block)
        for k in FIELDS[1:]:
            row[k] = v.get(k)
        row["text_version_sha256"] = v["text_version_sha256"]
        row.update(extra)
        sets[set_of(cid)].append(row)
    os.makedirs(os.path.join(a.private, "cards"), exist_ok=True)
    total = 0
    for s, rows in sorted(sets.items()):
        path = os.path.join(a.private, "cards", f"{s}.json")
        with open(path, "w") as f:
            json.dump(rows, f, indent=1, ensure_ascii=False)
            f.write("\n")
        total += len(rows)
    print(f"wrote {total} cards in {len(sets)} sets; {picked_by_rule} cards had several versions")


if __name__ == "__main__":
    main()
