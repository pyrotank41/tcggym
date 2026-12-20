-- Shared membership and totals only. Raw games stay in their referee's schema.
create schema session_hub;
revoke all on schema session_hub from public, anon, authenticated, service_role;
grant usage on schema session_hub to tcggym_referee, tcggym_beta_referee;

create table session_hub.sessions (
  id text primary key,
  created_at timestamptz not null default now(),
  closed_at timestamptz,
  player0 text references public.accounts(public_id) on delete set null,
  player1 text references public.accounts(public_id) on delete set null,
  name0 text,
  name1 text,
  score0 integer not null default 0 check (score0 >= 0),
  score1 integer not null default 0 check (score1 >= 0),
  check (player0 <> player1)
);
create index session_history0 on session_hub.sessions(player0, created_at desc);
create index session_history1 on session_hub.sessions(player1, created_at desc);
revoke all on session_hub.sessions from public, anon, authenticated, service_role;
alter table session_hub.sessions enable row level security;
create policy read_sessions on session_hub.sessions for select
  to tcggym_referee, tcggym_beta_referee using (true);
grant select (id,created_at,closed_at,player0,player1,name0,name1,score0,score1)
  on session_hub.sessions to tcggym_referee, tcggym_beta_referee;

alter table game.matches add column session_id text references session_hub.sessions(id) deferrable initially deferred;
alter table game.summaries add column session_id text references session_hub.sessions(id) deferrable initially deferred;
alter table game_beta.matches add column session_id text references session_hub.sessions(id) deferrable initially deferred;
alter table game_beta.summaries add column session_id text references session_hub.sessions(id) deferrable initially deferred;
create index session_games on game.summaries(session_id,finished_at) where session_id is not null;
create index beta_session_games on game_beta.summaries(session_id,finished_at) where session_id is not null;
grant select(session_id) on game.summaries to tcggym_referee;
grant select(session_id) on game_beta.summaries to tcggym_beta_referee;

-- No decks, raw credentials or gameplay in the shared directory.
alter table session_hub.sessions
  add column match_id text,
  add column generation bigint not null default 0,
  add column program_id text,
  add column beta boolean not null default false,
  add column phase text not null default 'closed' check (phase in ('waiting','playing','between','closed')),
  add column setup jsonb not null default '{}',
  add column proofs jsonb not null default '[]',
  add column previous_id text,
  add column previous_proofs jsonb,
  add column transfer text,
  add column offer jsonb,
  add column offer_until timestamptz,
  add column idle_until timestamptz,
  add column hard_until timestamptz,
  add column ending text,
  add column game_count integer not null default 0,
  add column content_version integer not null default 0,
  add column messages jsonb not null default '[]',
  add column games jsonb not null default '[]';
create unique index active_session_game on session_hub.sessions(match_id);
create index prior_session_game on session_hub.sessions(previous_id) where previous_id is not null;
create index idle_sessions on session_hub.sessions(idle_until) where closed_at is null;
grant select on session_hub.sessions to tcggym_referee, tcggym_beta_referee;
create policy session_actions on session_hub.sessions for update
  to tcggym_referee, tcggym_beta_referee using (true) with check (true);
grant update(offer,offer_until,idle_until,closed_at,phase,ending,messages,content_version)
  on session_hub.sessions to tcggym_referee, tcggym_beta_referee;

create table session_hub.claims (
  account text primary key references public.accounts(public_id) on delete cascade,
  visit text not null
);
create index visit_members on session_hub.claims(visit);
revoke all on session_hub.claims from public, anon, authenticated, service_role;
alter table session_hub.claims enable row level security;

-- The proposing player's private list lives only on the selected referee.
create table game.proposals (
  session_id text primary key references session_hub.sessions(id),
  offer_id text not null, deck jsonb not null, program_deck jsonb, expires_at timestamptz not null
);
create table game_beta.proposals (like game.proposals including all);
alter table game_beta.proposals add foreign key (session_id) references session_hub.sessions(id) deferrable initially deferred;
alter table game.proposals enable row level security;
alter table game_beta.proposals enable row level security;
revoke all on game.proposals,game_beta.proposals from public,anon,authenticated,service_role;
create policy proposals on game.proposals to tcggym_referee using(true) with check(true);
create policy beta_proposals on game_beta.proposals to tcggym_beta_referee using(true) with check(true);
grant select,insert,update,delete on game.proposals to tcggym_referee;
grant select,insert,update,delete on game_beta.proposals to tcggym_beta_referee;

