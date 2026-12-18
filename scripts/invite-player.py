#!/usr/bin/env python3
"""Invite one existing, verified account. Read the identifier from stdin."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
import urllib.request


def invitation(identifier, discord, cards):
    if not re.fullmatch(r"[0-9]{15,22}" if discord else r"[^@\s]+@[^@\s]+", identifier) or len(identifier) > 254:
        raise ValueError("Invalid identifier")
    # The management endpoint accepts SQL text without parameter binding.
    value = "convert_from(decode('" + identifier.encode().hex() + "','hex'),'UTF8')"
    lookup = (f"select user_id from auth.identities where provider='discord' and provider_id={value}"
              if discord else f"select id as user_id from auth.users where email_confirmed_at is not null and lower(email)=lower({value})")
    extra = "insert into public.one_piece_access(user_id) select user_id from selected on conflict do nothing" if cards else "select 1"
    return f"""
    with candidates as ({lookup}), selected as (
        select user_id from candidates where (select count(*) from candidates)=1
    ), invited as (
        insert into public.invitations(user_id) select user_id from selected
        on conflict do nothing returning user_id
    ), access_grant as ({extra})
    select case when not exists(select from selected) then 'No unique verified account'
      when exists(select from invited) or exists(select from public.invitations join selected using(user_id))
        then 'Invited' else 'Queued' end as outcome,
      (select a.public_id from selected join public.accounts a using(user_id)
       where exists(select from public.acceptances x where x.user_id=a.user_id and
         tcggym_private.current_policy(x.terms_version,x.privacy_version))) as accepted_id
    """


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", required=True)
    parser.add_argument("--token-file", required=True, type=Path)
    parser.add_argument("--discord", action="store_true", help="Read a linked Discord user ID instead of an email")
    parser.add_argument("--one-piece", action="store_true", help="Also record a one_piece_access grant (no longer needed for cards)")
    parser.add_argument("--append-accepted-id", type=Path, help="Append the approved public ID to a private program allowlist")
    args = parser.parse_args()
    dest = args.append_accepted_id
    if dest and (not dest.is_absolute() or Path(__file__).resolve().parents[1] in dest.resolve().parents):
        parser.error("Use an absolute allowlist path outside this checkout")
    if not re.fullmatch("[a-z0-9]{20}", args.project):
        parser.error("Invalid project reference")
    try:
        query = invitation(input().strip(), args.discord, args.one_piece)
        request = urllib.request.Request(
            f"https://api.supabase.com/v1/projects/{args.project}/database/query",
            headers={"Content-Type": "application/json", "User-Agent": "tcggym-invite/1",
                     "Authorization": "Bearer " + args.token_file.read_text().strip()},
            data=json.dumps({"query": query}).encode())
        with urllib.request.urlopen(request, timeout=20) as response:
            row = json.load(response)[0]
        result = row["outcome"]
        if dest and result == "Invited":
            public_id = row.get("accepted_id")
            if not public_id:
                print("Invited. Repeat after agreement acceptance to add the public ID.")
                return 0
            if not re.fullmatch("[a-f0-9]{64}", public_id):
                raise ValueError()
            fd = os.open(dest, os.O_RDWR | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW, 0o600)
            with os.fdopen(fd, "a+") as out:
                if os.fstat(fd).st_mode & 0o077:
                    raise ValueError()
                out.seek(0)
                text = out.read()
                if any(not re.fullmatch("[a-f0-9]{64}", line) for line in text.splitlines()):
                    raise ValueError()
                if public_id not in text.splitlines():
                    out.write(("\n" if text and not text.endswith("\n") else "") + public_id + "\n")
        if result in ("Invited", "Queued"):
            print(result)
            return 0
        print("No unique verified account. Ask the player to sign in first.", file=sys.stderr)
    except (OSError, ValueError, EOFError, LookupError):
        print("Could not confirm the invitation. Check the identifier, operator access and private file permissions.", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
