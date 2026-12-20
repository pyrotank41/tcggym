-- Draft for owner review. Keep outside supabase/migrations until approved.
-- Deploy the version reader and switch in the same transaction.
-- Older clients cannot accept the revised terms. Keep all earlier acceptances.
create or replace function public.card_notice_version() returns text
language sql immutable set search_path = '' as $$
  select 'card-notice-2'::text
$$;
revoke all on function public.card_notice_version() from public;
grant execute on function public.card_notice_version() to anon, authenticated;

create or replace function tcggym_private.current_card_notice(v text) returns boolean
language sql immutable set search_path = '' as $$
  select v = public.card_notice_version()
$$;
revoke all on function tcggym_private.current_card_notice(text) from public, anon, authenticated;

create or replace function public.account_status() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'public_id', a.public_id, 'community_stats', a.community_stats,
    'accepted', accepted, 'invited', invited, 'blocked', blocked,
    'online', accepted and not blocked,
    'one_piece', accepted and not blocked,
    'card_notice', card_notice, 'card_notice_version', public.card_notice_version())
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