create function session_hub.release_claims() returns trigger
language plpgsql security definer set search_path=pg_catalog as $$
begin
  if new.closed_at is not null then
    delete from session_hub.claims where visit=new.id;
    new.offer:=null;
    new.messages:='[]';
    new.content_version:=old.content_version+1;
    new.offer_until:=null;
    new.phase:='closed';
    new.idle_until:=null;
  end if;
  if new.player0 is null then new.name0:=null; end if;
  if new.player1 is null then new.name1:=null; end if;
  return new;
end$$;
create trigger release_claims before update of closed_at,player0,player1 on session_hub.sessions
  for each row execute function session_hub.release_claims();

-- A primary key, not a count followed by an insert, arbitrates competing
-- admissions on different referees. A failed room commit loses its claim too.
create function session_hub.sync_match() returns trigger
language plpgsql security definer set search_path=pg_catalog as $$
declare
  m jsonb := convert_from(new.setup,'UTF8')::jsonb;
  sid text := m->>'session_id';
  visit_id text := coalesce(sid,tg_table_schema || '/' || new.id);
  beta_game boolean := tg_table_schema='game_beta';
  opts jsonb := jsonb_build_object('manifest',m->'manifest','timer',m#>'{clock,view,timer}',
    'post_game_reveal',m->'post_game_reveal','rewind',coalesce(m->'rewind','false'::jsonb),
    'rewind_limit',coalesce(m->'rewind_limit',case when m->>'rewind'='true' then '2'::jsonb else '0'::jsonb end));
  keys jsonb := jsonb_build_array(m#>'{members,0,digest}',m#>'{members,1,digest}');
  who text;
  idx integer;
  prev session_hub.sessions%rowtype;
begin
  if sid is null and current_setting('tcggym.sessions',true) is distinct from 'on' then
    return null;
  end if;
  if tg_op='UPDATE' and old.session_id is not null and old.session_id is distinct from sid then
    if old.started_at is not null or sid is not null then raise check_violation; end if;
    update session_hub.sessions set closed_at=now(),ending='legacy'
      where id=old.session_id and match_id=new.id and phase='waiting';
    if not found then raise exception using errcode='P0409'; end if;
  end if;
  if new.abandoned_at is not null then
    update session_hub.sessions set closed_at=now(),ending=coalesce(m->>'departure','idle')
      where id=sid and match_id=new.id and phase='waiting';
    -- Closing an old lobby after a channel change must not free the active claim.
    if sid is null then delete from session_hub.claims where visit=visit_id; end if;
    return null;
  end if;
  if sid is not null then
    if new.has_program_seat and coalesce(m#>>'{target,id}',m#>>'{members,1,program_id}') is null
      then raise check_violation; end if;
    if tg_op='INSERT' and sid=new.id then
      insert into session_hub.sessions(id,player0,name0,match_id,beta,phase,setup,proofs,idle_until,program_id,generation)
        values(sid,new.player0,m#>>'{names,0}',new.id,beta_game,'waiting',opts,keys,now()+interval '10 min',
          m#>>'{target,id}',(m->>'generation')::bigint);
    elsif tg_op='INSERT' and m->>'edited_from' is not null then
      update session_hub.sessions set match_id=new.id,beta=beta_game,setup=opts,proofs=keys,
        generation=(m->>'generation')::bigint,idle_until=now()+interval '10 min'
        where id=sid and match_id=m->>'edited_from' and phase='waiting' and player1 is null
          and player0=new.player0 and program_id is null and proofs=keys and generation+1=(m->>'generation')::bigint;
      if not found then raise exception using errcode='P0409'; end if;
    elsif tg_op='INSERT' then
      -- Consume exactly one proposal together with the new game. A cancelled,
      -- expired or already accepted offer can never deal another match.
      select * into strict prev from session_hub.sessions where id=sid for update;
      if prev.phase<>'between' or prev.idle_until<=clock_timestamp()
        or prev.offer_until<=clock_timestamp() or prev.offer is null
        or prev.offer->>'id' is distinct from m->>'accepted_offer'
        or prev.offer#>>'{reply,state}'='declined'
        or prev.program_id is distinct from m#>>'{members,1,program_id}'
        or prev.offer->'setup' is distinct from opts
        or (prev.offer->>'beta')::boolean is distinct from beta_game
        or prev.player0 is distinct from new.player0 or prev.player1 is distinct from new.player1
        or new.seed is null then raise exception using errcode='P0409'; end if;
      update session_hub.sessions set previous_id=match_id,previous_proofs=proofs,
        transfer=prev.offer->>'nonce',match_id=new.id,beta=beta_game,phase='playing',setup=opts,
        proofs=keys,offer=null,offer_until=null,idle_until=null,hard_until=null where id=sid;
      if beta_game then delete from game_beta.proposals where session_id=sid;
      else delete from game.proposals where session_id=sid; end if;
    elsif old.finished_at is not null then
      -- A seat handoff invalidates the old proof, including pending offers.
      update session_hub.sessions set proofs=keys,offer=null,offer_until=null
        where id=sid and match_id=new.id and phase='between';
      return null;
    elsif new.finished_at is not null then
      update session_hub.sessions set phase='between', proofs=keys,
        score0=score0+(case when new.result->>'winner'='0' then 1 else 0 end),
        score1=score1+(case when new.result->>'winner'='1' then 1 else 0 end),
        game_count=game_count+1,content_version=content_version+1,
        games=jsonb_build_array(jsonb_build_object('code',new.id,'beta',beta_game,
          'winner',new.result->'winner','reason',coalesce(new.result#>>'{reason,kind}',new.result->>'reason','finished'),'setup',opts))
          || (games - 19),
        idle_until=now()+interval '10 min',hard_until=now()+interval '1 hour',
        closed_at=case when new.result->>'reason'='abandoned' then now() end,
        ending=case when new.result->>'reason'='abandoned' then 'left' end
        where id=sid and match_id=new.id and phase='playing';
      if not found then raise check_violation; end if;
      return null;
    elsif old.started_at is null then
      update session_hub.sessions set player1=new.player1,name1=m#>>'{names,1}',proofs=keys,
        setup=opts,generation=(m->>'generation')::bigint,phase=case when new.seed is null then 'waiting' else 'playing' end,
        idle_until=case when new.seed is null then now()+interval '10 min' end
        where id=sid and match_id=new.id and phase='waiting';
      if not found then raise exception using errcode='P0409'; end if;
    else return null;
    end if;
  elsif new.finished_at is not null then
    delete from session_hub.claims where visit=visit_id;
    return null;
  end if;
  if tg_op='INSERT' or new.player0 is distinct from old.player0 or new.player1 is distinct from old.player1
     or new.session_id is distinct from old.session_id then
    delete from session_hub.claims where visit=visit_id and
      account is distinct from new.player0 and account is distinct from new.player1;
    for idx in 0..1 loop
      who:=case idx when 0 then new.player0 else new.player1 end;
      if who is null or m->'members'->idx->>'program_id' is not null then continue; end if;
      insert into session_hub.claims(account,visit) values(who,visit_id)
        on conflict(account) do nothing;
      if not found and not exists(select from session_hub.claims where account=who and visit=visit_id)
        then raise exception using errcode='P0423'; end if;
    end loop;
  end if;
  return null;
end$$;

-- Before triggers only assign the link. AFTER triggers run on the actual
-- operation (the writer uses INSERT ... ON CONFLICT UPDATE).
create function session_hub.link_match() returns trigger
language plpgsql set search_path=pg_catalog as $$
begin
  new.session_id:=convert_from(new.setup,'UTF8')::jsonb->>'session_id';
  return new;
end$$;
create trigger link_session before insert or update of setup on game.matches
  for each row execute function session_hub.link_match();
create trigger link_session before insert or update of setup on game_beta.matches
  for each row execute function session_hub.link_match();
create trigger sync_session after insert or update of player0,player1,seed,finished_at,abandoned_at on game.matches
  for each row execute function session_hub.sync_match();
create trigger sync_session after insert or update of player0,player1,seed,finished_at,abandoned_at on game_beta.matches
  for each row execute function session_hub.sync_match();
create trigger rotate_session after update of setup on game.matches
  for each row when (old.finished_at is not null) execute function session_hub.sync_match();
create trigger rotate_session after update of setup on game_beta.matches
  for each row when (old.finished_at is not null) execute function session_hub.sync_match();
revoke all on all functions in schema session_hub from public,anon,authenticated,service_role;
