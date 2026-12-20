-- Each schema is a separate fleet. Slot zero keeps the existing session lock,
-- data, clock and admission policy until an operator promotes the first build.
do $migration$
declare
  ns text;
  login text;
begin
  foreach ns in array array['game','game_beta'] loop
    login := case ns when 'game' then 'tcggym_referee' else 'tcggym_beta_referee' end;
    execute replace(replace($ddl$
create table @ns.deployments (
  slot int primary key check(slot between 0 and 100000000),
  machine text unique check(machine ~ '^[a-f0-9]{14}$'),
  phase text not null check(phase in ('warming','active','draining','retired')),
  heartbeat timestamptz,
  draining_since timestamptz,
  retired_at timestamptz,
  check((phase in ('draining','retired'))=(draining_since is not null)),
  check((phase='retired')=(retired_at is not null))
);
create unique index one_active on @ns.deployments(phase) where phase='active';
insert into @ns.deployments(slot,phase) values(0,'active');
revoke all on @ns.deployments from public,anon,authenticated,service_role;
grant select on @ns.deployments to @login;

create function @ns.writer_slot() returns integer language sql stable
set search_path=pg_catalog as $$
  select coalesce(nullif(current_setting('tcggym.slot',true),''),'0')::int
$$;
alter table @ns.referee drop constraint referee_pkey;
alter table @ns.referee add column slot int default 0 primary key references @ns.deployments;
alter table @ns.matches add column slot int not null default 0 references @ns.deployments;
alter table @ns.matches alter column slot set default @ns.writer_slot();
create index owned_games on @ns.matches(slot) where finished_at is null and abandoned_at is null;
create policy own_clock on @ns.referee as restrictive to @login using (slot=@ns.writer_slot());
-- Archives retain the existing seat/account authorization. A rematch on
-- the current release needs the previous game even while its owner drains.
create policy own_games on @ns.matches as restrictive to @login
  using (slot=@ns.writer_slot() or finished_at is not null)
  with check (slot=@ns.writer_slot() or (finished_at is not null and exists(
    select from @ns.deployments where slot=@ns.writer_slot() and phase='active')));
create policy own_updates on @ns.matches as restrictive for update to @login
  using (slot=@ns.writer_slot() or (finished_at is not null and exists(
    select from @ns.deployments where slot=@ns.writer_slot() and phase='active')));
create policy own_commands on @ns.commands as restrictive to @login
  using (exists(select from @ns.matches where id=match_id))
  with check (exists(select from @ns.matches where id=match_id and slot=@ns.writer_slot()));

-- All pending lobbies must clear before a switch. This includes a named
-- invite that only the original process can present to an app. Unknown
-- codes and between-game proposals therefore go to the active release.
create function @ns.destination(code text) returns text language sql stable security definer
set search_path=pg_catalog as $$
  select coalesce(
    (select d.machine from @ns.matches m join @ns.deployments d using(slot)
      where m.id=code and m.finished_at is null and m.abandoned_at is null),
    (select machine from @ns.deployments where phase='active'))
$$;

-- CREATE and promotion serialize on the same row. An UPSERT of an existing
-- game on a draining release must still succeed, hence AFTER INSERT.
create function @ns.guard_game() returns trigger language plpgsql security definer
set search_path=pg_catalog as $$
begin
  if tg_op='INSERT' then
    perform from @ns.deployments where slot=new.slot and slot=@ns.writer_slot()
      and phase='active' for share;
    if not found then raise exception 'Admission changed, retry' using errcode='40001'; end if;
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
create trigger check_deployment after insert or update of finished_at on @ns.matches
  for each row execute function @ns.guard_game();

-- Only the migration owner can provision slots or change admission.
create function @ns.prepare_release(n integer) returns void language plpgsql security definer
set search_path=pg_catalog as $$
begin
  insert into @ns.deployments(slot,phase) values(n,'warming');
  insert into @ns.referee(slot,uptime_ms,last_finish_ms,test_only)
    select n,max(uptime_ms),max(last_finish_ms),bool_or(test_only) from @ns.referee;
end $$;

create function @ns.promote(expected integer, candidate integer) returns void
language plpgsql security definer set search_path=pg_catalog as $$
begin
  perform from @ns.deployments where slot in(expected,candidate) order by slot for update;
  if not exists(select from @ns.deployments where slot=expected and phase='active')
    or not exists(select from @ns.deployments where slot=candidate and machine is not null
        and phase in ('warming','draining') and heartbeat>clock_timestamp()-interval '20 seconds')
    or exists(select from @ns.matches where finished_at is null and abandoned_at is null
          and slot=expected and (expected=0 or started_at is null)) then
    raise exception 'Check current owner, candidate readiness and pending admissions';
  end if;
  update @ns.deployments set phase='draining',draining_since=clock_timestamp() where slot=expected;
  update @ns.deployments set phase='active',draining_since=null where slot=candidate;
end $$;

-- A heartbeat is emitted only from the bound server loop after reconstruction.
-- The last owner cannot disappear during a rollback or an active-owner outage.
create function @ns.pulse() returns text language plpgsql security definer
set search_path=pg_catalog as $$
declare d @ns.deployments;
begin
  update @ns.deployments set heartbeat=clock_timestamp() where slot=@ns.writer_slot()
    and slot>0 and machine is not null returning * into strict d;
  if d.phase='draining' and d.draining_since<=clock_timestamp()-interval '60 seconds'
    and exists(select from @ns.deployments where phase='active' and heartbeat>clock_timestamp()-interval '20 seconds')
    and not exists(select from @ns.matches where slot=d.slot and finished_at is null and abandoned_at is null) then
    update @ns.deployments set phase='retired',retired_at=clock_timestamp() where slot=d.slot;
    return 'retired';
  end if;
  return d.phase;
end $$;
revoke all on function @ns.guard_game(), @ns.prepare_release(integer), @ns.promote(integer,integer),
  @ns.pulse(), @ns.writer_slot(), @ns.destination(text) from public,anon,authenticated,service_role;
grant execute on function @ns.pulse(), @ns.writer_slot(), @ns.destination(text) to @login;
$ddl$,'@ns',ns),'@login',login);
  end loop;
end
$migration$;
