"""No cloud access in these tests."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import card_storage as ops


@patch.dict(os.environ, {"CARDS_ACCOUNT": "a"*32, "CARDS_BUCKET": "private"})
class Storage(unittest.TestCase):
    def test_disable_precedes_delete_and_reenable_rotates_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = b"fixture"
            (root / "onepiece.tcgcards").write_bytes(data)
            release = dict(id="onepiece-pictures", bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
            (root / "signed.json").write_text(json.dumps(dict(payload=json.dumps(release), signature="test")))
            events = []
            with patch.object(ops, "require_private"), \
                    patch.object(ops, "configure", lambda values: events.append(values["CARDS_ENABLED"])), \
                    patch.object(ops, "storage", lambda a,b,op,p,*args: events.append((op,p))):
                ops.publish(root)
                ops.withdraw(next(root.glob("storage-*.json")))
                ops.publish(root)
            self.assertEqual(events[1:3], ["yes", "no"])
            self.assertEqual(events[3], ("delete-object", events[0][1]))
            self.assertNotEqual(events[0][1], events[4][1])

    def test_staged_publish_keeps_issuance_off(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = b"fixture"
            (root / "onepiece.tcgcards").write_bytes(data)
            release = dict(id="onepiece-pictures", bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
            (root / "signed.json").write_text(json.dumps(dict(payload=json.dumps(release), signature="test")))
            events = []
            with patch.object(ops, "require_private"), \
                    patch.object(ops, "configure", events.append), \
                    patch.object(ops, "storage", lambda *args: None):
                ops.publish(root, enabled=False)
            self.assertEqual(events[0]["CARDS_ENABLED"], "no")
            self.assertTrue(events[0]["CARDS_RELEASE"])

    def release(self, root, data=b"fixture"):
        (root / "onepiece.tcgcards").write_bytes(data)
        release = dict(id="onepiece-pictures", bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
        (root / "signed.json").write_text(json.dumps(dict(payload=json.dumps(release), signature="test")))
        return data

    def fake_storage(self, events, stored):
        def run(account, bucket, op, prefix, *args):
            events.append((op, prefix))
            if op == "head-object":
                return json.dumps(dict(ContentLength=len(stored)))
            if op == "get-object":
                Path(args[-1]).write_bytes(stored)
            return ""
        return run

    def test_upload_only_verifies_and_writes_private_settings(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = self.release(root)
            events = []
            with patch.object(ops, "require_private"), \
                    patch.object(ops, "configure", side_effect=AssertionError("Supabase touched")), \
                    patch.object(ops, "storage", self.fake_storage(events, data)):
                ops.publish(root, upload_only=True)
            self.assertEqual([op for op, _ in events], ["put-object", "head-object", "get-object"])
            prefix = events[0][1]
            self.assertTrue((root / f"storage-{prefix}.json").exists())
            env = root / f"supabase-secrets-{prefix}.env"
            self.assertEqual(env.stat().st_mode & 0o777, 0o600)
            values = dict(line.split("=", 1) for line in env.read_text().splitlines())
            self.assertEqual(sorted(values), ["CARDS_ACCOUNT", "CARDS_BUCKET", "CARDS_ENABLED", "CARDS_RELEASE"])
            self.assertEqual(values["CARDS_ENABLED"], "no")
            pointer = json.loads(ops.base64.b64decode(values["CARDS_RELEASE"]))
            self.assertEqual(pointer["prefix"], prefix)
            self.assertEqual(pointer["feed"], (root / "signed.json").read_text())

    def test_upload_only_refuses_a_different_stored_object(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.release(root)
            with patch.object(ops, "require_private"), patch.object(ops, "configure"), \
                    patch.object(ops, "storage", self.fake_storage([], b"fixturX")):
                with self.assertRaises(ValueError):
                    ops.publish(root, upload_only=True)
            self.assertEqual(list(root.glob("supabase-secrets-*.env")), [])

    def test_old_combined_package_id_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = self.release(root)
            release = dict(id="onepiece-cards", bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
            (root / "signed.json").write_text(json.dumps(dict(payload=json.dumps(release), signature="test")))
            with patch.object(ops, "require_private"), patch.object(ops, "storage"), patch.object(ops, "configure"):
                with self.assertRaises(ValueError):
                    ops.publish(root)

    def test_storage_only_withdrawal_leaves_supabase_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            receipt = Path(tmp) / "storage-x.json"
            receipt.write_text(json.dumps(dict(account="a"*32, bucket="private", prefix="b"*32)))
            events = []
            with patch.object(ops, "configure", side_effect=AssertionError("Supabase touched")), \
                    patch.object(ops, "storage", lambda a, b, op, p, *args: events.append((op, p))):
                ops.withdraw(receipt, storage_only=True)
            self.assertEqual(events, [("delete-object", "b"*32)])

    def test_public_bucket_refused(self):
        with patch.dict(os.environ, {"CLOUDFLARE_API_TOKEN": "fixture"}), \
                patch.object(ops.urllib.request, "urlopen"), patch.object(ops.json, "load") as load:
            for replies in [[{"enabled": True}], [{"enabled": False}, {"domains": [{}]}]]:
                load.side_effect = [dict(success=True, result=v) for v in replies]
                with self.assertRaises(ValueError):
                    ops.require_private("a"*32, "example")


if __name__ == "__main__":
    unittest.main()
