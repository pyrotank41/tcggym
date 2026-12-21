-- Directory shortcuts are private preferences. They grant no game or program access.
create table public.play_shortcuts (
  user_id uuid not null references public.accounts(user_id) on delete cascade,
  listing_id text not null check (listing_id ~ '^[a-z0-9-]{1,40}$' and listing_id <> 'built-in'),
  primary key (user_id, listing_id)
);

alter table public.play_shortcuts enable row level security;
revoke all on public.play_shortcuts from public, anon, authenticated, service_role;
grant select, insert, delete on public.play_shortcuts to authenticated;
create policy own_play_shortcuts on public.play_shortcuts for all to authenticated
  using (user_id = (select tcggym_private.player()))
  with check (user_id = (select tcggym_private.player()));

-- Bind requests to the account shown by the desktop in case sign-in changed
-- before IPC arrived. The public ID is a guard and never selects another account.
create function public.sync_play_shortcuts(expected_owner text, listing text, added boolean)
returns text[] language plpgsql security invoker set search_path = '' as $$
declare
  owner_id uuid;
begin
  if (public.account_status()->>'public_id') is distinct from expected_owner
      or expected_owner is null then
    raise exception 'Account changed' using errcode = '42501';
  end if;
  select user_id into strict owner_id from public.accounts;
  if (listing is null) <> (added is null) then
    raise exception 'Supply both listing and added, or neither' using errcode = '22023';
  end if;
  if added is true then
    insert into public.play_shortcuts(user_id, listing_id)
      values (owner_id, listing) on conflict do nothing;
  elsif added is false then
    delete from public.play_shortcuts where user_id = owner_id and listing_id = listing;
  end if;
  return array(select listing_id from public.play_shortcuts where user_id = owner_id order by listing_id);
end;
$$;
revoke all on function public.sync_play_shortcuts(text, text, boolean) from public, anon, service_role;
grant execute on function public.sync_play_shortcuts(text, text, boolean) to authenticated;
