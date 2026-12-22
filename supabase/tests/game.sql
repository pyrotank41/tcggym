-- Run only in the throwaway test cluster, after the account checks.
do $$
declare client text;
begin
  foreach client in array array['anon','authenticated','service_role'] loop
    assert not has_schema_privilege(client, 'game', 'USAGE');
    assert not has_table_privilege(client, 'game.matches', 'SELECT');
    assert not has_table_privilege(client, 'game.commands', 'SELECT');
  end loop;
  assert not has_table_privilege('tcggym_referee','public.accounts','SELECT');
  assert not has_table_privilege('tcggym_referee','game.commands','UPDATE,DELETE');
  assert not has_column_privilege('tcggym_referee','game.referee','test_only','UPDATE');
  -- Beta records: only the beta referee reaches them, and it reaches nothing else.
  foreach client in array array['anon','authenticated','service_role','tcggym_statistics','tcggym_referee'] loop
    assert not has_schema_privilege(client, 'game_beta', 'USAGE');
  end loop;
  assert not has_schema_privilege('tcggym_beta_referee', 'game', 'USAGE');
  assert not has_table_privilege('tcggym_beta_referee','public.accounts','SELECT');
  assert not has_table_privilege('tcggym_beta_referee','game_beta.commands','UPDATE,DELETE');
  assert not has_column_privilege('tcggym_beta_referee','game_beta.referee','test_only','UPDATE');
  assert not has_column_privilege('tcggym_beta_referee','game_beta.matches','beta','UPDATE');
end $$;
insert into auth.users(id) values ('00000000-0000-4000-8000-000000000003');
update game.referee set test_only=true;
update game_beta.referee set test_only=true;

-- Two separately authenticated programs with identical display labels.
insert into auth.users(id) values ('00000000-0000-4000-8000-000000000004'),
  ('00000000-0000-4000-8000-000000000005');
insert into game.programs(id, account_id)
  select 'sample-' || right(user_id::text,1),public_id from public.accounts
  where right(user_id::text,1) in ('4','5');

-- Independent registry on the beta referee, using the same sign-in.
insert into game_beta.programs(id, account_id)
  select 'program-9',account_id from game.programs where id='sample-4';

-- The previous binary keeps its original SQL during overlap. The session
-- login can report only its own slot and cannot promote or inspect tickets.
begin;
select game_beta.prepare_release(1),game_beta.prepare_release(2);
update game_beta.deployments set machine=lpad(slot::text,14,'0'),
  front=case when slot=2 then 1 end,asleep=slot=2;
set local role tcggym_beta_referee;
set local tcggym.slot='1';
do $$
begin
  assert game_beta.pulse()='warming';
  assert game_beta.destination(null)='00000000000000';
  assert not has_function_privilege(current_user,'game_beta.promote(integer,integer)','execute');
  assert not has_function_privilege(current_user,'game_beta.hold(integer,boolean)','execute');
  assert not has_function_privilege(current_user,'game_beta.discard(integer)','execute');
  assert not has_table_privilege(current_user,'game_beta.reservations','select,insert,update,delete');
  assert not has_table_privilege(current_user,'game_beta.deployments','insert,update,delete');
end $$;
reset role;
select game_beta.promote(0,1);
set local role tcggym_beta_referee;
do $$
begin
  assert game_beta.report(0,true,false)='active';
  assert game_beta.reserve('waiting','other',null,1,0,1,true) is null;
  assert game_beta.reserve('mixed','other',null,1,1,1,true)='local';
  assert game_beta.reserve('first','test',null,1,0,0,true)='00000000000002';
  assert game_beta.reserve('second','other',null,1,0,0,true) is null;
  assert not game_beta.ticket('first','test','room');
end $$;
set local tcggym.slot='2';
do $$
begin
  assert game_beta.report(0,true,true)='helper';
  assert not game_beta.ticket('first','other','room');
  assert game_beta.ticket('first','test','room');
  assert not game_beta.ticket('first','test','room');
end $$;
set local tcggym.slot='1';
do $$
begin
  assert not game_beta.failed('00000000000002','other','first');
  assert not game_beta.failed('00000000000002','test','wrong');
  assert game_beta.failed('00000000000002','test','first');
  assert not game_beta.failed('00000000000002','test','first');
end $$;
set local tcggym.slot='2';
do $$
begin
  assert not game_beta.ticket('first','test',null);
  begin
    insert into game_beta.matches(id,has_program_seat,setup,revision)
      values('AAAAAAAAAAAA',false,'{"members":[null,null]}',0);
    raise exception 'Helper accepted a cancelled reservation';
  exception when serialization_failure then null;
  end;
  assert game_beta.report(0,true,true)='sleep';
end $$;
reset role;
do $$
declare person text := (select public_id from public.accounts limit 1);
begin
  perform game_beta.report(0,true,false);
  insert into game_beta.reservations(ticket,slot,account,pairing,claimed,expires)
    values('late',2,person,'AAAAAAAAAAAA',true,now()-interval '1 second');
  begin
    insert into game_beta.matches(id,player0,has_program_seat,setup,revision)
      values('AAAAAAAAAAAA',person,false,'{"members":[{},null]}',0);
    raise exception 'Helper accepted an expired ticket';
  exception when serialization_failure then null;
  end;
  update game_beta.reservations set expires=clock_timestamp()+interval '12 seconds';
  perform game_beta.hold(1,true);
  assert (select bool_and(hold_until=now()+interval '15 minutes') from game_beta.deployments where slot in (1,2));
  begin
    insert into game_beta.matches(id,player0,has_program_seat,setup,revision)
      values('AAAAAAAAAAAA',person,false,'{"members":[{},null]}',0);
    raise exception 'A hold allowed a new room from an in-flight ticket';
  exception when serialization_failure then null;
  end;
  perform game_beta.hold(1,false);
  insert into game_beta.matches(id,player0,has_program_seat,setup,revision)
    values('AAAAAAAAAAAA',person,false,'{"members":[{},null]}',0);
  assert not exists(select from game_beta.reservations);
end $$;
select game_beta.prepare_release(3);
select game_beta.discard(3);
do $$
begin
  assert (select phase='retired' and discarded from game_beta.deployments where slot=3);
  begin
    perform game_beta.discard(1);
    raise check_violation;
  exception when raise_exception then null;
  end;
end $$;
rollback;

-- A pre-fleet front still uses pulse(), and does not know the join error.
begin;
select game.prepare_release(1);
update game.deployments set machine='00000000000001' where slot=1;
set local tcggym.slot='1';
select game.pulse();
select game.promote(0,1);
do $$
declare who text := (select public_id from public.accounts where public_id not in (select account_id from game.programs) limit 1);
begin
  assert who is not null;
  insert into game.matches(id,player0,has_program_seat,setup,revision)
    select repeat(chr(65+i),12),case when i<3 then who end,false,'{"members":[{},null]}',0
    from generate_series(0,3) i;
  update game.matches set player1=who where id='DDDDDDDDDDDD';
  update game.matches set player1=null where id='DDDDDDDDDDDD';
  perform game.report(4,true,false);
  begin
    update game.matches set player1=who where id='DDDDDDDDDDDD';
    raise exception 'Expected a fleet join limit';
  exception when sqlstate 'P0429' then null;
  end;
  update game.deployments set phase='warming' where slot=1;
  begin
    perform game.discard(1);
    raise check_violation;
  exception when raise_exception then null;
  end;
end $$;
rollback;
