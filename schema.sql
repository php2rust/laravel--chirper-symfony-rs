-- The tables that the port uses, as Laravel's migrations create them. A database
-- of the original already has the first two.
create table if not exists users (
    id integer primary key autoincrement not null,
    name varchar not null,
    email varchar not null,
    email_verified_at datetime,
    password varchar not null,
    remember_token varchar,
    created_at datetime,
    updated_at datetime);
create unique index if not exists users_email_unique on users (email);
create table if not exists chirps (
    id integer primary key autoincrement not null,
    user_id integer not null,
    message varchar not null,
    created_at datetime,
    updated_at datetime,
    foreign key (user_id) references users (id) on delete cascade);
-- The table of Symfony's PdoSessionHandler. Its default name, `sessions`, is the
-- name of Laravel's table, which has other columns.
create table if not exists sf_sessions (
    sess_id text not null primary key,
    sess_data blob not null,
    sess_lifetime integer not null,
    sess_time integer not null);
create index if not exists sf_sessions_lifetime_index on sf_sessions (sess_lifetime);
