#!/usr/bin/env python3
"""Build One Piece card releases on the release computer.

cards     Write the public card list into a tcggym-onepiece-cards checkout (its release.py signs).
pictures  Build the private, signed pictures package for the sign-in download.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MIN_ENGINE = "0.2.0"
CARD_ID = r"[A-Za-z0-9-]+"


def compact(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"), sort_keys=True)


def pretty(obj):
    return json.dumps(obj, indent=2, sort_keys=True, ensure_ascii=False) + "\n"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def block_for(blocks, number, printed):
    if number in blocks["overrides"]:
        return blocks["overrides"][number]
    if printed and printed != "-":
        return printed
    prefix, suffix = number.split("-")
    if prefix == "P":
        return next(b for lo, hi, b in blocks["promos"] if lo <= int(suffix) <= hi)
    return blocks["sets"][prefix]


def load_cards(rules_archive, facts_dir, pack, count, pin):
    """Return {number: card} from the private inputs, with the same checks as every earlier release."""
    if digest(rules_archive.read_bytes()) != pin["sha256"]:
        raise ValueError("Use the pinned game archive.")
    with tarfile.open(rules_archive) as tar:
        blocks = json.loads(tar.extractfile("ruleset/blocks.json").read())
    rows = [row for path in sorted(facts_dir.glob("*.json")) for row in json.loads(path.read_text())]
    facts = {c["card_id"]: c for c in rows}
    if len(rows) != len(facts) or len(facts) != count:
        raise ValueError("Unexpected card count or duplicate number.")
    coverage = json.loads((pack / "COVERAGE.json").read_text())
    cards = {}
    for path in sorted((pack / "cards").rglob("*.json")):
        card = json.loads(path.read_text())
        key = card["id"]
        if key not in facts and key != "DON":
            continue
        if not re.fullmatch(r"[A-Z0-9-]+", key) or key in cards:
            raise ValueError("Bad or duplicate card number")
        if key == "DON":
            card["block"] = "X"
        else:
            row, check = facts[key], coverage[key]
            if (card["name"] != row["name"] or not check["playable"] or
                    check["text_version_sha256"] != row["text_version_sha256"]):
                raise ValueError("Mismatched engine entry " + key)
            card["block"] = block_for(blocks, key, row.get("block"))
            # Officially revealed, not yet released: shown and legal only with beta rules (the Preview format).
            if row.get("status") == "preview":
                card["status"] = "preview"
            elif row.get("status") is not None:
                raise ValueError("Unknown card status " + key)
            card["text"] = "\n".join(s.strip() for s in (row["effect_text"], row["trigger_text"])
                                      if s.strip() not in ("", "-"))
        cards[key] = card
    if cards.keys() != set(facts) | {"DON"}:
        raise ValueError("Missing engine entries")
    return cards


def card_repo(path):
    repo = path.resolve()
    if repo == ROOT or not (repo / "release.py").is_file() or not (repo / ".git").exists():
        raise ValueError("Point --repo at a tcggym-onepiece-cards checkout.")
    return repo


def write_cards(repo, cards):
    """Replace the card files under cards/ and beta/cards/; other files there (such as a README) stay."""
    for folder in (repo / "cards", repo / "beta/cards"):
        for old in folder.rglob("*.json"):
            old.unlink()
        for empty in sorted((d for d in folder.rglob("*") if d.is_dir()), reverse=True):
            if not any(empty.iterdir()):
                empty.rmdir()
    for key, card in cards.items():
        folder = repo / ("beta/cards" if card.get("status") == "preview" else "cards") / key.split("-")[0]
        folder.mkdir(parents=True, exist_ok=True)
        (folder / f"{key}.json").write_text(pretty(card), encoding="utf-8")
    return sum(1 for key in cards if key != "DON")


def repo_numbers(repo):
    """Every card number in the public card list (released and preview), without DON."""
    found = {path.stem for folder in ("cards", "beta/cards") for path in (repo / folder).rglob("*.json")}
    found.discard("DON")
    if not found or not all(re.fullmatch(CARD_ID, key) for key in found):
        raise ValueError("The card checkout has no card list.")
    return found


def encode(path):
    from PIL import Image  # Only needed when encoding originals.
    buf = io.BytesIO()
    with Image.open(path) as src:
        image = src.convert("RGB")
        image.thumbnail((600, 850), Image.Resampling.LANCZOS)
        image.save(buf, "WEBP", quality=85, method=4)
    buf.seek(0)
    with Image.open(buf) as verified:
        verified.load()
        if verified.format != "WEBP" or verified.size != image.size:
            raise ValueError("Picture check failed for " + path.stem)
    return buf.getvalue()


def from_originals(folder, wanted, partial=False):
    """Encode one original per wanted number. `partial`: numbers without an original are left to an earlier package."""
    originals = {}
    for path in folder.iterdir():
        if path.stem in wanted and path.suffix.lower() in (".png", ".jpg", ".jpeg"):
            if path.stem in originals:
                raise ValueError("Duplicate image " + path.stem)
            originals[path.stem] = path
    if not partial and originals.keys() != wanted:
        raise ValueError("Missing pictures")
    keys = sorted(originals)
    with ThreadPoolExecutor(max_workers=2) as pool:
        return dict(zip(keys, pool.map(lambda key: encode(originals[key]), keys)))


def from_package(package, wanted):
    """Reuse the verified WebP bytes of an earlier package (old combined or new pictures format)."""
    with zipfile.ZipFile(package) as old:
        index_name = "pictures.json" if "pictures.json" in old.namelist() else "cards.json"
        index = old.read(index_name)
        hashes = json.loads(index)["images"]
        signed = package.parent / "signed.json"
        if signed.exists():
            payload = json.loads(json.loads(signed.read_text())["payload"])
            if (payload["sha256"] != digest(package.read_bytes()) or
                    digest(index) != payload.get("index_sha256", payload.get("catalog_sha256"))):
                raise ValueError("The old package does not match its signed release.")
        if not wanted <= hashes.keys():
            raise ValueError("Missing pictures")
        images = {}
        for key in sorted(wanted):
            data = old.read(f"images/{key}.webp")
            if digest(data) != hashes[key]:
                raise ValueError("Picture check failed for " + key)
            images[key] = data
        return images


def collect(wanted, images=None, package=None):
    """The pictures of every wanted number: new originals first, the rest reused from the earlier package."""
    found = from_originals(images, wanted, partial=package is not None) if images else {}
    if package:
        found.update(from_package(package, wanted - found.keys()))
    if found.keys() != wanted:
        raise ValueError("Missing pictures")
    return found


def build_pictures(images, version, output, sign):
    os.umask(0o077)
    output = output.resolve()
    if any((p / ".git").exists() for p in [output, *output.parents]):
        raise ValueError("Choose a new private folder outside Git.")
    output.mkdir(parents=True)
    archive = output / "onepiece.tcgcards"
    hashes = {key: digest(data) for key, data in images.items()}
    index = compact(dict(images=hashes)).encode()
    with zipfile.ZipFile(archive, "x") as bundle:
        for key in sorted(images):
            bundle.writestr(zipfile.ZipInfo(f"images/{key}.webp"), images[key])
        bundle.writestr(zipfile.ZipInfo("pictures.json"), index)
    data = archive.read_bytes()
    release = dict(id="onepiece-pictures", version=version, min_engine=MIN_ENGINE, count=len(images),
                   bytes=len(data), sha256=digest(data), index_sha256=digest(index))
    payload = output / "release.json"
    payload.write_text(compact(release))
    print(compact(release))
    if sign:
        subprocess.run(["tauri", "signer", "sign", "--app-version", version, payload], check=True)
        (output / "signed.json").write_text(compact(dict(payload=payload.read_text(),
            signature=(output / "release.json.sig").read_text().strip())))
    return release


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    cards = sub.add_parser("cards", help="Write the public card list into a tcggym-onepiece-cards checkout")
    for opt in ("rules", "facts", "pack", "repo"):
        cards.add_argument("--" + opt, required=True, type=Path)
    cards.add_argument("--count", required=True, type=int)
    pictures = sub.add_parser("pictures", help="Build the private, signed pictures package")
    pictures.add_argument("--images", type=Path, help="Folder of original pictures to encode (with --from-package: only the new or changed ones)")
    pictures.add_argument("--from-package", type=Path, help="Earlier package whose verified pictures are reused")
    pictures.add_argument("--repo", required=True, type=Path, help="tcggym-onepiece-cards checkout listing the cards")
    pictures.add_argument("--version", required=True)
    pictures.add_argument("--out", required=True, type=Path)
    pictures.add_argument("--sign", action="store_true")
    args = parser.parse_args(argv)
    if args.command == "cards":
        repo = card_repo(args.repo)
        pin = json.loads((ROOT / "crates/tcggym-app/onepiece.json").read_text())
        count = write_cards(repo, load_cards(args.rules, args.facts, args.pack, args.count, pin))
        print(f"{count} cards + DON written to {repo}. Review, set the version in manifest.json and commit there.")
        return
    if not re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", args.version):
        parser.error("Use a stable semantic version.")
    if not args.images and not args.from_package:
        parser.error("Give --images, --from-package or both.")
    wanted = repo_numbers(card_repo(args.repo))
    build_pictures(collect(wanted, args.images, args.from_package), args.version, args.out, args.sign)


if __name__ == "__main__":
    main()
