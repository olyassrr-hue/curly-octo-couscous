-- Relay: pictures, voice notes and a private storage bucket.
--
-- Run this after 20261220000000_init.sql. Every part is safe to run twice.
--
-- A message can hold text, one picture or one voice note. The file itself lives
-- in Storage under the private bucket `chat-media`, at the path
--   <user_id>/<room_id>/<random>.<ext>
-- The database row keeps that path. Only members of the room can read it.

-- 1. New columns on messages ------------------------------------------------

alter table public.messages
    add column if not exists media_kind text not null default 'text',
    add column if not exists media_path text,
    add column if not exists media_duration_ms integer;

alter table public.messages alter column body set default '';

alter table public.messages drop constraint if exists messages_media_kind_check;
alter table public.messages add constraint messages_media_kind_check
    check (media_kind in ('text', 'image', 'audio'));

-- A row needs words or a file, and never both kinds of file.
alter table public.messages drop constraint if exists messages_body_check;
alter table public.messages add constraint messages_body_check
    check (
        (media_kind = 'text' and body <> '' and media_path is null)
        or (media_kind in ('image', 'audio') and media_path is not null)
    );

-- 2. The bucket -------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values (
    'chat-media',
    'chat-media',
    false,
    26214400, -- 25 MB
    array[
        'image/jpeg', 'image/png', 'image/heic', 'image/webp',
        'audio/mp4', 'audio/m4a', 'audio/x-m4a', 'audio/aac'
    ]
)
on conflict (id) do update set
    public = false,
    file_size_limit = excluded.file_size_limit,
    allowed_mime_types = excluded.allowed_mime_types;

-- 3. Who may touch the files ------------------------------------------------

drop policy if exists chat_media_insert on storage.objects;
create policy chat_media_insert on storage.objects
    for insert to authenticated
    with check (
        bucket_id = 'chat-media'
        and (storage.foldername(name))[1] = auth.uid()::text
    );

drop policy if exists chat_media_read on storage.objects;
create policy chat_media_read on storage.objects
    for select to authenticated
    using (
        bucket_id = 'chat-media'
        and public.is_room_member(((storage.foldername(name))[2])::uuid)
    );

drop policy if exists chat_media_delete on storage.objects;
create policy chat_media_delete on storage.objects
    for delete to authenticated
    using (
        bucket_id = 'chat-media'
        and (storage.foldername(name))[1] = auth.uid()::text
    );
