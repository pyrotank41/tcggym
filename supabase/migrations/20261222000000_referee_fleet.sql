-- A helper has its own clock, writer lock and games. Only its front door
-- can reserve space on it. Keep the previous pulse() and destination(text)
-- signatures for machines already serving traffic during the upgrade.
do $migration$
declare ns text; login text;
begin
  foreach ns in array array['game','game_beta'] loop
    login := case ns when 'game' then 'tcggym_referee' else 'tcggym_beta_referee' end;
    execute replace(replace($ddl$
alter table @ns.deployments
  drop constraint deployments_phase_check,
  add column front int references @ns.deployments(slot),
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

-- Serialize membership changes, including joins, with a transaction lock
-- per person. Ordinary moves never need it. Session claims remain stricter.
create function @ns.check_members() returns trigger language plpgsql security definer
set search_path=pg_catalog as $$
declare who text;
begin
  if new.slot=0 or new.finished_at is not null or new.abandoned_at is not null then return null; end if;
  for who in select p from unnest(array[new.player0,new.player1]) p
      where p is not null and (tg_op='INSERT' or
        (p is distinct from old.player0 and p is distinct from old.player1))
      and not exists(select from @ns.programs where account_id=p) order by p loop
    perform pg_advisory_xact_lock(874310902,hashtext(who));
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
begin
  if tg_op='INSERT' then
    perform from @ns.deployments where slot=new.slot and slot=@ns.writer_slot()
      and (phase='active' or (phase='helper' and not asleep and not new.has_program_seat)) for share;
    if not found then raise exception 'Admission changed, retry' using errcode='40001'; end if;
    -- Replace the reservation with the actual room atomically.
    delete from @ns.reservations where slot=new.slot and pairing=new.id and claimed;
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
    order by slot for update;
  if not exists(select from @ns.deployments where slot=expected and phase='active')
    or not exists(select from @ns.deployments where slot=candidate and front is null and machine is not null
        and phase in ('warming','draining') and heartbeat>clock_timestamp()-interval '20 seconds')
    or exists(select from @ns.matches m join @ns.deployments d using(slot)
        where coalesce(d.front,d.slot)=expected and m.finished_at is null and m.abandoned_at is null
        and (expected=0 or m.started_at is null)) then
    raise exception 'Check current owner, candidate readiness and pending admissions';
  end if;
  update @ns.deployments set phase='draining',draining_since=clock_timestamp(),accepting=false
    where slot=expected or front=expected;
  update @ns.deployments set phase=case when front is null then 'active' else 'helper' end,
    draining_since=null where slot=candidate or front=candidate;
end $$;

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
  update @ns.deployments set rooms=n, accepting=ready and state in ('active','helper') and not sleeping,
    asleep=sleeping,retry_at=case when sleeping then now()+interval '55 seconds' end
    where slot=@ns.writer_slot();
  return case when sleeping then 'sleep' else state end;
end $$;

-- Only on overflow. Lock in promotion order and count actual games plus
-- replays in flight, so a five-second-old heartbeat cannot overbook a slot.
create function @ns.reserve(key text, person text, pair text, cap int, local_free boolean)
returns text language plpgsql security definer set search_path=pg_catalog as $$
declare door int := @ns.writer_slot(); chosen int; cold boolean; dest text;
begin
  perform from @ns.deployments where slot=door and phase='active' for update;
  if not found then return null; end if;
  perform from @ns.deployments where front=door order by slot for update;
  delete from @ns.reservations where expires<=now();
  if pair is not null then
    select d.slot into chosen from @ns.deployments d where d.front=door and
      (exists(select from @ns.matches m where m.id=pair and m.slot=d.slot
          and m.finished_at is null and m.abandoned_at is null)
       or exists(select from @ns.reservations r where r.pairing=pair and r.slot=d.slot));
    if chosen is null and local_free then return 'local'; end if;
  end if;
  if chosen is null then
    select slot,asleep or heartbeat is null or heartbeat<now()-interval '20 seconds'
      into chosen,cold from @ns.deployments d where front=door and phase='helper' and machine is not null
      -- Pack a burst onto the same starting machine for the three
      -- seconds Fly is allowed to wake it. Never extend that window.
      and (retry_at is null or retry_at<=now() or retry_at>now()+interval '57 seconds')
      and (accepting or asleep or heartbeat is null or heartbeat<now()-interval '20 seconds')
      and (select count(*) from @ns.matches m where m.slot=d.slot and m.finished_at is null and m.abandoned_at is null)
         +(select count(distinct coalesce(r.pairing,r.ticket)) from @ns.reservations r where r.slot=d.slot
           and not exists(select from @ns.matches m where m.id=r.pairing))<cap
      order by 2,coalesce(retry_at>now(),false) desc,slot limit 1;
    if chosen is null then return null; end if;
    if cold then
      -- Two fronts plus at most thirteen helpers on a 15-session login.
      -- Count sleepers still forwarding and reserve the session at wake,
      -- before the new writer can report its first heartbeat.
      if (select count(*) from @ns.deployments h where front is not null and slot<>chosen
          and (heartbeat>now()-interval '55 seconds' or retry_at>now()
            or exists(select from @ns.matches m where m.slot=h.slot and m.finished_at is null and m.abandoned_at is null)))>=13
        then return null; end if;
      update @ns.deployments set retry_at=now()+interval '60 seconds' where slot=chosen
        and (retry_at is null or retry_at<=now());
    end if;
  end if;
  insert into @ns.reservations(ticket,slot,account,pairing) values(key,chosen,person,pair);
  select machine into dest from @ns.deployments where slot=chosen;
  return dest;
end $$;

-- Only a dispatcher with an outstanding request for this person can
-- cool a target. A new heartbeat always clears the backoff.
create function @ns.failed(target text, person text) returns void
language sql security definer set search_path=pg_catalog as $$
  with lost as (
    delete from @ns.reservations r using @ns.deployments d
    where d.front=@ns.writer_slot() and d.machine=target and r.slot=d.slot
      and r.account=person and not r.claimed and r.expires>now() returning r.slot
  )
  update @ns.deployments set retry_at=now()+interval '55 seconds' where slot in (select slot from lost)
$$;

create function @ns.ticket(key text, person text, room text) returns boolean
language plpgsql security definer set search_path=pg_catalog as $$
begin
  if room is null then
    delete from @ns.reservations where ticket=key and slot=@ns.writer_slot() and account=person;
  else
    update @ns.reservations set claimed=true,pairing=coalesce(pairing,room) where ticket=key and slot=@ns.writer_slot()
      and account=person and not claimed and expires>now();
  end if;
  return found;
end $$;
revoke all on function @ns.route(text), @ns.check_members(), @ns.report(int,boolean,boolean),
  @ns.failed(text,text), @ns.reserve(text,text,text,int,boolean), @ns.ticket(text,text,text) from public,anon,authenticated,service_role;
grant execute on function @ns.route(text), @ns.report(int,boolean,boolean),
  @ns.failed(text,text), @ns.reserve(text,text,text,int,boolean), @ns.ticket(text,text,text) to @login;
$ddl$,'@ns',ns),'@login',login);
  end loop;
end
$migration$;
