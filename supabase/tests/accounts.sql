-- After local seed. Never run against a live project.
begin;
set local plpgsql.check_asserts = on;
insert into auth.sessions(id, user_id) select user_id, user_id from public.accounts;
do $$
begin
  assert (select count(distinct ident) = 4 from (
    select public_id ident from public.accounts union all
    select dashboard_id from tcggym_private.internal_ids) ids);
  assert not exists (select from pg_class c join pg_namespace n on n.oid = c.relnamespace
    where n.nspname in ('public','tcggym_private') and c.relkind = 'r' and not c.relrowsecurity);
end;
$$;
set local role supabase_auth_admin;
do $$
begin
  assert public.passwordless_tokens('{"authentication_method":"password"}') @> '{"error":{"http_code":403}}';
  assert public.passwordless_tokens('{"authentication_method":"otp","claims":{"a":1}}') = '{"claims":{"a":1}}'::jsonb;
end;
$$;
set local role anon;
do $$
begin
  begin
    perform public.account_status();
    raise exception 'anonymous access';
  exception when insufficient_privilege then null;
  end;
  begin
    perform public.claim_card_link();
    raise exception 'anonymous card link';
  exception when insufficient_privilege then null;
  end;
  begin
    perform public.accept_card_notice('card-notice-1', true);
    raise exception 'anonymous card notice';
  exception when insufficient_privilege then null;
  end;
end;
$$;
set local role authenticated;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000001","session_id":"00000000-0000-4000-8000-000000000001","amr":[{"method":"otp"}]}';
do $$
begin
  assert (select count(*) = 1 from public.accounts);
  assert public.account_status() @> '{"community_stats":true}';
  perform public.set_community_stats(false);
  assert public.account_status() @> '{"community_stats":false}';
  assert not has_column_privilege('authenticated','public.accounts','community_stats_since','UPDATE');
  assert not has_function_privilege('anon','public.set_community_stats(boolean)','EXECUTE');
  assert public.account_status() @> '{"invited":true,"accepted":false,"online":false,"one_piece":false}';
  begin
    perform * from tcggym_private.identity_key;
    raise exception 'private key visible';
  exception when insufficient_privilege then null;
  end;
  begin
    delete from public.invitations;
    raise exception 'player write';
  exception when insufficient_privilege then null;
  end;
  begin
    perform public.accept_agreement('old','privacy-draft-1',true);
    raise exception 'stale terms allowed' using errcode = '22000';
  exception when raise_exception then null;
  end;
  begin
    perform public.accept_agreement('terms-draft-1','privacy-draft-1',false);
    raise exception 'unchecked age allowed' using errcode = '22000';
  exception when raise_exception then null;
  end;
  begin
    perform public.accept_agreement('terms-draft-1','old',true);
    raise exception 'stale privacy allowed' using errcode = '22000';
  exception when raise_exception then null;
  end;
  perform public.accept_agreement('terms-draft-1','privacy-draft-1',true);
  perform public.accept_agreement('terms-draft-1','privacy-draft-1',true);
  assert (select count(*) = 1 from public.acceptances);
  assert public.account_status() @> '{"online":true,"one_piece":true,"community_stats":false}';
