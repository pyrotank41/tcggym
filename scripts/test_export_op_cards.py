#!/usr/bin/env python3
"""Tests for export_op_cards.py with a made-up catalogue (no real card data)."""
import json, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))


def version(sha, text):
    return {"text_version_sha256": sha, "name": "Made Up", "card_type": "CHARACTER", "colors": ["Red"], "traits": ["Zork"],
            "cost": 2, "life": None, "power": 3000, "counter": 1000, "effect_text": text, "trigger_text": "", "attribute": "Slash"}


class Export(unittest.TestCase):
    def test_sets_and_version_rule(self):
        cat = {
            "cards": {
                "AA01-001": {"block": 4, "versions": [version("a", "[On Play] Draw 1 card.")], "printing_ids": ["1:AA01-001"]},
                "AA01-002": {"versions": [version("b", "old"), version("c", "new")], "printing_ids": ["1:AA01-002", "9:AA01-002_p1"]},
                "Z-001": {"versions": [version("d", "-")], "printing_ids": ["1:Z-001"]},
            },
            "printings": [
                {"printing_id": "1:AA01-001", "product_id": "1", "version_sha256": "a"},
                {"printing_id": "1:AA01-002", "product_id": "1", "version_sha256": "b"},
                {"printing_id": "9:AA01-002_p1", "product_id": "9", "version_sha256": "c"},
                {"printing_id": "1:Z-001", "product_id": "1", "version_sha256": "d"},
            ],
        }
        with tempfile.TemporaryDirectory() as d:
            cat_path = os.path.join(d, "cat.json")
            with open(cat_path, "w") as f:
                json.dump(cat, f)
            subprocess.run([sys.executable, os.path.join(HERE, "export_op_cards.py"), "--catalogue", cat_path, "--private", d], check=True, capture_output=True)
            with open(os.path.join(d, "cards", "AA01.json")) as f:
                rows = json.load(f)
            self.assertEqual([r["card_id"] for r in rows], ["AA01-001", "AA01-002"])
            self.assertEqual(rows[0]["block"], "4")
            self.assertNotIn("block", rows[1])
            self.assertEqual(rows[1]["effect_text"], "new")
            self.assertEqual(rows[1]["version_pick"], "highest-product-id")
            self.assertEqual(rows[1]["other_versions"], 1)
            self.assertNotIn("version_pick", rows[0])
            self.assertTrue(os.path.exists(os.path.join(d, "cards", "Z.json")))


if __name__ == "__main__":
    unittest.main()
