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
rounds of 10 seconds with 50 connections. Each container had 2 CPUs and 512 MB (Intel Xeon, 2.30 GHz).

| Version | Pages in a second (lowest to highest) | Middle wait | Memory at rest | Highest memory |
| --- | --- | --- | --- | --- |
| PHP, Laravel 12 | 137 (131 to 152) | 164 ms | 41 MB | 206 MB |
| PHP, Laravel 12, SQLite settings of the Rust versions | 167 (166 to 180) | 288 ms | 41 MB | 210 MB |
| **Rust, symfony-rs (this repository)** | **565 (532 to 593)** | **88 ms** | **18 MB** | **158 MB** |
| Rust, Laravel for Rust 0.7.0 | 1,459 (1,321 to 1,704) | 34 ms | 21 MB | 82 MB |
| Rust, tiny_http | 2,435 (2,225 to 2,511) | 19 ms | 14 MB | 111 MB |
| Rust, axum | 2,662 (2,564 to 2,771) | 18 ms | 10 MB | 85 MB |

This version shows 3.4 to 4.1 times as many pages as PHP, but it is the slowest Rust version. It makes a
new thread, kernel, entity manager and Twig environment for each request, as PHP does, and it works with
PHP values in place of Rust types. The time is spread over many small functions; no single one is large.

These numbers are for one page of one small application. Do not compare them with numbers from another
computer. The full results are in `bench/load-results.json`, and the test is `bench/load.py`. Its images:
the `Dockerfile` of each repository, and `bench/laravel.Dockerfile` of `laravel--chirper-laravel-rs` for PHP.
The Rust programs were built outside the containers with `musl-gcc`, all with Rust 1.101.0. The tiny_http
version is a test of ours and is not published.

## Limits

- SQLite only.
- The ports of Symfony, Doctrine and Twig are new software. This is a demo, not a proof for production.
- The table of the sessions is `sf_sessions`, because `sessions` is the name of Laravel's table.

## License

MIT, see `LICENSE`. The pages and the texts come from `laravel/bootcamp`, whose `composer.json` states MIT.
The Laravel and Chirper logos belong to Laravel. They are here only so that the applications can be compared.
