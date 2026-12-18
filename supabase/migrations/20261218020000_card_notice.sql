-- The One Piece card notice. Before an account's first card download the
-- desktop app shows a short notice: TCGgym is unofficial and not affiliated
-- with Bandai or the rights holders, and the cards are for personal practice
-- only. The player must tick "I understand". The acceptance is recorded here
-- with its notice version and time, and claim_card_link refuses a download
-- link until the current version is accepted, so a script can't skip it.
--
-- Bump the version together with the desktop copy (CARD_NOTICE in
-- apps/desktop/src/components/OnePieceCards.tsx). Never accept a version the
-- player hasn't seen. Earlier acceptances stay as evidence.
create table public.card_notice_acceptances (
  user_id uuid not null references public.accounts on delete cascade,
  notice_version text not null,
  accepted_at timestamptz not null default now(),
  primary key (user_id, notice_version)
);
alter table public.card_notice_acceptances enable row level security;
revoke all on public.card_notice_acceptances from public, anon, authenticated;
grant select on public.card_notice_acceptances to authenticated;
create policy own_rows on public.card_notice_acceptances for select to authenticated
  using (user_id = (select tcggym_private.player()));

create function tcggym_private.current_card_notice(v text) returns boolean
language sql immutable set search_path = '' as $$
  select v = 'card-notice-1'
$$;
revoke all on function tcggym_private.current_card_notice(text) from public, anon, authenticated;

-- Repeating an acceptance keeps the first time.
create function public.accept_card_notice(notice text, confirmed boolean) returns void
language plpgsql security definer set search_path = '' as $$
declare
  me uuid := tcggym_private.player();
begin
  if me is null then
    raise exception 'Sign in first' using errcode = '42501';
  end if;
  if confirmed is not true or tcggym_private.current_card_notice(notice) is not true then
    raise exception 'Confirm the current One Piece card notice';
  end if;
  insert into public.card_notice_acceptances(user_id, notice_version)
    values (me, notice) on conflict do nothing;
end$$;
revoke all on function public.accept_card_notice(text, boolean) from public, anon;
grant execute on function public.accept_card_notice(text, boolean) to authenticated;

-- Same flags as 20261218010000_open_cards.sql plus card_notice: the current
-- card notice is accepted. It doesn't change one_piece, which stays the
-- eligibility rule.
create or replace function public.account_status() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'public_id', a.public_id, 'community_stats', a.community_stats,
    'accepted', accepted, 'invited', invited, 'blocked', blocked,
    'online', accepted and not blocked,
    'one_piece', accepted and not blocked,
    'card_notice', card_notice)
  from public.accounts a
  join auth.users u on u.id = a.user_id
  cross join lateral (
    select exists (select from public.acceptances x where x.user_id = a.user_id
                   and tcggym_private.current_policy(x.terms_version, x.privacy_version)) as accepted,
           exists (select from public.invitations i where i.user_id = a.user_id) as invited,
           (exists (select from tcggym_private.blocked_accounts b where b.user_id = a.user_id)
            or coalesce(u.banned_until > now(), false)) as blocked,
           exists (select from public.card_notice_acceptances n where n.user_id = a.user_id
                   and tcggym_private.current_card_notice(n.notice_version)) as card_notice
  ) flags
  where a.user_id = tcggym_private.player()
$$;
revoke all on function public.account_status() from public, anon;
grant execute on function public.account_status() to authenticated;

-- As in 20261218010000_open_cards.sql, plus: an eligible account without the
-- current card notice gets {"one_piece":true,"card_notice":false} and nothing
-- is counted. Every other eligible reply carries "card_notice":true, which the
-- function requires, so a function deployed against an older database refuses
-- instead of skipping the notice.
create or replace function public.claim_card_link() returns jsonb
language plpgsql volatile security definer set search_path = '' as $$
declare
  me uuid := tcggym_private.player();
  status jsonb;
  today date := (now() at time zone 'utc')::date;
  issued_now int;
begin
  if me is null then return null; end if;
  status := public.account_status();
  if status is null then return null; end if;
  if (status->>'one_piece')::boolean is not true then
    return jsonb_build_object('one_piece', false);
  end if;
  if (status->>'card_notice')::boolean is not true then
    return jsonb_build_object('one_piece', true, 'card_notice', false);
  end if;
  delete from tcggym_private.card_links where user_id = me and day < today;
  insert into tcggym_private.card_links as c (user_id, day, issued) values (me, today, 1)
    on conflict (user_id, day) do update set issued = c.issued + 1 where c.issued < 10
    returning issued into issued_now;
  if issued_now is null then
    return jsonb_build_object('one_piece', true, 'card_notice', true, 'limited', true);
  end if;
  return jsonb_build_object('one_piece', true, 'card_notice', true, 'limited', false,
                            'public_id', status->>'public_id');
end$$;
revoke all on function public.claim_card_link() from public, anon;
grant execute on function public.claim_card_link() to authenticated;
