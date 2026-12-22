-- A helper has its own clock, writer lock and games. Only its front door
-- can reserve space on it. Keep the previous pulse() and destination(text)
-- signatures for machines already serving traffic during the upgrade.
do $migration$
declare ns text; login text;
begin
  -- Keep both schemas atomic. A busy writer must be able to finish its
  -- checkpoint (matches before deployments) while we wait or back off.
  set local lock_timeout='250ms';
  lock table game.matches,game_beta.matches,game.deployments,game_beta.deployments in access exclusive mode;
  foreach ns in array array['game','game_beta'] loop
    login := case ns when 'game' then 'tcggym_referee' else 'tcggym_beta_referee' end;
    execute replace(replace($ddl$
alter table @ns.deployments
  drop constraint deployments_phase_check,
  add column front int references @ns.deployments(slot),
  add column fleet boolean not null default false,
  add column discarded boolean not null default false,
  add column hold_until timestamptz,
  add column accepting boolean not null default false,
  add column rooms int not null default 0,
  add column asleep boolean not null default false,
  add column retry_at timestamptz,
  add check (phase in ('warming','active','helper','draining','retired')),
  add check (case when front is null then phase<>'helper' else front<slot and phase<>'active' end);

-- Bounded by the room caps, expires even if either machine disappears.
create table @ns.reservations (
  ticket text primary key, slot int not null references @ns.deployments,
  account text not null, pairing text, claimed boolean not null default false,
  expires timestamptz not null default now()+interval '12 seconds'
);
revoke all on @ns.reservations from public,anon,authenticated,service_role,@login;

-- The old invitation can rotate after a missed confirmation. Never return
-- a deck, seat or token to an ingress process. Cache only dealt games.
create function @ns.route(code text) returns table(machine text,playing boolean)
language sql stable security definer set search_path=pg_catalog as $$
  with owner as (
    select slot,started_at is not null as playing from @ns.matches
    where id=code and finished_at is null and abandoned_at is null
  )
  select d.machine,coalesce((select playing from owner),false)
  from @ns.deployments d where d.slot=coalesce(
    (select slot from owner),
    (select slot from @ns.matches where code is not null and started_at is null
      and finished_at is null and abandoned_at is null and convert_from(setup,'UTF8')::jsonb->>'invite'=code limit 1),
    (select slot from @ns.deployments where phase='active'))
$$;
create or replace function @ns.destination(code text) returns text language sql stable security definer
set search_path=pg_catalog as $$ select machine from @ns.route(code) $$;

-- A join can arrive on another slot or channel. UPDATE rechecks the row
-- after any concurrent key use or opponent admission. The existing abandon
-- trigger releases the claim in the same transaction as the new membership.
create function @ns.release_unused(person text) returns void
language sql set search_path=pg_catalog as $$
  update @ns.matches set abandoned_at=now()
    where player0=person and player1 is null and started_at is null
      and finished_at is null and abandoned_at is null
      and convert_from(setup,'UTF8')::jsonb->>'invite'=id
      and convert_from(setup,'UTF8')::jsonb #>> '{pending,0}' is not null
      and convert_from(setup,'UTF8')::jsonb #>> '{members,0,program_id}' is null
$$;
revoke all on function @ns.release_unused(text) from public,anon,authenticated,service_role,@login;

-- Serialize membership changes, including joins, with a transaction lock
-- per person. Ordinary moves never need it. Session claims remain stricter.
create function @ns.check_members() returns trigger language plpgsql security definer
set search_path=pg_catalog as $$
declare who text;
begin
  if new.slot=0 or new.finished_at is not null or new.abandoned_at is not null then return null; end if;
  -- Only fleet binaries call report() and understand P0429 on join.
  if tg_op='UPDATE' and not exists(select from @ns.deployments where slot=new.slot and fleet) then
    return null;
  end if;
  for who in select p from unnest(array[new.player0,new.player1]) p
      where p is not null and (tg_op='INSERT' or
        (p is distinct from old.player0 and p is distinct from old.player1))
      and not exists(select from @ns.programs where account_id=p) order by p loop
    perform pg_advisory_xact_lock(874310902,hashtext(who));
    if tg_op='UPDATE' and old.started_at is null and convert_from(old.setup,'UTF8')::jsonb->>'invite' is not null then
      perform game.release_unused(who);
      perform game_beta.release_unused(who);
    end if;
    if (select count(*) from game.matches where finished_at is null and abandoned_at is null
        and who in (player0,player1)) +
       (select count(*) from game_beta.matches where finished_at is null and abandoned_at is null
        and who in (player0,player1))>3 then
      raise exception 'Room limit' using errcode='P0429';
    end if;
  end loop;
  return null;
end $$;
create trigger check_members_insert after insert on @ns.matches
  for each row execute function @ns.check_members();
create trigger check_members_join after update of player0,player1 on @ns.matches
  for each row when (old.player0 is distinct from new.player0 or old.player1 is distinct from new.player1)
  execute function @ns.check_members();

create or replace function @ns.guard_game() returns trigger language plpgsql security definer
set search_path=pg_catalog as $$
declare helper boolean;
begin
  if tg_op='INSERT' then
    select front is not null into helper from @ns.deployments where slot=new.slot and slot=@ns.writer_slot()
      and (hold_until is null or hold_until<=clock_timestamp())
      and (phase='active' or (phase='helper' and not asleep and not new.has_program_seat)) for share;
    if not found then raise exception 'Admission changed, retry' using errcode='40001'; end if;
    -- Replace the reservation with the actual room atomically.
    if helper then
      delete from @ns.reservations where slot=new.slot and pairing=new.id and claimed
        and account in (new.player0,new.player1) and expires>clock_timestamp();
      if not found then raise exception 'Reservation lost' using errcode='40001'; end if;
    end if;
  elsif old.finished_at is null and new.finished_at is not null
      and new.result->>'cutoff'='No moves for 24 hours during a server update' then
    perform from @ns.deployments d where d.slot=old.slot and d.phase='draining'
      and greatest(d.draining_since,old.started_at,
        (select max(created_at) from @ns.commands where match_id=old.id))
        <=statement_timestamp()-interval '24 hours' for share;
    if not found or new.revision<>old.revision+1 or new.result->>'winner' is not null then
      raise exception 'Retirement cancelled' using errcode='40001';
    end if;
  end if;
  return new;
end $$;

create or replace function @ns.promote(expected integer, candidate integer) returns void
language plpgsql security definer set search_path=pg_catalog as $$
begin
  perform from @ns.deployments where slot in(expected,candidate) or front in(expected,candidate)
    order by slot for no key update;
  if not exists(select from @ns.deployments where slot=expected and phase='active')
    or not exists(select from @ns.deployments where slot=candidate and front is null and machine is not null
        and phase in ('warming','draining') and heartbeat>clock_timestamp()-interval '20 seconds')
    or exists(select from @ns.matches m join @ns.deployments d using(slot)
        where coalesce(d.front,d.slot)=expected and m.finished_at is null and m.abandoned_at is null
        and (expected=0 or m.started_at is null)) then
    raise exception 'Check current owner, candidate readiness and pending admissions';
  end if;
  update @ns.deployments set phase='draining',draining_since=clock_timestamp(),accepting=false,hold_until=null
    where slot=expected or front=expected;
  update @ns.deployments set phase=case when front is null then 'active' else 'helper' end,
    draining_since=null,hold_until=null where slot=candidate or front=candidate;
end $$;

-- Operator actions lock in the same order as promotion. Retire before
-- removing machines so a concurrent promotion can never select them.
create function @ns.discard(candidate int) returns setof text
language plpgsql set search_path=pg_catalog as $$
begin
  perform from @ns.deployments where slot=candidate or front=candidate order by slot for no key update;
  if not exists(select from @ns.deployments where slot=candidate and front is null and (phase='warming' or discarded))
    or exists(select from @ns.matches m join @ns.deployments d using(slot) where coalesce(d.front,d.slot)=candidate)
  then raise exception 'Only a never-promoted group without games can be discarded'; end if;
  update @ns.deployments set phase='retired', discarded=true, draining_since=now(), retired_at=now()
    where (slot=candidate or front=candidate) and not discarded;
  return query select machine from @ns.deployments where slot=candidate or front=candidate order by slot;
end $$;

create function @ns.hold(expected int, pause boolean) returns void
language plpgsql set search_path=pg_catalog as $$
begin
  perform from @ns.deployments where slot=expected and phase='active' for no key update;
  if not found then raise exception 'Active release changed'; end if;
  perform from @ns.deployments where front=expected order by slot for no key update;
  update @ns.deployments set hold_until=case when pause then now()+interval '15 minutes' end
    where slot=expected or front=expected;
end $$;
revoke all on function @ns.hold(int,boolean), @ns.discard(int) from public,anon,authenticated,service_role,@login;

-- Only the front retires its group. Keep rollback possible until the last
-- helper finishes, even if the front itself has been empty for hours.
create or replace function @ns.pulse() returns text language plpgsql security definer
set search_path=pg_catalog as $$
declare d @ns.deployments;
begin
  update @ns.deployments set heartbeat=clock_timestamp() where slot=@ns.writer_slot()
    and slot>0 and machine is not null returning * into strict d;
  if d.front is null and d.phase='draining' and d.draining_since<=clock_timestamp()-interval '60 seconds'
    and exists(select from @ns.deployments where phase='active' and heartbeat>clock_timestamp()-interval '20 seconds')
    and not exists(select from @ns.matches m join @ns.deployments h using(slot)
      where coalesce(h.front,h.slot)=d.slot and m.finished_at is null and m.abandoned_at is null) then
    update @ns.deployments set phase='retired',retired_at=clock_timestamp(),accepting=false
      where slot=d.slot or front=d.slot;
    return 'retired';
  end if;
  return d.phase;
end $$;

create function @ns.report(n int, ready boolean, idle boolean) returns text
language plpgsql security definer set search_path=pg_catalog as $$
declare state text := @ns.pulse(); sleeping boolean;
begin
  sleeping := idle and n=0 and state in ('helper','draining','warming')
    and exists(select from @ns.deployments where slot=@ns.writer_slot() and front is not null)
    and not exists(select from @ns.reservations where slot=@ns.writer_slot() and expires>now())
    and not exists(select from @ns.matches where slot=@ns.writer_slot() and finished_at is null and abandoned_at is null);
  update @ns.deployments set fleet=true,rooms=n, accepting=ready and state in ('active','helper') and not sleeping,
    asleep=sleeping,retry_at=case when sleeping then now()+interval '55 seconds' end
    where slot=@ns.writer_slot();
  return case when sleeping then 'sleep' else state end;
end $$;

-- A place in line protects one vacancy, even if its player is absent.
-- Count actual rooms and replays under the same locks as promotion.
create function @ns.reserve(key text, person text, pair text, cap int, local_free int, ahead int, creating boolean)
returns text language plpgsql security definer set search_path=pg_catalog as $$
declare door int := @ns.writer_slot(); chosen int; cold boolean; dest text; spare int; held boolean;
begin
  -- A heartbeat locks its own row, then key-shares its front. FOR UPDATE here
  -- would block that and deadlock. This weaker lock still stops new rooms.
  select hold_until>now() into held from @ns.deployments where slot=door and phase='active' for no key update;
  if not found then return null; end if;
  perform from @ns.deployments where front=door order by slot for no key update;
  delete from @ns.reservations where expires<=now();
  if pair is not null then
    select d.slot into chosen from @ns.deployments d where d.front=door and
      (exists(select from @ns.matches m where m.id=pair and m.slot=d.slot
          and m.finished_at is null and m.abandoned_at is null)
       or exists(select from @ns.reservations r where r.pairing=pair and r.slot=d.slot));
  elsif creating and not exists(select from @ns.programs where account_id=person) then
    -- A slow wake may have outlived the caller. Route to the owner even
    -- when it is full. Only that owner can reissue an unused seat.
    select m.slot into chosen from @ns.matches m join @ns.deployments d using(slot)
      where d.front=door and m.player0=person and m.player1 is null and m.started_at is null
        and m.finished_at is null and m.abandoned_at is null and convert_from(m.setup,'UTF8')::jsonb->>'invite'=m.id
        and convert_from(m.setup,'UTF8')::jsonb #>> '{pending,0}' is not null limit 1;
  end if;
  if exists(select from @ns.reservations where account=person) then return null; end if;
  if chosen is null then
    if held then return null; end if;
    if local_free>ahead then return 'local'; end if;
    if cap=0 then return null; end if;
    -- Allow two fronts and at most thirteen helpers, including the old
    -- release and sleepers that may still be forwarding requests.
    select greatest(0,13-count(*)) into spare from @ns.deployments h where front is not null
      and (heartbeat>now()-interval '55 seconds' or retry_at>now()
        or exists(select from @ns.matches m where m.slot=h.slot and m.finished_at is null and m.abandoned_at is null));
    with available as (
      select slot,asleep or heartbeat is null or heartbeat<now()-interval '20 seconds' as sleeping,
        coalesce(retry_at>now(),false) as waking,
        cap-(select count(*) from @ns.matches m where m.slot=d.slot and m.finished_at is null and m.abandoned_at is null)
           -(select count(distinct coalesce(r.pairing,r.ticket)) from @ns.reservations r where r.slot=d.slot
              and not exists(select from @ns.matches m where m.id=r.pairing)) as free
      from @ns.deployments d where front=door and phase='helper' and machine is not null
        and (retry_at is null or retry_at<=now() or retry_at>now()+interval '57 seconds')
        and (accepting or asleep or heartbeat is null or heartbeat<now()-interval '20 seconds')
    ), ranked as (
      select *,row_number() over(partition by sleeping,waking order by slot) as start_number
      from available where free>0
    )
    select slot,sleeping into chosen,cold from (
      select *,sum(free) over() as vacancies from ranked where not sleeping or waking or start_number<=spare
    ) slots where vacancies+local_free>ahead order by sleeping,waking desc,slot limit 1;
    if chosen is null then return null; end if;
    if local_free>0 then return 'local'; end if;
    if cold then
      update @ns.deployments set retry_at=now()+interval '60 seconds' where slot=chosen
        and (retry_at is null or retry_at<=now());
    end if;
  end if;
  insert into @ns.reservations(ticket,slot,account,pairing) values(key,chosen,person,pair);
  select machine into dest from @ns.deployments where slot=chosen;
  return dest;
end $$;

create function @ns.failed(target text, person text, key text) returns boolean
language plpgsql security definer set search_path=pg_catalog as $$
declare dest int;
begin
  select slot into dest from @ns.deployments where front=@ns.writer_slot() and machine=target for no key update;
  delete from @ns.reservations where slot=dest and account=person and (key is null or ticket=key)
    and expires>clock_timestamp();
  if not found then return false; end if;
  update @ns.deployments set retry_at=now()+interval '55 seconds' where slot=dest;
  return true;
end $$;

create function @ns.ticket(key text, person text, room text) returns boolean
language plpgsql security definer set search_path=pg_catalog as $$
begin
  if room is null then
    -- Before sign-in only the addressed helper may drop an unused ticket.
    delete from @ns.reservations where ticket=key and slot=@ns.writer_slot()
      and (account=person or (person is null and not claimed));
  else
    update @ns.reservations set claimed=true,pairing=coalesce(pairing,room) where ticket=key and slot=@ns.writer_slot()
      and account=person and not claimed and expires>now();
  end if;
  return found;
end $$;
revoke all on function @ns.route(text), @ns.check_members(), @ns.report(int,boolean,boolean),
  @ns.failed(text,text,text), @ns.reserve(text,text,text,int,int,int,boolean), @ns.ticket(text,text,text) from public,anon,authenticated,service_role;
grant execute on function @ns.route(text), @ns.report(int,boolean,boolean),
  @ns.failed(text,text,text), @ns.reserve(text,text,text,int,int,int,boolean), @ns.ticket(text,text,text) to @login;
$ddl$,'@ns',ns),'@login',login);
  end loop;
end
$migration$;
