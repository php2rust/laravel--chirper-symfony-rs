<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# laravel--chirper-symfony-rs

**Chirper**, the demo application of the [Laravel Bootcamp](https://github.com/laravel/bootcamp), on the
Rust port of the Symfony components.

The original is a Laravel application. There is no official Symfony version of it. We wrote this
version ourselves, with [symfony--symfony-rs](https://github.com/php2rust/symfony--symfony-rs),
[doctrine--orm-rs](https://github.com/php2rust/doctrine--orm-rs) and
[twigphp--Twig-rs](https://github.com/php2rust/twigphp--Twig-rs). Its purpose is to test these ports
in a complete application, and to compare the same application on different frameworks:

| Repository | Built with |
| --- | --- |
| [laravel/bootcamp](https://github.com/laravel/bootcamp) | PHP, Laravel 12 (the original) |
| this repository | Rust, symfony-rs, Doctrine and Twig |
| [laravel--chirper-laravel-rs](https://github.com/php2rust/laravel--chirper-laravel-rs) | Rust, Laravel for Rust |
| [laravel--chirper-axum-rs](https://github.com/php2rust/laravel--chirper-axum-rs) | Rust, axum, without a PHP-style framework |
| [laravel--chirper-pure-rs](https://github.com/php2rust/laravel--chirper-pure-rs) | Rust, no framework, only the standard library and rusqlite |

## Start it

```sh
cargo run --release       # http://127.0.0.1:8080
cargo test
cargo run --release -- chirps:delete-all
```

You need the OpenSSL development files (`libssl-dev pkg-config` on Debian). The first build is long,
because it compiles about 470 packages. Or use the container:

```sh
docker build -t chirper .
docker run -p 8080:8080 -e APP_SECRET=change-me -v chirper:/data chirper
```

| Variable | Default | Use |
| --- | --- | --- |
| `BIND_ADDR` | `127.0.0.1:8080` | Address of the server |
| `DATABASE_PATH` | `database.sqlite` | SQLite file. The program makes the tables that are not there. |
| `APP_SECRET` | random | Signs the "Remember me" cookies. Set it, or the cookies stop at each restart. |
| `APP_URL` | | When it starts with `https://`, the cookies are for HTTPS only. |
| `BCRYPT_ROUNDS` | `12` | Cost of the password hashes |
| `MAX_CHILDREN` | `10` | How many requests run at the same time |
| `STATIC_DIR` | `static` | Folder of the CSS file and the icon |

## What it uses

| Part | Component |
| --- | --- |
| Request, response, session | `http-foundation`, with `PdoSessionHandler` |
| Routes, controllers, events, errors | `routing`, `http-kernel`, `event-dispatcher` |
| Server | `runtime`: each request has its own thread and a new kernel, as in PHP-FPM |
| Users and chirps | Doctrine ORM and DBAL on SQLite |
| Pages | Twig templates, compiled to Rust code at build time |
| Forms | `security-csrf`, `validator` |
| Sign-in | `password-hasher`, token storage of `security-core`, signed "Remember me" cookies of `security-http` |

The checks before a controller (CSRF token, session, guest or signed in) are one listener in
`src/security.rs`. It is **not** Symfony's firewall. A session holds only the number of the user, as in
Laravel. A rate limit for the sign-in is not there, as in the original.

## How we compared it with the original

Original: `laravel/bootcamp` at commit `b78edf5`, with `laravel/framework` updated to 12.56.0 (the
versions in its lock file do not work together). PHP 8.3.6. Date: 2026-12-30.

- **135 requests to both (`parity/run.py`).** The tool compares the status, the redirect, the page as
  parsed HTML, and the rows in the database. 126 were the same. 9 were different for the reasons below.
- **Screenshots in Chromium.** 7 pages at 2 widths. All 14 pairs were the same, byte for byte. Fonts and
  avatars were replaced in both, because the test computer had no access to their hosts.
- **Relative dates (`parity/ages.py`).** 50 of 51 texts were the same. The other one was a date in the
  future, and the two pages were made in different seconds.
- **One database for both (`parity/takeover.py`).** People who registered in PHP can sign in here with
  the same password, and the other way round. Each application shows the chirps of the other.

### Known differences

| Situation | PHP | This port |
| --- | --- | --- |
| Password of more than 72 bytes | bcrypt uses the first 72 bytes | Symfony hashes it before bcrypt, so such a password from the PHP database does not work here |
| Sessions and "Remember me" cookies of the original | | Do not move. Each person must sign in again one time. |
| `/chirps/1.0/edit` | Finds chirp 1 | 404 |
| A field sent as an array (`name[]=x`) | The next page is error 500 | The next page shows the message |
| Text of some error pages (404 and 405) | Laravel's texts | Shorter texts |
| Raster images (`favicon.ico`, `og.jpeg`, PNG icons) | There | Not there, because this repository has no binary files. The SVG icon is there. |

## Speed

Load test of the first page (50 chirps) on 2026-12-30, all versions on the same computer. Median of 3
rounds of 10 seconds with 50 connections. Each container had 2 CPUs and 512 MB.

| Version | Pages in a second (lowest to highest) | Middle wait | Memory at rest | Highest memory |
| --- | --- | --- | --- | --- |
| PHP, Laravel 12, default settings | 107 (102 to 108) | 224 ms | 37 MB | 191 MB |
| PHP, Laravel 12, same SQLite and settings | 122 (119 to 126) | 390 ms | 37 MB | 203 MB |
| **Rust, symfony-rs (this version)** | **652 (624 to 688)** | **76 ms** | **18 MB** | **150 MB** |
| Rust, Laravel for Rust 0.7.0 | 1,790 (1,780 to 1,921) | 28 ms | 22 MB | 81 MB |
| Rust, tiny_http | 3,112 (2,880 to 3,471) | 14 ms | 14 MB | 125 MB |
| Rust, axum | 3,879 (3,557 to 3,980) | 12 ms | 12 MB | 136 MB |
| Rust, no framework | 4,610 (4,440 to 4,967) | 9 ms | 3 MB | 125 MB |

What is equal: all Rust versions use `rusqlite` 0.43.0 with SQLite 3.54.1, 10 connections, the same
settings (WAL, `synchronous = normal`) and a session row in the database for each visit. All are built
with Rust 1.101.0 for glibc, without a dynamic library. PHP cannot use a Rust driver. The second PHP row
uses `pdo_sqlite` with SQLite 3.54.1 from the same source code and the same settings.

What is not equal: the program without a framework uses the memory allocator of glibc. The others use
mimalloc. PHP is Apache with mod_php and OPcache.

The C library is important: with musl in place of glibc, the axum version made 2,662 pages in a second
in an earlier test. Do not compare these numbers with numbers from another day.

This version shows 5.4 times as many pages as PHP with the same SQLite, but it is the slowest Rust
version. A later measurement gives the reason: Twig (54% of the time) and Doctrine (39%) work with PHP
values in place of Rust types. The new thread and kernel for each request, as in PHP, take 11 to 15%.

The `Dockerfile` here makes a musl program, which is slower: 565 pages in a second in the earlier test.
The programs of the table were built outside the containers. The full results are in
`bench/load-results.json`, and the test is `bench/load.py`. The PHP image is `bench/php.Dockerfile`. The
version without a framework is in
[laravel--chirper-pure-rs](https://github.com/php2rust/laravel--chirper-pure-rs), and its README has newer
numbers. The version with tiny_http is a test of ours and is not published.

## Typed page

The pages work as in PHP: Doctrine entities and Twig templates. A busy page can use Rust types in place
of them, in the same application. `/typed` shows this for the first page. It has the same kernel, routes,
session and CSRF token. Only the data (SQL into a Rust struct, `src/typed.rs`) and the template (Askama,
`typed/`) change. A test compares its HTML with the HTML of the Twig page.

First page with 50 chirps on 2026-12-30, 50 connections, median of 3 rounds of 10 seconds:

| Version | Pages in a second |
| --- | --- |
| Before the speed work in the libraries | 633 |
| Twig and Doctrine, with the faster libraries | 827 |
| The same, with link-time optimization (this version) | 914 |
| `/typed`, with link-time optimization | 2,307 |

These numbers are from another computer than the table in "Speed". Do not compare them with that table.
The table in "Speed" was made before the speed work.

## Limits

- SQLite only.
- The ports of Symfony, Doctrine and Twig are new software. This is a demo, not a proof for production.
- The table of the sessions is `sf_sessions`, because `sessions` is the name of Laravel's table.

## License

MIT, see `LICENSE`. The pages and the texts come from `laravel/bootcamp`, whose `composer.json` states MIT.
The Laravel and Chirper logos belong to Laravel. They are here only so that the applications can be compared.
