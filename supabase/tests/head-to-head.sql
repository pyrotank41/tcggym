-- Disposable account fixtures only.
begin;
set local plpgsql.check_asserts = on;
insert into auth.users(id) values ('00000000-0000-4000-8000-000000000003');
insert into auth.sessions(id,user_id) select user_id,user_id from public.accounts;
insert into public.acceptances(user_id,terms_version,privacy_version,age_13_confirmed)
  select user_id,'terms-draft-1','privacy-draft-1',true from public.accounts;
do $$
declare
  ids text[] := array(select public_id from public.accounts order by user_id);
begin
  insert into session_hub.sessions(id,player0,player1,name0,name1,score0,score1)
    values ('visit',ids[1],ids[2],'Aster','Mira',80,90);
  insert into game.summaries(match_id,player0,player1,has_program_seat,decks,leaders,result,
    turn_count,elapsed_ms,timer,manifest,started_at,finished_at,session_id,public_facts)
    values
    ('old',ids[2],ids[1],false,'[{"secret":1},{"mine":1}]','["private","own"]',
     '{"winner":null,"reason":"time ran out","comparison":"No result"}',1,0,'{}',
     '{"pack":"demo","format":"short"}',now()-interval '40 days',now()-interval '40 days',null,null),
    ('first',ids[1],ids[2],false,'[{"mine":1},{"secret":1}]','["own","private"]',
     '{"winner":0,"reason":"conceded"}',2,100,'{}','{"pack":"demo","format":"long"}',
     now()-interval '1 hour',now()-interval '1 hour','visit','{"leaders":["own","visible"]}'),
    ('app',ids[1],ids[2],true,'[{},{}]','[null,null]',
     '{"winner":null,"reason":{"kind":"loop"}}',2,100,'{}','{"pack":"demo"}',
     now()-interval '1 day',now()-interval '1 day',null,'{"app_seat":1,"app_name":"Sky","program_id":"sky-app"}');
  insert into game_beta.summaries(match_id,player0,player1,has_program_seat,decks,leaders,result,
    turn_count,elapsed_ms,timer,manifest,started_at,finished_at,session_id,public_facts,rewind_enabled,rewound)
    values ('first',ids[1],ids[2],false,'[{"mine":1},{"secret":1}]','["own","private"]',
     '{"winner":1,"reason":{"kind":"score"}}',5,900,'{}','{"pack":"demo","format":"short"}',
     now(),now(),'visit',null,true,1);
  -- Same finish time for every game exercises both cursor tie-breakers.
  insert into game.summaries(match_id,player0,player1,has_program_seat,decks,leaders,result,
    turn_count,elapsed_ms,timer,manifest,started_at,finished_at)
    select 'tied-'||n, ids[1], case when n<=21 then ids[2] end, false,
      '[{},{}]','[null,null]','{"winner":0,"reason":"game"}',1,0,'{}','{"pack":"cursor"}',now(),now()
    from generate_series(1,71) n;
  update game.summaries set rewind_enabled=true where match_id='first';
  assert not has_function_privilege('anon','public.head_to_head(text,text,text)','EXECUTE');
  assert not has_table_privilege('authenticated','tcggym_private.history_source','SELECT');
end$$;
set local role authenticated;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000001","session_id":"00000000-0000-4000-8000-000000000001","amr":[{"method":"otp"}]}';
do $$
declare
  people jsonb := public.head_to_head('demo');
  who text := people#>>'{opponents,0,key}';
  detail jsonb := public.head_to_head('demo',who);
begin
  assert people#>'{opponents,0}' @> '{"name":"Mira","wins":1,"losses":1,"unrated":1,"games":3,"sessions":2}';
  assert people#>'{opponents,1}' @> '{"name":"Sky","app":true,"program_id":"sky-app","draws":1}';
  assert people#>>'{opponents,0,program_id}' is null;
  assert detail#>'{sessions,0}' @> '{"wins":1,"losses":1}';
  assert detail#>'{sessions,0,games,0}' @> '{"beta":false,"practice":true,"rewound":0,"outcome":"win"}';
  assert detail#>'{sessions,0,games,1}' @> '{"beta":true,"practice":true,"rewound":1,"outcome":"loss"}';
  assert detail#>'{sessions,1,games,0}' @> '{"replay_available":false,"outcome":"none"}';
  assert detail->'records' @> '[{"dimension":"deck","label":{"cards":{"mine":1}},"games":3},
    {"dimension":"format","label":"short","games":2},{"dimension":"opponent","label":"visible","games":1}]';
  assert detail::text !~ 'private|secret|player0|player1|example.invalid';
  assert public.head_to_head('other') @> '{"opponents":[]}';
  assert public.head_to_head('demo',who,'session-visit')#>>'{sessions,0,key}'='main-old';
  perform set_config('test.viewer_key',who,true);
end$$;
do $$
declare
  people jsonb := public.head_to_head('cursor');
  older jsonb := public.head_to_head('cursor',null,people#>>'{opponents,49,key}');
  who text;
  detail jsonb;
  last_page jsonb;
begin
  assert people @> '{"more":true}' and jsonb_array_length(people->'opponents')=50;
  assert older @> '{"more":false}' and jsonb_array_length(older->'opponents')=1;
  assert not people->'opponents' @> (older->'opponents');
  select p->>'key' into strict who from jsonb_array_elements((people->'opponents')||(older->'opponents')) p
    where p->>'games'='21';
  detail := public.head_to_head('cursor',who);
  last_page := public.head_to_head('cursor',who,detail#>>'{sessions,19,key}');
  assert detail @> '{"more":true,"opponent":{"wins":21}}' and jsonb_array_length(detail->'sessions')=20;
  assert last_page @> '{"more":false,"opponent":{"wins":21}}' and jsonb_array_length(last_page->'sessions')=1;
  assert not detail->'sessions' @> (last_page->'sessions');
end$$;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000002","amr":[{"method":"otp"}]}';
do $$begin
  assert public.head_to_head('demo')#>>'{opponents,0,name}'='Aster';
  assert public.head_to_head('demo',current_setting('test.viewer_key')) @> '{"opponent":null,"sessions":[]}';
end$$;
set local request.jwt.claims = '{"sub":"00000000-0000-4000-8000-000000000003","session_id":"00000000-0000-4000-8000-000000000003","amr":[{"method":"otp"}]}';
do $$begin
  assert public.head_to_head('demo') @> '{"opponents":[]}';
  assert public.head_to_head('demo',current_setting('test.viewer_key')) @> '{"opponent":null,"sessions":[]}';
end$$;
reset role;
delete from auth.sessions;
set local role authenticated;
do $$begin
  perform public.head_to_head('demo');
  raise exception 'revoked session could read history';
exception when insufficient_privilege then null;
end$$;
rollback;
