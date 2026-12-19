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
