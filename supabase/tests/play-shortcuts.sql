-- After local seed. Never run against a live project.
begin;
set local plpgsql.check_asserts = on;
insert into auth.sessions(id, user_id) select user_id, user_id from public.accounts;
select set_config('test.other_owner', (select public_id from public.accounts
  where user_id = '00000000-0000-4000-8000-000000000002'), true);

set local role anon;
do $$
begin
  assert not has_table_privilege('public.play_shortcuts', 'SELECT');
  assert not has_function_privilege('public.sync_play_shortcuts(text,text,boolean)', 'EXECUTE');
end;
$$;

set local role authenticated;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000001","session_id":"00000000-0000-4000-8000-000000000001","amr":[{"method":"otp"}]}';
do $$
declare owner text := public.account_status()->>'public_id';
begin
  assert public.sync_play_shortcuts(owner, null, null) = '{}';
  assert public.sync_play_shortcuts(owner, 'club-table', true) = '{club-table}';
  assert public.sync_play_shortcuts(owner, 'club-table', true) = '{club-table}';
  begin
    perform public.sync_play_shortcuts(owner, 'built-in', true);
    raise exception 'Bundled listing saved';
  exception when check_violation then null;
  end;
  begin
    perform public.sync_play_shortcuts(current_setting('test.other_owner'), 'club-table', false);
    raise exception 'Account guard bypassed';
  exception when insufficient_privilege then null;
  end;
  begin
    insert into public.play_shortcuts values ('00000000-0000-4000-8000-000000000002', 'club-table');
    raise exception 'Another account was modified';
  exception when insufficient_privilege then null;
  end;
end;
$$;

set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000002","amr":[{"method":"oauth"}]}';
do $$
declare owner text := public.account_status()->>'public_id';
begin
  assert public.sync_play_shortcuts(owner, null, null) = '{}';
  delete from public.play_shortcuts where listing_id = 'club-table';
  assert not found;
  assert public.sync_play_shortcuts(owner, 'club-event', true) = '{club-event}';
end;
$$;

set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000001","session_id":"00000000-0000-4000-8000-000000000001","amr":[{"method":"otp"}]}';
do $$
declare owner text := public.account_status()->>'public_id';
begin
  assert public.sync_play_shortcuts(owner, null, null) = '{club-table}';
  assert public.sync_play_shortcuts(owner, 'club-table', false) = '{}';
  assert public.sync_play_shortcuts(owner, 'club-table', false) = '{}';
  perform set_config('test.first_owner', owner, true);
end;
$$;

reset role;
delete from auth.sessions where id = '00000000-0000-4000-8000-000000000001';
set local role authenticated;
do $$
begin
  begin
    perform public.sync_play_shortcuts(current_setting('test.first_owner'), 'club-table', true);
    raise exception 'Revoked session wrote a shortcut';
  exception when insufficient_privilege then null;
  end;
end;
$$;

rollback;
