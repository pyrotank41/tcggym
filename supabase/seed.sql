-- Local fixtures only. No passwords, sign-in capabilities or real addresses.
insert into auth.users (id, aud, role, email, email_confirmed_at, created_at, updated_at)
values
 ('00000000-0000-4000-8000-000000000001','authenticated','authenticated','invited@example.invalid',now(),now(),now()),
 ('00000000-0000-4000-8000-000000000002','authenticated','authenticated','waiting@example.invalid',now(),now(),now())
on conflict (id) do nothing;
insert into public.invitations(user_id) values ('00000000-0000-4000-8000-000000000001') on conflict do nothing;
insert into public.one_piece_access(user_id) values ('00000000-0000-4000-8000-000000000001') on conflict do nothing;
