-- The disposable referee has now completed real games and restarted.
begin;
set local plpgsql.check_asserts = on;
do $$
begin
  assert not (select rolcanlogin from pg_roles where rolname='tcggym_statistics');
  assert not has_function_privilege('tcggym_statistics','game.delete_expired()','EXECUTE');
  assert not has_function_privilege('tcggym_referee','game.delete_expired()','EXECUTE');
  assert not has_column_privilege('tcggym_referee','game.matches','held_for_report','UPDATE');
  assert not has_column_privilege('tcggym_referee','game.matches','expires_at','UPDATE');
  assert not has_table_privilege('authenticated','game.summaries','SELECT');
  assert not has_table_privilege('anon','game.community_matchups','SELECT');
  assert not exists(select from public.accounts where not community_stats);
  assert not exists(select from game.matches m left join game.summaries s on s.match_id=m.id
    where (m.finished_at is null) <> (s.match_id is null)
      or s.started_at <> m.started_at or s.finished_at <> m.finished_at or s.result <> m.result
      or (m.finished_at is not null and s.manifest is distinct from convert_from(m.setup,'UTF8')::jsonb->'manifest')
      or s.has_program_seat <> m.has_program_seat or m.expires_at <> m.finished_at + interval '720 hours');
  assert exists(select from game.matches where finished_at is not null and has_program_seat
    and convert_from(setup,'UTF8')::jsonb->>'chosen_program' is not null
    and expires_at=finished_at + interval '720 hours');
  -- The four paired benchmark games and the other room tests use the same cards.
  assert (select count(*)>=4 from game.summaries where manifest->>'pack'='onepiece-ruleset'
    and player0 is not null and player1 is not null
    and leaders->>0='TC-L01' and leaders->>1='TC-L02' and decks->0->>'TC-L01'='1'
    and timer ? 'preset' and manifest ? 'format' and elapsed_ms>=0 and turn_count>0);
  assert exists(select from game.summaries where result->>'reason'='conceded');
  assert exists(select from game.summaries where result->>'reason'='time ran out');
end$$;

set local role tcggym_referee;
do $$
begin
  begin
    update game.matches set has_program_seat = not has_program_seat;
    raise exception 'referee changed a fixed flag';
  exception when insufficient_privilege then null; end;
  begin
    update game.matches set setup=convert_to(
      jsonb_set(convert_from(setup,'UTF8')::jsonb,'{manifest,format}','"other"')::text,'UTF8');
    raise exception 'referee changed the room format';
  exception when check_violation then null; end;
  begin
    update game.matches set started_at=started_at + interval '1 second' where started_at is not null;
    raise exception 'referee changed the sharing eligibility of an existing deal';
  exception when check_violation then null; end;
  begin
    update game.matches set setup=convert_to(
      (convert_from(setup,'UTF8')::jsonb || '{"program_seat":1}'::jsonb)::text,'UTF8')
      where not has_program_seat;
    raise exception 'referee changed an occupant through setup';
  exception when check_violation then null; end;
  begin
    insert into game.matches(id,has_program_seat,setup,revision)
      select 'AAAAAAAAAAAA',false,setup,0 from game.matches where has_program_seat limit 1;
    raise exception 'program setup admitted as human';
  exception when check_violation then null; end;
  begin
    insert into game.summaries values ('BBBBBBBBBBBB',null,null,false,'[{},{}]','[null,null]',
       '{"winner":0,"reason":"test"}',1,0,'{}','{}',now(),now());
    raise exception 'invented summary accepted';
  exception when check_violation then null; end;
end$$;
reset role;

set local role tcggym_statistics;
do $$
declare t text;
begin
  assert exists(select from game.summaries where has_program_seat);
  foreach t in array array['game.matches','game.commands','game.referee','game.history',
                         'public.accounts','auth.users','tcggym_private.internal_ids'] loop
    begin
      execute format('select * from %s limit 1',t);
      raise exception 'unexpected access to %', t;
    exception when insufficient_privilege then null; end;
  end loop;
  begin
    delete from game.summaries;
    raise exception 'summary write permitted';
  exception when insufficient_privilege then null; end;
  assert not exists(select from game.community_matchups);
end$$;
reset role;

-- One account plays nine others, changing seats. Only match 49 has
-- the ninth opponent. Count both seats together without counting twice.
insert into auth.users(id)
select ('00000000-0000-4000-8000-0000000000'||n)::uuid from generate_series(11,19) n;
insert into game.summaries
select 'sample-'||n, case when n%2=0 then a.public_id else b.public_id end,
       case when n%2=0 then b.public_id else a.public_id end, n=50,
       '[{},{}]', '["left","right"]', jsonb_build_object('winner',n%2,'reason','test'),
       1,0,'{}','{"pack":"test","format":"standard"}',now(),now()
from generate_series(1,50) n
join public.accounts a on a.user_id='00000000-0000-4000-8000-000000000001'
join public.accounts b on b.user_id=('00000000-0000-4000-8000-0000000000'||
    case when n=49 then 19 else 11+n%8 end)::uuid;
-- 49 qualifying games with ten players plus one program game.
do $$begin assert not exists(select from game.community_matchups where leader0='left'); end$$;
-- The same players in a different format cannot make up the shortfall.
update game.summaries set has_program_seat=false, manifest='{"pack":"test","format":"alternate"}'
  where match_id='sample-50';