end;
$$;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000002","amr":[{"method":"oauth"}]}';
do $$
begin
  assert public.account_status() @> '{"community_stats":true}';
  assert not exists (select from public.acceptances);
  -- Without the current agreement the card download is refused and nothing is counted.
  assert public.claim_card_link() = '{"one_piece":false}'::jsonb;
  perform public.accept_agreement('terms-draft-1','privacy-draft-1',true);
  -- Open online play and open cards: no invitation or grant needed.
  assert public.account_status() @> '{"accepted":true,"invited":false,"blocked":false,"online":true,"one_piece":true}';
  -- The card notice: without the current version no link is issued or counted.
  assert public.account_status() @> '{"card_notice":false}';
  assert public.claim_card_link() = '{"one_piece":true,"card_notice":false}'::jsonb;
  assert public.claim_card_link() = '{"one_piece":true,"card_notice":false}'::jsonb;
  begin
    perform public.accept_card_notice('card-notice-1', false);
    raise exception 'unticked card notice allowed' using errcode = '22000';
  exception when raise_exception then null;
  end;
  begin
    perform public.accept_card_notice('card-notice-0', true);
    raise exception 'stale card notice allowed' using errcode = '22000';
  exception when raise_exception then null;
  end;
  begin
    insert into public.card_notice_acceptances(user_id, notice_version)
      values ('00000000-0000-4000-8000-000000000002', 'card-notice-1');
    raise exception 'direct card notice write';
  exception when insufficient_privilege then null;
  end;
  assert not exists (select from public.card_notice_acceptances);
  perform public.accept_card_notice('card-notice-1', true);
  perform public.accept_card_notice('card-notice-1', true);
  -- One row, with a timestamp, visible only to its own account.
  assert (select count(*) = 1 and bool_and(accepted_at is not null and notice_version = 'card-notice-1')
          from public.card_notice_acceptances);
  assert public.account_status() @> '{"card_notice":true,"one_piece":true}';
  assert public.claim_card_link() = jsonb_build_object('one_piece', true, 'card_notice', true,
    'limited', false, 'public_id', public.account_status()->>'public_id');
  begin
    perform * from tcggym_private.card_links;
    raise exception 'card counter visible';
  exception when insufficient_privilege then null;
  end;
end;
$$;
reset role;
do $$begin
  -- Refused claims weren't counted, and another account's acceptance stays hidden.
  assert (select count(*) = 1 from public.card_notice_acceptances);
  assert (select issued = 1 from tcggym_private.card_links);
end$$;
set local role authenticated;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000001","session_id":"00000000-0000-4000-8000-000000000001","amr":[{"method":"otp"}]}';
do $$begin
  assert not exists (select from public.card_notice_acceptances);
  assert public.account_status() @> '{"one_piece":true,"card_notice":false}';
  assert public.claim_card_link() = '{"one_piece":true,"card_notice":false}'::jsonb;
end$$;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000002","amr":[{"method":"oauth"}]}';
reset role;
-- A new notice version asks again; the earlier acceptance stays as evidence.
create or replace function tcggym_private.current_card_notice(v text) returns boolean
language sql immutable set search_path = '' as $f$ select v = 'card-notice-2' $f$;
set local role authenticated;
do $$begin
  assert public.account_status() @> '{"one_piece":true,"card_notice":false}';
  assert public.claim_card_link() = '{"one_piece":true,"card_notice":false}'::jsonb;
  begin
    perform public.accept_card_notice('card-notice-1', true);
    raise exception 'old card notice allowed' using errcode = '22000';
  exception when raise_exception then null;
  end;
  perform public.accept_card_notice('card-notice-2', true);
  assert public.account_status() @> '{"card_notice":true}';
  assert (select count(*) = 2 from public.card_notice_acceptances);
end$$;
reset role;
create or replace function tcggym_private.current_card_notice(v text) returns boolean
language sql immutable set search_path = '' as $f$ select v = 'card-notice-1' $f$;
-- The daily cap: 10 links per account per UTC day, counting the one above.
do $$begin
  assert (select issued = 1 from tcggym_private.card_links
          where user_id = '00000000-0000-4000-8000-000000000002');
end$$;
set local role authenticated;
do $$begin
  for n in 2..10 loop
    assert public.claim_card_link() @> '{"one_piece":true,"card_notice":true,"limited":false}';
  end loop;
  assert public.claim_card_link() = '{"one_piece":true,"card_notice":true,"limited":true}'::jsonb;
  assert public.claim_card_link() = '{"one_piece":true,"card_notice":true,"limited":true}'::jsonb;
