-- Disposable cluster only. Match the tiny auth surface used by check.mjs.
create schema extensions;
create role supabase_auth_admin;
create role service_role;
create role anon;
create role authenticated;
create schema auth;
create table auth.users (
  id uuid primary key, aud text, role text, email text,
  email_confirmed_at timestamptz, created_at timestamptz, updated_at timestamptz,
  banned_until timestamptz
);
create table auth.sessions (id uuid primary key, user_id uuid not null references auth.users, not_after timestamptz);
create function auth.jwt() returns jsonb language sql stable as $$
  select current_setting('request.jwt.claims', true)::jsonb
$$;
create function auth.uid() returns uuid language sql stable as $$
  select (auth.jwt()->>'sub')::uuid
$$;
