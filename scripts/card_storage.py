#!/usr/bin/env python3
"""Operate a single previously approved private R2 bucket for the One Piece pictures. Never creates one."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import tempfile
import urllib.request


def config(name, pattern):
    value = os.environ[name]
    if not re.fullmatch(pattern, value):
        raise ValueError("Invalid " + name)
    return value


def storage(account, bucket, operation, prefix, *args):
    env = dict(os.environ, AWS_REQUEST_CHECKSUM_CALCULATION="when_required")
    return subprocess.run(["aws", "--region", "auto", "--endpoint-url",
                           f"https://{account}.r2.cloudflarestorage.com", "s3api", operation,
                           "--bucket", bucket, "--key", f"{prefix}/onepiece.tcgcards", *args],
                          check=True, env=env, stdout=subprocess.PIPE, text=True).stdout


def verify_upload(account, bucket, prefix, size, sha256):
    """Read the stored object back and compare its size and SHA-256 with the signed release."""
    head = json.loads(storage(account, bucket, "head-object", prefix, "--output", "json"))
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp) / "readback"
        storage(account, bucket, "get-object", prefix, str(copy))
        stored = hashlib.sha256(copy.read_bytes()).hexdigest()
    if head["ContentLength"] != size or stored != sha256:
        raise ValueError("Stored object does not match the release. Withdraw it with --storage-only.")
    print(f"Stored object verified: {size} bytes, sha256 {stored}")


def write_private_env(path, values):
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as out:
        out.write("".join(f"{key}={value}\n" for key, value in values.items()))


def require_private(account, bucket):
    def domains(kind):
        request = urllib.request.Request(
            f"https://api.cloudflare.com/client/v4/accounts/{account}/r2/buckets/{bucket}/domains/{kind}",
            headers={"Authorization": "Bearer " + os.environ["CLOUDFLARE_API_TOKEN"]})
        with urllib.request.urlopen(request, timeout=15) as reply:
            response = json.load(reply)
        if response.get("success") is not True:
            raise ValueError("Could not verify bucket policy")
        return response["result"]
    if domains("managed")["enabled"] is not False or domains("custom")["domains"] != []:
        raise ValueError("Remove all public access before publishing")


def configure(values):
    project = config("TCGGYM_SUPABASE_PROJECT_REF", "[a-z0-9]{20}")
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "release.env"
        path.write_text("".join(f"{key}={value}\n" for key, value in values.items()))
        subprocess.run(["supabase", "secrets", "set", "--project-ref", project, "--env-file", path],
                       check=True)


def publish(folder, enabled=True, upload_only=False):
    account = config("CARDS_ACCOUNT", "[a-f0-9]{32}")
    bucket = config("CARDS_BUCKET", "[a-z0-9-]{3,63}")
    feed = (folder / "signed.json").read_text()
    signed = json.loads(feed)
    payload = json.loads(signed["payload"])
    bundle = folder / "onepiece.tcgcards"
    if (not signed["signature"] or payload["id"] != "onepiece-pictures" or
            bundle.stat().st_size != payload["bytes"] or
            hashlib.sha256(bundle.read_bytes()).hexdigest() != payload["sha256"]):
        raise ValueError("Check the signed release")
    require_private(account, bucket)
    prefix = secrets.token_hex(16)
    receipt = folder / ("storage-" + prefix + ".json")
    receipt.write_text(json.dumps(dict(account=account, bucket=bucket, prefix=prefix)))
    storage(account, bucket, "put-object", prefix, "--body", str(bundle),
            "--content-type", "application/octet-stream", "--cache-control", "private, no-store")
    value = base64.b64encode(json.dumps(dict(prefix=prefix, feed=feed)).encode()).decode()
    values = dict(CARDS_ACCOUNT=account, CARDS_BUCKET=bucket, CARDS_RELEASE=value,
                  CARDS_ENABLED="yes" if enabled and not upload_only else "no")
    print("Keep this private withdrawal receipt:", receipt)
    if upload_only:
        verify_upload(account, bucket, prefix, payload["bytes"], payload["sha256"])
        env = folder / ("supabase-secrets-" + prefix + ".env")
        write_private_env(env, values)
        print("Supabase not changed. Private settings file for the owner (issuance stays off):", env)
        print("Apply with: supabase secrets set --project-ref \"$TCGGYM_SUPABASE_PROJECT_REF\" --env-file", env)
        return
    configure(values)
    if not enabled:
        print("Uploaded with issuance off. Set CARDS_ENABLED=yes to open downloads.")


def withdraw(receipt, storage_only=False):
    # Stop issuing links even if storage is temporarily unreachable. Invalidate
    # the pointer, then delete the old object to revoke outstanding GETs.
    if not storage_only:
        configure(dict(CARDS_ENABLED="no", CARDS_RELEASE="disabled-" + secrets.token_hex(16)))
    record = json.loads(receipt.read_text())
    account = config("CARDS_ACCOUNT", "[a-f0-9]{32}")
    bucket = config("CARDS_BUCKET", "[a-z0-9-]{3,63}")
    if (record["account"] != account or record["bucket"] != bucket or
            not re.fullmatch("[a-f0-9]{32}", record["prefix"])):
        raise ValueError(("" if storage_only else "Issuance disabled. ") + "Check the storage receipt.")
    storage(account, bucket, "delete-object", record["prefix"])
    if storage_only:
        print("Old object withdrawn. Supabase settings were not changed: if this release was live,"
              " also set CARDS_ENABLED=no.")
    else:
        print("Issuance disabled and old object withdrawn. A later publish always uses a new path.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["publish", "withdraw"])
    parser.add_argument("path", type=Path, help="Verified release directory or private withdrawal receipt")
    parser.add_argument("--approved", action="store_true", required=True)
    parser.add_argument("--disabled", action="store_true",
                        help="Upload and stage the release but leave issuance off")
    parser.add_argument("--upload-only", action="store_true",
                        help="publish: upload and verify, then write a private Supabase settings file instead of applying it")
    parser.add_argument("--storage-only", action="store_true",
                        help="withdraw: delete the receipt's object only, without changing Supabase")
    args = parser.parse_args()
    os.umask(0o077)
    if (args.upload_only or args.disabled) and args.action != "publish" or \
            args.storage_only and args.action != "withdraw":
        parser.error("That option belongs to the other action.")
    if args.action == "publish":
        publish(args.path.resolve(), enabled=not args.disabled, upload_only=args.upload_only)
    else:
        withdraw(args.path.resolve(), storage_only=args.storage_only)
