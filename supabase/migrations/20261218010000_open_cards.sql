-- The One Piece card download is open to every signed-in account that
-- accepted the current agreement and isn't blocked or banned: the same rule
-- as online play. No invitation or one_piece_access grant is needed.
--
-- Unchanged on purpose:
--   * public.invitations, public.one_piece_access, their rows, the 50-slot
--     wave and tcggym_private.invite_queue. They no longer gate cards.
--   * The CARDS_ENABLED kill switch and the withdrawal procedure, which live
--     in the onepiece-cards function and docs/CARD_DOWNLOAD.md.
--
-- A blocked or banned account is refused, including one that still holds an
-- invitation and grant.
create or replace function public.account_status() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'public_id', a.public_id, 'community_stats', a.community_stats,
    'accepted', accepted, 'invited', invited, 'blocked', blocked,
    'online', accepted and not blocked,
    'one_piece', accepted and not blocked)
  from public.accounts a
  join auth.users u on u.id = a.user_id
  cross join lateral (
    select exists (select from public.acceptances x where x.user_id = a.user_id
                   and tcggym_private.current_policy(x.terms_version, x.privacy_version)) as accepted,
           exists (select from public.invitations i where i.user_id = a.user_id) as invited,
           (exists (select from tcggym_private.blocked_accounts b where b.user_id = a.user_id)
            or coalesce(u.banned_until > now(), false)) as blocked
  ) flags
  where a.user_id = tcggym_private.player()
$$;
revoke all on function public.account_status() from public, anon;
grant execute on function public.account_status() to authenticated;

-- Each download link costs a storage read of about 400 MB. Count the links
-- issued to each account per UTC day so a script can't spend reads in bulk.
-- Only the current day's row is kept.
create table tcggym_private.card_links (
  user_id uuid not null references public.accounts on delete cascade,
  day date not null,
  issued int not null check (issued between 1 and 10),
  primary key (user_id, day)
);
alter table tcggym_private.card_links enable row level security;
revoke all on tcggym_private.card_links from public, anon, authenticated, service_role;

-- Called by the onepiece-cards function with the player's own session, just
-- before it signs a link. Returns null without a live session,
-- {"one_piece":false} for an ineligible account, {"one_piece":true,
-- "limited":true} once 10 links were issued today, and otherwise counts the
-- link and returns the play ID used for the opaque grant.
create function public.claim_card_link() returns jsonb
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
  delete from tcggym_private.card_links where user_id = me and day < today;
  insert into tcggym_private.card_links as c (user_id, day, issued) values (me, today, 1)
    on conflict (user_id, day) do update set issued = c.issued + 1 where c.issued < 10
    returning issued into issued_now;
  if issued_now is null then
    return jsonb_build_object('one_piece', true, 'limited', true);
  end if;
  return jsonb_build_object('one_piece', true, 'limited', false, 'public_id', status->>'public_id');
end$$;
revoke all on function public.claim_card_link() from public, anon;
grant execute on function public.claim_card_link() to authenticated;