do $$begin assert not exists(select from game.community_matchups where leader0='left'); end$$;
update game.summaries set manifest='{"pack":"test","format":"standard"}' where match_id='sample-50';
update game.summaries set player0=(select player0 from game.summaries where match_id='sample-1')
  where match_id='sample-49';
-- 50 games with only nine distinct players, despite changes of seat.
do $$begin assert not exists(select from game.community_matchups where leader0='left'); end$$;
update game.summaries set player0=(select public_id from public.accounts
  where user_id='00000000-0000-4000-8000-000000000019') where match_id='sample-49';
set local role tcggym_statistics;
do $$begin
  assert (select games=50 and players=10 and wins0=25 and wins1=25
          from game.community_matchups where leader0='left');
end$$;
reset role;

-- A signed-in account can only change its own setting.
insert into auth.sessions(id,user_id) select user_id,user_id from public.accounts;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000001","session_id":"00000000-0000-4000-8000-000000000001","amr":[{"method":"otp"}]}';
set local role authenticated;
do $$
declare n integer;
begin
  update public.accounts set community_stats=false;
  get diagnostics n=row_count;
  assert n=1;
end$$;
reset role;
set local role tcggym_statistics;
do $$begin
  assert not exists(select from game.community_matchups where leader0='left');
  assert (select count(*)=50 from game.summaries where match_id like 'sample-%'
    and (select player0 from game.summaries where match_id='sample-2') in (player0,player1));
end$$;
reset role;

-- A game played while sharing is off and a game already under way at
-- reactivation stay out, even if the latter finishes after reactivation.
insert into game.summaries
select 'paused', player0, player1, false, decks, leaders, result, turn_count,
       elapsed_ms, timer, manifest, clock_timestamp(),clock_timestamp()
from game.summaries where match_id='sample-1';
set local role authenticated;
select public.set_community_stats(true);
reset role;
insert into game.summaries
select 'in-progress', player0, player1, false, decks, leaders, result, turn_count,
       elapsed_ms, timer, manifest, started_at,clock_timestamp()
from game.summaries where match_id='paused';
do $$begin assert not exists(select from game.community_matchups where leader0='left'); end$$;
insert into game.summaries
select 'new-'||match_id, player0, player1, false, decks, leaders, result, turn_count,
       elapsed_ms, timer, manifest, clock_timestamp(),clock_timestamp()
from game.summaries where match_id like 'sample-%';
set local role authenticated;
select public.set_community_stats(true); -- retry must preserve the sharing period
reset role;
set local role tcggym_statistics;
do $$begin
  assert (select games=50 and players=10 from game.community_matchups where leader0='left');
  assert (select count(*)=102 from game.summaries where leaders->>0='left');
end$$;
reset role;

-- Use actual referee games for both expiration paths. Replay deletion
-- removes all their commands but leaves the corresponding history rows.
do $$
declare
  human text; program text; before_count bigint;
begin
  select id into strict human from game.matches
    where finished_at is not null and not has_program_seat and player0 is not null limit 1;
  select id into strict program from game.matches
    where finished_at is not null and has_program_seat and player0 is not null limit 1;
  select count(*) into before_count from game.summaries;
  assert (select count(*)>0 from game.commands where match_id=human);
  assert (select count(*)>0 from game.commands where match_id=program);
  perform game.delete_expired(); -- clear any abandoned invitations
  assert (select count(*)=2 from game.matches where id in (human,program));
  update game.matches set expires_at=now()-interval '1 hour',held_for_report=(id=program)
    where id in (human,program);
  assert (select count(*)=2 from game.history where match_id in (human,program) and not replay_available);
  assert game.delete_expired()=1;
  assert not exists(select from game.matches where id=human);
  assert not exists(select from game.commands where match_id=human);
  assert exists(select from game.commands where match_id=program);
  update game.matches set held_for_report=false where id=program;
  assert game.delete_expired()=1;
  assert game.delete_expired()=0;
  assert not exists(select from game.commands where match_id=program);
  assert (select count(*)=before_count from game.summaries);
  assert (select count(*)=2 from game.summaries where match_id in (human,program));
  assert (select count(*)=2 from game.history where match_id in (human,program) and not replay_available);
end$$;
rollback;

-- Multiple pulls, including after a key replacement, have one audit entry
-- per recipient. No audit row is written for a denied request.
do $$begin
  -- Four manual choices, two current named games and two explicit legacy choices.
  -- Neither private legacy rematch may add a release.
  assert (select count(*)=8 from game.record_releases where program='sample-4');
  assert (select count(*)=0 from game.record_releases where program='sample-5');
  assert not exists(select from game.record_releases r join game.matches m on r.match_id=m.id
    where not m.has_program_seat or m.finished_at is null or r.released_at < m.finished_at
      or r.recipient <> case r.seat when 0 then m.player0 else m.player1 end);
  assert not has_table_privilege('tcggym_referee','game.record_releases','INSERT,UPDATE,DELETE');
  assert not has_table_privilege('tcggym_statistics','game.record_releases','SELECT');
  assert not has_function_privilege('authenticated','game.release_record(text,text,jsonb,bigint)','EXECUTE');
end$$;

begin;
set local role tcggym_referee;
do $$begin
  begin
    update game.matches set setup=convert_to(
      (convert_from(setup,'UTF8')::jsonb || '{"chosen_program":"sample-5"}')::text, 'UTF8')
      where finished_at is not null and convert_from(setup,'UTF8')::jsonb->>'chosen_program'='sample-4';
    raise exception 'the program choice changed after the deal';
  exception when check_violation then null; end;
end$$;
rollback;
