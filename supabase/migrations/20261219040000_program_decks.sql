-- Public app recommendations are scoped to one referee, app registration and
-- exact manifest. No player lists or invitations are copied into these tables.
create table game.program_decks (
  program_id text not null references game.programs(id) on delete cascade,
  publisher text not null references public.accounts(public_id) on delete cascade,
  manifest jsonb not null check (jsonb_typeof(manifest) = 'object'),
  decks jsonb not null check (jsonb_typeof(decks) = 'array' and jsonb_array_length(decks) <= 32),
  primary key(program_id,manifest)
);
create table game_beta.program_decks (like game.program_decks including all);
alter table game_beta.program_decks
  add foreign key (program_id) references game_beta.programs(id) on delete cascade,
  add foreign key (publisher) references public.accounts(public_id) on delete cascade;
revoke all on game.program_decks, game_beta.program_decks
  from public, anon, authenticated, service_role, tcggym_statistics;
alter table game.program_decks enable row level security;
alter table game_beta.program_decks enable row level security;
create policy referee_program_decks on game.program_decks to tcggym_referee using (true) with check (true);
create policy beta_referee_program_decks on game_beta.program_decks to tcggym_beta_referee using (true) with check (true);
grant select, insert, update(publisher,decks) on game.program_decks to tcggym_referee;
grant select, insert, update(publisher,decks) on game_beta.program_decks to tcggym_beta_referee;
