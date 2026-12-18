// Run a fresh in-memory Postgres with only the Supabase Auth surface we use.
// See docs/ACCOUNTS.md for the disposable PGlite install and invocation.
import { readFileSync } from "node:fs";
import { PGlite } from "@electric-sql/pglite";
import { pgcrypto } from "@electric-sql/pglite/contrib/pgcrypto";

const files = process.argv.slice(2);
if (files.length < 3) throw new Error("Pass the migrations, seed and account tests in order.");
const db = new PGlite({ extensions: { pgcrypto } });
try {
  await db.exec(`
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
    create table auth.sessions (
      id uuid primary key, user_id uuid not null references auth.users, not_after timestamptz
    );
    create function auth.jwt() returns jsonb language sql stable as $$
      select current_setting('request.jwt.claims', true)::jsonb
    $$;
    create function auth.uid() returns uuid language sql stable as $$
      select (auth.jwt()->>'sub')::uuid
    $$;
  `);
  for (const file of files) {
    await db.exec(readFileSync(file, "utf8"));
    console.log("PASS", file);
  }
} finally {
  await db.close();
}
