-- Relay: name and format of a message file.
--
-- Run this after 20261220100000_media.sql. Every part is safe to run twice.
--
-- The phone already sends these two values with every picture and voice note.
-- With the columns in place, every device reads them from the row. Without the
-- columns the core posts the row without them, so nothing is lost.

alter table public.messages
    add column if not exists media_type text,
    add column if not exists media_name text;

comment on column public.messages.media_type is
    'MIME type of the file, such as image/jpeg or audio/mp4.';
comment on column public.messages.media_name is
    'Name the file had on the sender''s phone.';
