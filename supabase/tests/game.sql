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
  assert not has_table_privilege(current_user,'game_beta.reservations','select,insert,update,delete');
  assert not has_table_privilege(current_user,'game_beta.deployments','insert,update,delete');
end $$;
reset role;
select game_beta.promote(0,1);
set local role tcggym_beta_referee;
do $$
begin
  assert game_beta.report(0,true,false)='active';
  assert game_beta.reserve('first','test',null,1,false)='00000000000002';
  assert game_beta.reserve('second','test',null,1,false) is null;
  assert not game_beta.ticket('first','test','room');
end $$;
set local tcggym.slot='2';
do $$
begin
  assert game_beta.report(0,true,true)='helper';
  assert not game_beta.ticket('first','other','room');
  assert game_beta.ticket('first','test','room');
  assert not game_beta.ticket('first','test','room');
  assert game_beta.ticket('first','test',null);
  assert game_beta.report(0,true,true)='sleep';
end $$;
rollback;
