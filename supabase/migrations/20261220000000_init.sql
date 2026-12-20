-- Relay database for Supabase.
-- First migration. Paste this file in the Supabase dashboard (SQL Editor) once,
-- or run `npx supabase db push` for the hosted project.
-- Safe to run again: every statement either replaces an object or does nothing.

create extension if not exists pgcrypto;

-- One row per person. The name shows next to messages.
create table if not exists public.profiles (
    id uuid primary key references auth.users (id) on delete cascade,
    display_name text not null,
    created_at timestamptz not null default now()
);

create table if not exists public.rooms (
    id uuid primary key default gen_random_uuid(),
    name text not null,
    topic text,
    is_private boolean not null default false,
    is_space boolean not null default false,
    invite_code text not null unique,
    created_by uuid not null references auth.users (id) on delete cascade,
    created_at timestamptz not null default now()
);

create table if not exists public.room_members (
    room_id uuid not null references public.rooms (id) on delete cascade,
    user_id uuid not null references auth.users (id) on delete cascade,
    joined_at timestamptz not null default now(),
    primary key (room_id, user_id)
);

create table if not exists public.messages (
    id uuid primary key default gen_random_uuid(),
    room_id uuid not null references public.rooms (id) on delete cascade,
    author_id uuid not null references auth.users (id) on delete cascade,
    author_name text not null,
    body text not null,
    client_msg_id text not null,
    created_at timestamptz not null default now(),
    unique (room_id, client_msg_id)
);

create index if not exists messages_room_created_idx
    on public.messages (room_id, created_at desc);

-- Room list for the signed-in person: one row per room they belong to.
create or replace view public.my_rooms
with (security_invoker = true) as
select
    r.id,
    r.name,
    r.topic,
    r.is_private,
    r.is_space,
    r.invite_code,
    (select count(*) from public.room_members m where m.room_id = r.id) as member_count,
    (select x.body from public.messages x
        where x.room_id = r.id
        order by x.created_at desc
        limit 1) as last_message,
    greatest(
        r.created_at,
        coalesce((select max(x.created_at) from public.messages x where x.room_id = r.id), r.created_at)
    ) as last_activity
from public.rooms r
where exists (
    select 1 from public.room_members m
    where m.room_id = r.id and m.user_id = auth.uid()
);

-- Member list with names, for the People tab.
create or replace view public.room_member_list
with (security_invoker = true) as
select
    m.room_id,
    m.user_id,
    coalesce(p.display_name, 'Someone') as display_name,
    m.joined_at
from public.room_members m
left join public.profiles p on p.id = m.user_id;

-- Membership check used by the row level security rules.
create or replace function public.is_room_member(p_room uuid)
returns boolean
language sql
stable
security definer
set search_path = public
as $$
    select exists (
        select 1 from public.room_members
        where room_id = p_room and user_id = auth.uid()
    );
$$;

-- Create a room and join it in one step. Returns the new room id.
create or replace function public.create_room(
    p_name text,
    p_topic text default null,
    p_is_private boolean default false,
    p_is_space boolean default false,
    p_invite_code text default null
)
returns uuid
language plpgsql
security definer
set search_path = public
as $$
declare
    v_id uuid;
    v_code text;
begin
    if auth.uid() is null then
        raise exception 'Sign in first';
    end if;
    if coalesce(trim(p_name), '') = '' then
        raise exception 'A room needs a name';
    end if;

    v_code := coalesce(nullif(trim(coalesce(p_invite_code, '')), ''), substr(md5(random()::text), 1, 8));

    insert into public.rooms (name, topic, is_private, is_space, invite_code, created_by)
    values (
        trim(p_name),
        nullif(trim(coalesce(p_topic, '')), ''),
        p_is_private,
        p_is_space,
        v_code,
        auth.uid()
    )
    returning id into v_id;

    insert into public.room_members (room_id, user_id)
    values (v_id, auth.uid())
    on conflict do nothing;

    return v_id;
end;
$$;

-- Join a room with its invite code. Returns the room id.
create or replace function public.join_room(p_code text)
returns uuid
language plpgsql
security definer
set search_path = public
as $$
declare
    v_id uuid;
begin
    if auth.uid() is null then
        raise exception 'Sign in first';
    end if;

    select id into v_id from public.rooms
    where invite_code = lower(trim(p_code));

    if v_id is null then
        raise exception 'No room has that code';
    end if;

    insert into public.room_members (room_id, user_id)
    values (v_id, auth.uid())
    on conflict do nothing;

    return v_id;
end;
$$;

-- Row level security: every person sees only what they belong to.
alter table public.profiles enable row level security;
alter table public.rooms enable row level security;
alter table public.room_members enable row level security;
alter table public.messages enable row level security;

drop policy if exists profiles_read on public.profiles;
create policy profiles_read on public.profiles
    for select to authenticated using (true);

drop policy if exists profiles_insert_own on public.profiles;
create policy profiles_insert_own on public.profiles
    for insert to authenticated with check (id = auth.uid());

drop policy if exists profiles_update_own on public.profiles;
create policy profiles_update_own on public.profiles
    for update to authenticated using (id = auth.uid()) with check (id = auth.uid());

drop policy if exists rooms_read_member on public.rooms;
create policy rooms_read_member on public.rooms
    for select to authenticated using (public.is_room_member(id));

drop policy if exists rooms_update_member on public.rooms;
create policy rooms_update_member on public.rooms
    for update to authenticated
    using (public.is_room_member(id))
    with check (public.is_room_member(id));

drop policy if exists members_read_member on public.room_members;
create policy members_read_member on public.room_members
    for select to authenticated
    using (user_id = auth.uid() or public.is_room_member(room_id));

drop policy if exists messages_read_member on public.messages;
create policy messages_read_member on public.messages
    for select to authenticated using (public.is_room_member(room_id));

drop policy if exists messages_insert_member on public.messages;
create policy messages_insert_member on public.messages
    for insert to authenticated
    with check (author_id = auth.uid() and public.is_room_member(room_id));

drop policy if exists messages_delete_own on public.messages;
create policy messages_delete_own on public.messages
    for delete to authenticated using (author_id = auth.uid());

grant usage on schema public to authenticated;
grant select on public.my_rooms to authenticated;
grant select on public.room_member_list to authenticated;
grant select, insert, update on public.profiles to authenticated;
grant select, update on public.rooms to authenticated;
grant select on public.room_members to authenticated;
grant select, insert, delete on public.messages to authenticated;
grant execute on function public.is_room_member(uuid) to authenticated;
grant execute on function public.create_room(text, text, boolean, boolean, text) to authenticated;
grant execute on function public.join_room(text) to authenticated;
