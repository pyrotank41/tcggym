-- Durable, public facts only. Opponent leaders must come from visible cards,
-- never from the two private recipes in summaries.leaders or summaries.decks.
alter table game.summaries add column public_facts jsonb;
alter table game_beta.summaries add column public_facts jsonb;

-- Both channels use the existing history rules for finished matches, including
-- pre-summary rows and the original expiry even while a report is open.
create view tcggym_private.history_source as
select h.match_id,h.player0,h.player1,h.has_program_seat,h.result,h.finished_at,h.replay_available,h.pack,
       h.rewind_enabled, h.rewound,
       false as beta, s.session_id, s.manifest, s.timer, s.decks, s.leaders,
       s.turn_count, s.elapsed_ms, s.public_facts,
       case when s.match_id is null or (h.has_program_seat and s.public_facts is null)
         then (select convert_from(m.setup,'UTF8')::jsonb from game.matches m where m.id=h.match_id)
       end as legacy
from game.history h left join game.summaries s using (match_id)
union all
select h.match_id,h.player0,h.player1,h.has_program_seat,h.result,h.finished_at,h.replay_available,h.pack,
       h.rewind_enabled, h.rewound,
       true, s.session_id, s.manifest, s.timer, s.decks, s.leaders,
       s.turn_count, s.elapsed_ms, s.public_facts,
       case when s.match_id is null or (h.has_program_seat and s.public_facts is null)
         then (select convert_from(m.setup,'UTF8')::jsonb from game_beta.matches m where m.id=h.match_id)
       end
from game_beta.history h left join game_beta.summaries s using (match_id);
revoke all on tcggym_private.history_source from public,anon,authenticated,service_role;

-- An opponent key is scoped to this viewer and pack. Neither a name nor
-- a supplied key authorizes a read. Never return play IDs, setup, chat,
-- an opponent recipe, or a session credential to the caller.
create function public.head_to_head(game_pack text, opponent_key text default null, before_key text default null)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  account jsonb := public.account_status();
  me text := account->>'public_id';
  answer jsonb;
begin
  if me is null or (account->>'online')::boolean is not true then
    raise insufficient_privilege using message = 'Sign in to view your games.';
  end if;
  with mine as (
    select h.*, case when h.player0=me then 0 else 1 end as seat,
           case when h.player0=me then h.player1 else h.player0 end as other,
           coalesce(h.manifest,h.legacy->'manifest') as version,
           coalesce((h.public_facts->>'app_seat')::int,(h.legacy->>'program_seat')::int) as app_seat
    from tcggym_private.history_source h
    where (h.player0=me or h.player1=me) and h.pack=game_pack
  ), games as materialized (
    select encode(extensions.hmac(convert_to(jsonb_build_array(
             'opponent:v1',me,game_pack,app,coalesce(other,s.id,channel||h.match_id)
           )::text,'UTF8'),k.secret,'sha256'),'hex') as opponent,
           app, case when other is null then null
                     when app then coalesce(h.public_facts->>'app_name',
                       h.legacy->'members'->app_seat->'program'->>'program_name')
                     when seat=0 then s.name1 else s.name0 end as name,
           case when app and other is not null then coalesce(h.public_facts->>'program_id',
             h.legacy->'members'->app_seat->>'program_id') end as program_id,
           coalesce('session-'||s.id,channel||h.match_id) as visit,
           h.finished_at, h.match_id, h.beta, coalesce(h.replay_available,false) as available,
           h.rewind_enabled or h.rewound>0 as practice, h.rewound,
           version->>'format' as format, version->>'pack_version' as version,
           h.timer, h.turn_count, h.elapsed_ms,
           h.leaders->>seat as own_leader, h.decks->seat as deck,
           h.public_facts->'leaders'->>(1-seat) as opponent_leader,
           coalesce(h.result#>>'{reason,kind}',h.result->>'reason') as reason,
           case when h.result->>'winner'=seat::text then 'win'
                when h.result->>'winner' is not null then 'loss'
                when h.result->>'comparison'='No result' then 'none' else 'draw' end as outcome
    from mine h
    cross join tcggym_private.identity_key k
    cross join lateral (select case when h.beta then 'beta-' else 'main-' end as channel,
      h.has_program_seat and h.app_seat is distinct from h.seat as app) labels
    left join session_hub.sessions s on s.id=h.session_id and s.player0=h.player0 and s.player1=h.player1
  ), opponents as (
    select opponent as key, app,
           (array_agg(name order by finished_at desc,match_id desc) filter (where nullif(name,'') is not null))[1] as name,
           (array_agg(program_id order by finished_at desc,match_id desc))[1] as program_id,
           max(finished_at) as latest, count(*) as games, count(distinct visit) as sessions,
           count(*) filter(where outcome='win') as wins, count(*) filter(where outcome='loss') as losses,
           count(*) filter(where outcome='draw') as draws, count(*) filter(where outcome='none') as unrated
    from games group by opponent,app
  ), people as (
    select * from opponents
    where before_key is null or (latest,key)<(select latest,key from opponents where key=before_key)
    order by latest desc,key desc limit 51
  ), selected as (
    select * from games where opponent=opponent_key
  ), records as (
    select dimension, label, count(*) as games,
           count(*) filter(where outcome='win') as wins, count(*) filter(where outcome='loss') as losses,
           count(*) filter(where outcome='draw') as draws, count(*) filter(where outcome='none') as unrated
    from selected cross join lateral (values
      ('format',to_jsonb(format)),
      ('deck',case when deck is not null and deck <> '{}'::jsonb then jsonb_build_object('cards',deck,'leader',own_leader) end),
      ('opponent',to_jsonb(opponent_leader))
    ) labels(dimension,label)
    where label is not null group by dimension,label
  ), visits as (
    select visit as key, max(finished_at) as latest, min(finished_at) as first_game,
           count(*) filter(where outcome='win') as wins, count(*) filter(where outcome='loss') as losses,
           count(*) filter(where outcome='draw') as draws, count(*) filter(where outcome='none') as unrated
    from selected group by visit
  ), recent as (
    select * from visits
    where before_key is null or (latest,key)<(select latest,key from visits where key=before_key)
    order by latest desc,key desc limit 21
  )
  select case when opponent_key is null then jsonb_build_object(
    'opponents',coalesce((select jsonb_agg(p order by latest desc,key desc) from
      (select * from people order by latest desc,key desc limit 50) p),'[]'),
    'more',(select count(*)>50 from people))
  else jsonb_build_object(
    'opponent',(select to_jsonb(o) from opponents o where key=opponent_key),
    'records',coalesce((select jsonb_agg(r order by games desc,label) from records r),'[]'),
    'sessions',coalesce((select jsonb_agg(to_jsonb(v)||jsonb_build_object('games',(
      select jsonb_agg(jsonb_build_object(
        'code',match_id,'beta',beta,'practice',practice,'rewound',rewound,'replay_available',available,
        'finished_at',finished_at,'format',format,'version',version,'timer',timer,
        'turns',turn_count,'elapsed_ms',elapsed_ms,'own_leader',own_leader,
        'opponent_leader',opponent_leader,'reason',reason,'outcome',outcome
      ) order by finished_at,beta,match_id) from selected where visit=v.key
    )) order by latest desc,key desc) from
      (select * from recent order by latest desc,key desc limit 20) v),'[]'),
    'more',(select count(*)>20 from recent))
  end into answer;
  return answer;
end$$;
revoke all on function public.head_to_head(text,text,text) from public,anon,authenticated,service_role;
grant execute on function public.head_to_head(text,text,text) to authenticated;
