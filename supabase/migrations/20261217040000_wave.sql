-- Only an operator can issue an invitation. Extra approved accounts wait in
-- order. The unique slot constraint is the final guard for concurrent grants.
create table tcggym_private.invite_queue (
  user_id uuid primary key references public.accounts on delete cascade,
  joined_at timestamptz not null default clock_timestamp()
);
alter table tcggym_private.invite_queue enable row level security;
revoke all on tcggym_private.invite_queue from public, anon, authenticated, service_role;

alter table public.invitations add column wave_slot int unique check(wave_slot between 1 and 50);
with numbered as (
  select user_id, row_number() over (order by invited_at,user_id) as n from public.invitations
)
update public.invitations i set wave_slot=n from numbered where i.user_id=numbered.user_id;
alter table public.invitations alter column wave_slot set not null;

create function tcggym_private.offer_invite() returns trigger
language plpgsql security definer set search_path = pg_catalog as $$
begin
  perform pg_advisory_xact_lock(874310901,2);
  if exists(select from public.invitations where user_id=new.user_id) then return null; end if;
  select n into new.wave_slot from generate_series(1,50) n
    where not exists(select from public.invitations where wave_slot=n) order by n limit 1;
  if new.wave_slot is null then
    insert into tcggym_private.invite_queue(user_id) values(new.user_id) on conflict do nothing;
    return null;
  end if;
  delete from tcggym_private.invite_queue where user_id=new.user_id;
  return new;
end$$;
create function tcggym_private.next_invite() returns trigger
language plpgsql security definer set search_path = pg_catalog as $$
begin
  perform pg_advisory_xact_lock(874310901,2);
  insert into public.invitations(user_id) select q.user_id from tcggym_private.invite_queue q
    join public.accounts a using(user_id) order by joined_at,q.user_id limit 1 for update of q;
  return null;
end$$;
revoke all on function tcggym_private.offer_invite(), tcggym_private.next_invite()
  from public, anon, authenticated, service_role;
create trigger offer_invite before insert on public.invitations
  for each row execute function tcggym_private.offer_invite();
create trigger next_invite after delete on public.invitations
  for each row execute function tcggym_private.next_invite();
