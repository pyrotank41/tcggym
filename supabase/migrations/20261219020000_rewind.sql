-- Private history includes practice. Never infer consent from whether anyone asked.
-- Both schemas keep the count after the private game expires.

alter table game.summaries
  add column rewind_enabled boolean not null default false,
  add column rewound smallint not null default 0,
  add constraint valid_rewind_count check (rewound >= 0 and (rewind_enabled or rewound=0));
grant select (rewind_enabled,rewound) on game.summaries to tcggym_referee;

create or replace view game.history with (security_invoker=true) as
select s.match_id, s.player0, s.player1, s.has_program_seat, s.result, s.finished_at,
       exists(select from game.matches m where m.id=s.match_id and m.expires_at > now()) as replay_available,
       s.manifest->>'pack' as pack, s.rewind_enabled, s.rewound
from game.summaries s
union all
select m.id, m.player0, m.player1, m.has_program_seat, m.result, m.finished_at, m.expires_at > now(),
       convert_from(m.setup,'UTF8')::jsonb #>> '{manifest,pack}', false, 0::smallint
from game.matches m where m.finished_at is not null
  and not exists(select from game.summaries s where s.match_id=m.id);

alter table game_beta.summaries
  add column rewind_enabled boolean not null default false,
  add column rewound smallint not null default 0,
  add constraint valid_rewind_count check (rewound >= 0 and (rewind_enabled or rewound=0));
grant select (rewind_enabled,rewound) on game_beta.summaries to tcggym_beta_referee;

create or replace view game_beta.history with (security_invoker=true) as
select s.match_id, s.player0, s.player1, s.has_program_seat, s.result, s.finished_at,
       exists(select from game_beta.matches m where m.id=s.match_id and m.expires_at > now()) as replay_available,
       s.manifest->>'pack' as pack, s.rewind_enabled, s.rewound
from game_beta.summaries s
union all
select m.id, m.player0, m.player1, m.has_program_seat, m.result, m.finished_at, m.expires_at > now(),
       convert_from(m.setup,'UTF8')::jsonb #>> '{manifest,pack}', false, 0::smallint
from game_beta.matches m where m.finished_at is not null
  and not exists(select from game_beta.summaries s where s.match_id=m.id);

-- Apply both to trusted direct reads and to the security-barrier aggregate.
alter policy stats_summary on game.summaries using (not rewind_enabled);
create or replace view game.community_matchups with (security_barrier=true) as
select s.manifest->>'pack' as pack, s.manifest->>'format' as format,
       s.leaders->>0 as leader0, s.leaders->>1 as leader1,
       count(distinct s.match_id) as games,
       count(distinct p.id) as players,
       count(distinct s.match_id) filter (where s.result->>'winner'='0') as wins0,
       count(distinct s.match_id) filter (where s.result->>'winner'='1') as wins1
from game.summaries s
join public.accounts a on a.public_id=s.player0 and a.community_stats and s.started_at >= a.community_stats_since
join public.accounts b on b.public_id=s.player1 and b.community_stats and s.started_at >= b.community_stats_since
cross join lateral (values (s.player0), (s.player1)) p(id)
where not s.rewind_enabled and not s.has_program_seat and s.leaders->>0 is not null and s.leaders->>1 is not null
group by 1,2,3,4
having count(distinct s.match_id) >= 50 and count(distinct p.id) >= 10;