end$$;
reset role;
do $$begin
  assert (select issued = 10 from tcggym_private.card_links
          where user_id = '00000000-0000-4000-8000-000000000002');
  -- Another account keeps its own allowance.
  assert not exists (select from tcggym_private.card_links
                     where user_id = '00000000-0000-4000-8000-000000000001');
end$$;
-- A new day starts a fresh count and drops the old row.
update tcggym_private.card_links set day = day - 1;
set local role authenticated;
do $$begin assert public.claim_card_link() @> '{"one_piece":true,"card_notice":true,"limited":false}'; end$$;
reset role;
do $$begin
  assert (select count(*) = 1 and min(issued) = 1 from tcggym_private.card_links);
end$$;
-- A blocked account is refused, even one holding an invitation and a grant.
insert into public.invitations(user_id) values ('00000000-0000-4000-8000-000000000002');
insert into public.one_piece_access(user_id) values ('00000000-0000-4000-8000-000000000002');
insert into tcggym_private.blocked_accounts(user_id) values ('00000000-0000-4000-8000-000000000002');
set local role authenticated;
do $$begin
  assert public.account_status() @> '{"invited":true,"blocked":true,"online":false,"one_piece":false}';
  assert public.claim_card_link() = '{"one_piece":false}'::jsonb;
  begin
    perform * from tcggym_private.blocked_accounts;
    raise exception 'block list visible';
  exception when insufficient_privilege then null;
  end;
end$$;
reset role;
delete from tcggym_private.blocked_accounts;
update auth.users set banned_until = now() + interval '1 day' where id = '00000000-0000-4000-8000-000000000002';
set local role authenticated;
do $$begin
  assert public.account_status() @> '{"blocked":true,"online":false,"one_piece":false}';
  assert public.claim_card_link() = '{"one_piece":false}'::jsonb;
end$$;
reset role;
update auth.users set banned_until = now() - interval '1 day' where id = '00000000-0000-4000-8000-000000000002';
set local role authenticated;
do $$begin assert public.account_status() @> '{"blocked":false,"online":true,"one_piece":true}'; end$$;
reset role;
-- Invitations and grants are kept but no longer change card access.
delete from public.one_piece_access;
set local role authenticated;
do $$begin assert public.account_status() @> '{"invited":true,"online":true,"one_piece":true}'; end$$;
reset role;
delete from public.invitations;
set local role authenticated;
do $$begin
  assert public.account_status() @> '{"invited":false,"online":true,"one_piece":true}';
  assert public.claim_card_link() @> '{"one_piece":true,"card_notice":true,"limited":false}';
end$$;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000002","amr":[{"method":"password"}]}';
do $$begin
  assert public.account_status() is null;
  assert public.claim_card_link() is null;
end$$;
reset role;
delete from auth.sessions;
set local role authenticated;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000002","amr":[{"method":"otp"}]}';
do $$begin
  assert public.account_status() is null;
  assert public.claim_card_link() is null;
end$$;
reset role;
-- Exercise both the hard cap and automatic promotion of an approved account.
delete from public.invitations;
insert into auth.users (id) select md5('wave-'||n)::uuid from generate_series(1,52) n;
insert into public.invitations(user_id) select md5('wave-'||n)::uuid from generate_series(1,52) n order by n;
do $$begin
  assert (select count(*)=50 from public.invitations);
  assert (select count(*)=2 from tcggym_private.invite_queue);
  assert not exists(select from public.invitations where user_id=md5('wave-51')::uuid);
  -- PGlite can give both inserts the same clock tick. Make the FIFO
  -- fixture unambiguous instead of relying on UUID tie-breaking.
  update tcggym_private.invite_queue set joined_at=joined_at-interval '1 second'
    where user_id=md5('wave-51')::uuid;
  delete from public.invitations where user_id=md5('wave-1')::uuid;
  assert (select count(*)=50 from public.invitations);
  assert exists(select from public.invitations where user_id=md5('wave-51')::uuid);
  assert (select count(*)=1 from tcggym_private.invite_queue);
end$$;
rollback;
