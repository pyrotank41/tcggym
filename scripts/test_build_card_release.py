"""Invented fixtures only: no real card text, pictures or signing."""
import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
import zipfile

import build_card_release as build


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Fixture:
    def __init__(self, root):
        self.root = root
        rules = root / "rules.tar"
        with tarfile.open(rules, "w") as tar:
            body = json.dumps(dict(overrides={}, promos=[[1, 99, "9"]], sets={"ZZ01": "7"})).encode()
            info = tarfile.TarInfo("ruleset/blocks.json")
            info.size = len(body)
            tar.addfile(info, io.BytesIO(body))
        self.rules, self.pin = rules, dict(sha256=sha(rules.read_bytes()))
        self.facts = root / "facts"
        self.facts.mkdir()
        rows = [dict(card_id="ZZ01-001", name="Test Captain", text_version_sha256="t1", effect_text="Draw 1.",
                     trigger_text="-"),
                dict(card_id="P-002", name="Test Promo", text_version_sha256="t2", effect_text="-",
                     trigger_text="", block="-"),
                dict(card_id="ZZ02-003", name="Test Preview", text_version_sha256="t3", effect_text="Rest 1.",
                     trigger_text="Play this.", block="8", status="preview")]
        (self.facts / "rows.json").write_text(json.dumps(rows))
        self.pack = root / "pack"
        (self.pack / "cards").mkdir(parents=True)
        cover = {}
        for row in rows + [dict(card_id="ZZ09-009", name="Not Listed")]:
            (self.pack / "cards" / f"{row['card_id']}.json").write_text(
                json.dumps(dict(id=row["card_id"], name=row["name"], kind="character")))
            cover[row["card_id"]] = dict(playable=True, text_version_sha256=row.get("text_version_sha256"))
        (self.pack / "cards" / "DON.json").write_text(json.dumps(dict(id="DON", name="DON!!", kind="don")))
        (self.pack / "COVERAGE.json").write_text(json.dumps(cover))
        self.repo = root / "card-repo"
        (self.repo / ".git").mkdir(parents=True)
        (self.repo / "release.py").write_text("")
        (self.repo / "beta/cards").mkdir(parents=True)
        (self.repo / "beta/cards/README.md").write_text("kept")
        (self.repo / "cards/OLD").mkdir(parents=True)
        (self.repo / "cards/OLD/OLD-001.json").write_text("{}")

    def cards(self, count=3):
        return build.load_cards(self.rules, self.facts, self.pack, count, self.pin)


class Cards(unittest.TestCase):
    def test_writes_pretty_cards_and_preview_cards_into_beta(self):
        with tempfile.TemporaryDirectory() as tmp:
            f = Fixture(Path(tmp))
            count = build.write_cards(build.card_repo(f.repo), f.cards())
            self.assertEqual(count, 3)
            files = sorted(str(p.relative_to(f.repo)) for p in f.repo.rglob("*") if p.is_file())
            self.assertEqual(files, ["beta/cards/README.md", "beta/cards/ZZ02/ZZ02-003.json", "cards/DON/DON.json",
                                     "cards/P/P-002.json", "cards/ZZ01/ZZ01-001.json", "release.py"])
            body = (f.repo / "cards/ZZ01/ZZ01-001.json").read_text(encoding="utf-8")
            card = json.loads(body)
            self.assertEqual(body, json.dumps(card, indent=2, sort_keys=True, ensure_ascii=False) + "\n")
            self.assertEqual((card["block"], card["text"]), ("7", "Draw 1."))
            self.assertEqual(json.loads((f.repo / "cards/P/P-002.json").read_text())["block"], "9")
            preview = json.loads((f.repo / "beta/cards/ZZ02/ZZ02-003.json").read_text())
            self.assertEqual((preview["status"], preview["block"], preview["text"]), ("preview", "8", "Rest 1.\nPlay this."))
            self.assertEqual(json.loads((f.repo / "cards/DON/DON.json").read_text())["block"], "X")

    def test_refuses_wrong_count_archive_or_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            f = Fixture(Path(tmp))
            with self.assertRaises(ValueError):
                f.cards(count=4)
            f.pin["sha256"] = "0" * 64
            with self.assertRaises(ValueError):
                f.cards()
            with self.assertRaises(ValueError):
                build.card_repo(build.ROOT)
            with self.assertRaises(ValueError):
                build.card_repo(f.facts)


