"""Run with psql on the disposable room cluster only."""
from pathlib import Path
import runpy

invitation = runpy.run_path(str(Path(__file__).with_name("invite-player.py")))["invitation"]
print("""
begin;
create table auth.identities(provider text, provider_id text, user_id uuid);
insert into auth.identities select 'discord','123456789012345678',id from auth.users where email='waiting@example.invalid';
""")
for identifier, discord, cards, expected in [
    ("missing@example.invalid", False, False, "No unique verified account"),
    ("'OR'@example.invalid", False, False, "No unique verified account"),
    ("123456789012345679", True, False, "No unique verified account"),
    ("123456789012345678", True, False, "Invited"),
    ("WAITING@example.invalid", False, True, "Invited"),
]:
    print(invitation(identifier, discord, cards))
    print(r"\gset")
    print(f"select 1 / (:'outcome'='{expected}')::int;")
print("""
do $$begin
  assert (select count(*)=1 from public.invitations i join auth.users u on i.user_id=u.id where email='waiting@example.invalid');
  assert exists(select from public.one_piece_access i join auth.users u on i.user_id=u.id where email='waiting@example.invalid');
end$$;
rollback;
""")
