-- Fresh, dedicated Supabase project. Do not expose the private schema to the Data API.
create extension if not exists pgcrypto with schema extensions;
create schema tcggym_private;
revoke all on schema tcggym_private from public, anon, authenticated, service_role;

-- Generated in Postgres. The key never crosses a client, build or migration boundary.
create table tcggym_private.identity_key (
  singleton boolean primary key default true check (singleton),
  secret bytea not null default extensions.gen_random_bytes(32)
);
insert into tcggym_private.identity_key default values;

create table public.accounts (
  user_id uuid primary key references auth.users(id) on delete cascade,
  public_id text unique not null check (public_id ~ '^[0-9a-f]{64}$'),
  community_stats boolean not null default true,
  community_stats_since timestamptz not null default now(),
  created_at timestamptz not null default now()
);
create table tcggym_private.internal_ids (
  user_id uuid primary key references public.accounts on delete cascade,
  dashboard_id text unique not null
);

create function tcggym_private.new_account() returns trigger
language plpgsql security definer set search_path = '' as $$
declare
  k bytea;
begin
  select secret into strict k from tcggym_private.identity_key;
  insert into public.accounts (user_id, public_id) values
    (new.id, encode(extensions.hmac(convert_to('play:v1:' || new.id, 'UTF8'), k, 'sha256'), 'hex'));
  insert into tcggym_private.internal_ids values
    (new.id, encode(extensions.hmac(convert_to('dashboard:v1:' || new.id, 'UTF8'), k, 'sha256'), 'hex'));
  return new;
end;
$$;
revoke all on function tcggym_private.new_account() from public, anon, authenticated;
create trigger create_tcggym_account after insert on auth.users
  for each row execute function tcggym_private.new_account();

-- The owner grants each permission independently. Deleting a row revokes it.
create table public.invitations (
  user_id uuid primary key references public.accounts on delete cascade,
  invited_at timestamptz not null default now()
);
create table public.one_piece_access (
  user_id uuid primary key references public.accounts on delete cascade,
  granted_at timestamptz not null default now()
);
create table public.acceptances (
  user_id uuid references public.accounts on delete cascade,
  terms_version text not null,
  privacy_version text not null,
  age_13_confirmed boolean not null check (age_13_confirmed),
  accepted_at timestamptz not null default now(),
  primary key (user_id, terms_version, privacy_version)
);

alter table tcggym_private.identity_key enable row level security;
alter table tcggym_private.internal_ids enable row level security;
revoke all on all tables in schema tcggym_private from public, anon, authenticated, service_role;

-- Require a live session from a supported flow, even before the JWT expires.
create function tcggym_private.player() returns uuid
language sql stable security definer set search_path = '' as $$
  select auth.uid() where
    (auth.jwt()->'amr' @> '[{"method":"otp"}]'::jsonb or
     auth.jwt()->'amr' @> '[{"method":"oauth"}]'::jsonb)
    and exists (select 1 from auth.sessions s
                where s.user_id = auth.uid() and s.id = (auth.jwt()->>'session_id')::uuid
                  and (s.not_after is null or s.not_after > now()))
$$;
revoke all on function tcggym_private.player() from public, anon;
grant execute on function tcggym_private.player() to authenticated;

alter table public.accounts enable row level security;
alter table public.invitations enable row level security;
alter table public.one_piece_access enable row level security;
alter table public.acceptances enable row level security;
do $$
declare t text;
begin
  foreach t in array array['accounts','invitations','one_piece_access','acceptances']
  loop
    execute format('revoke all on public.%I from public, anon, authenticated', t);
    execute format('grant select on public.%I to authenticated', t);
    execute format('create policy own_rows on public.%I for select to authenticated
                    using (user_id = (select tcggym_private.player()))', t);
  end loop;
end;
$$;

-- A player can change the switch, never the start of the sharing period.
-- Repeating the same choice must not reset the period.
grant update (community_stats) on public.accounts to authenticated;
create policy own_stats_preference on public.accounts for update to authenticated
  using (user_id = (select tcggym_private.player()))
  with check (user_id = (select tcggym_private.player()));
create function tcggym_private.resume_sharing() returns trigger
language plpgsql set search_path = '' as $$
begin
  new.community_stats_since := clock_timestamp();
  return new;
end$$;
revoke all on function tcggym_private.resume_sharing() from public, anon, authenticated;
create trigger resume_sharing before update of community_stats on public.accounts
  for each row when (not old.community_stats and new.community_stats)
  execute function tcggym_private.resume_sharing();

create function public.set_community_stats(enabled boolean) returns void
language sql security definer set search_path = '' as $$
  update public.accounts set community_stats=enabled where user_id=tcggym_private.player()
$$;
revoke all on function public.set_community_stats(boolean) from public, anon;
grant execute on function public.set_community_stats(boolean) to authenticated;

-- Bump the pair together with the desktop copy. Never accept a version the
-- player hasn't actually seen. Keep earlier acceptances intact.
create function tcggym_private.current_policy(t text, p text) returns boolean
language sql immutable set search_path = '' as $$
  select t = 'terms-draft-1' and p = 'privacy-draft-1'
$$;
revoke all on function tcggym_private.current_policy(text,text) from public, anon, authenticated;

create function public.accept_agreement(terms text, privacy text, confirmed boolean) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if confirmed is not true or tcggym_private.current_policy(terms, privacy) is not true then
    raise exception 'Confirm the current agreement and age requirement';
  end if;
  insert into public.acceptances(user_id, terms_version, privacy_version, age_13_confirmed)
    values (tcggym_private.player(), terms, privacy, true) on conflict do nothing;
end;
$$;

-- Only these derived flags authorize access. Client metadata never participates.
-- Sharing is independent of eligibility.
create function public.account_status() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'public_id', a.public_id, 'community_stats', a.community_stats,
    'accepted', accepted, 'invited', invited,
    'online', accepted and invited, 'one_piece', accepted and invited and entitled)
  from public.accounts a
  cross join lateral (
    select exists (select from public.acceptances x where x.user_id = a.user_id
                   and tcggym_private.current_policy(x.terms_version, x.privacy_version)) as accepted,
           exists (select from public.invitations i where i.user_id = a.user_id) as invited,
           exists (select from public.one_piece_access o where o.user_id = a.user_id) as entitled
  ) flags
  where a.user_id = tcggym_private.player()
$$;
revoke all on function public.account_status(), public.accept_agreement(text,text,boolean)
  from public, anon;
grant execute on function public.account_status(), public.accept_agreement(text,text,boolean)
  to authenticated;

-- Supabase's Email provider also exposes a password grant. Reject those tokens
-- at issuance, independently of the session and method checks in player().
create function public.passwordless_tokens(event jsonb) returns jsonb
language sql stable set search_path = '' as $$
  select case when event->>'authentication_method' = 'password'
    then jsonb_build_object('error', jsonb_build_object(
      'http_code', 403, 'message', 'Use Discord or an email code.'))
    else jsonb_build_object('claims', event->'claims') end
$$;
revoke all on function public.passwordless_tokens(jsonb) from public, anon, authenticated, service_role;
grant usage on schema public to supabase_auth_admin;
grant execute on function public.passwordless_tokens(jsonb) to supabase_auth_admin;