class Pictures(unittest.TestCase):
    def old_package(self, root, images, tamper=None):
        folder = root / "old"
        folder.mkdir()
        hashes = {key: sha(data) for key, data in images.items()}
        with zipfile.ZipFile(folder / "onepiece.tcgcards", "x") as old:
            for key, data in images.items():
                old.writestr(f"images/{key}.webp", tamper if key == "A-1" and tamper else data)
            old.writestr("cards.json", json.dumps(dict(cards={}, images=hashes)))
        return folder / "onepiece.tcgcards"

    def test_reuses_verified_pictures_without_reencoding(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            images = {"A-1": b"webp one", "A-2": b"webp two", "B-9": b"extra"}
            package = build.from_package(self.old_package(root, images), {"A-1", "A-2"})
            self.assertEqual(package, {"A-1": b"webp one", "A-2": b"webp two"})
            release = build.build_pictures(package, "1.0.0", root / "out", sign=False)
            with zipfile.ZipFile(root / "out/onepiece.tcgcards") as made:
                self.assertEqual(sorted(made.namelist()), ["images/A-1.webp", "images/A-2.webp", "pictures.json"])
                index = made.read("pictures.json")
                self.assertEqual(json.loads(index), {"images": {"A-1": sha(b"webp one"), "A-2": sha(b"webp two")}})
            data = (root / "out/onepiece.tcgcards").read_bytes()
            self.assertEqual(release, dict(id="onepiece-pictures", version="1.0.0", min_engine="0.2.0", count=2,
                                           bytes=len(data), sha256=sha(data), index_sha256=sha(index)))
            self.assertEqual(json.loads((root / "out/release.json").read_text()), release)
            # The new package can be the source of the next one.
            self.assertEqual(build.from_package(root / "out/onepiece.tcgcards", {"A-1"}), {"A-1": b"webp one"})

    def test_adds_new_originals_to_an_earlier_package(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            package = self.old_package(root, {"A-1": b"webp one", "A-2": b"webp two"})
            originals = root / "new"
            originals.mkdir()
            for key in ("A-3", "A-5", "B-9"):
                (originals / f"{key}.png").write_bytes(b"png " + key.encode())
            encode, build.encode = build.encode, lambda path: b"encoded " + path.stem.encode()
            try:
                found = build.collect({"A-1", "A-2", "A-3", "A-5"}, originals, package)
                self.assertEqual(found, {"A-1": b"webp one", "A-2": b"webp two", "A-3": b"encoded A-3",
                                         "A-5": b"encoded A-5"})
                # A new original replaces the earlier picture of the same number.
                (originals / "A-2.png").write_bytes(b"png fixed")
                self.assertEqual(build.collect({"A-1", "A-2"}, originals, package)["A-2"], b"encoded A-2")
                with self.assertRaises(ValueError):
                    build.collect({"A-1", "A-4"}, originals, package)
                with self.assertRaises(ValueError):
                    build.collect({"A-3", "A-4"}, originals)
            finally:
                build.encode = encode

    def test_refuses_changed_or_missing_pictures_and_git_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            package = self.old_package(root, {"A-1": b"webp one"}, tamper=b"changed")
            with self.assertRaises(ValueError):
                build.from_package(package, {"A-1"})
            with self.assertRaises(ValueError):
                build.from_package(package, {"A-1", "A-3"})
            (root / "repo/.git").mkdir(parents=True)
            with self.assertRaises(ValueError):
                build.build_pictures({"A-1": b"x"}, "1.0.0", root / "repo/out", sign=False)

    def test_checks_old_package_against_its_signed_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            package = self.old_package(root, {"A-1": b"webp one"})
            payload = dict(sha256="0" * 64, catalog_sha256="0" * 64)
            (package.parent / "signed.json").write_text(json.dumps(dict(payload=json.dumps(payload), signature="s")))
            with self.assertRaises(ValueError):
                build.from_package(package, {"A-1"})

    def test_picture_list_comes_from_the_card_checkout(self):
        with tempfile.TemporaryDirectory() as tmp:
            f = Fixture(Path(tmp))
            build.write_cards(f.repo, f.cards())
            self.assertEqual(build.repo_numbers(f.repo), {"ZZ01-001", "P-002", "ZZ02-003"})


if __name__ == "__main__":
    unittest.main()
