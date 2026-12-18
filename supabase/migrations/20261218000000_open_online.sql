-- Online play is open to every signed-in account that accepted the current
-- agreement. An invitation is no longer needed to play online.
--
-- Unchanged on purpose:
--   * public.invitations, its 50 wave slots and tcggym_private.invite_queue keep
--     their rows and triggers. Invitations still gate the One Piece card
--     download (one_piece below is the same formula as before) and the operator's
--     program allowlists.
--   * Sign-in rules, terms acceptance and player() session checks.
--
-- An operator blocks an account by adding a row here, or by banning the user in
-- Supabase Auth. Deleting the row lifts the block. Either one removes online
-- access at the next admission check.
create table tcggym_private.blocked_accounts (
  user_id uuid primary key references public.accounts on delete cascade,
  blocked_at timestamptz not null default now()
);
alter table tcggym_private.blocked_accounts enable row level security;
revoke all on tcggym_private.blocked_accounts from public, anon, authenticated, service_role;

-- Only these derived flags authorize access. Client metadata never participates.
-- Sharing is independent of eligibility.
create or replace function public.account_status() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'public_id', a.public_id, 'community_stats', a.community_stats,
    'accepted', accepted, 'invited', invited, 'blocked', blocked,
    'online', accepted and not blocked,
    'one_piece', accepted and invited and entitled)
  from public.accounts a
  join auth.users u on u.id = a.user_id
  cross join lateral (
    select exists (select from public.acceptances x where x.user_id = a.user_id
                   and tcggym_private.current_policy(x.terms_version, x.privacy_version)) as accepted,
           exists (select from public.invitations i where i.user_id = a.user_id) as invited,
           exists (select from public.one_piece_access o where o.user_id = a.user_id) as entitled,
           (exists (select from tcggym_private.blocked_accounts b where b.user_id = a.user_id)
            or coalesce(u.banned_until > now(), false)) as blocked
  ) flags
  where a.user_id = tcggym_private.player()
$$;
revoke all on function public.account_status() from public, anon;
grant execute on function public.account_status() to authenticated;
