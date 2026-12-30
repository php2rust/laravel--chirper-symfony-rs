//! The first page again, with typed rows and a typed template in place of
//! Doctrine's entities and Twig. The kernel, the routes, the session and the
//! CSRF token are the same as for the other pages.

use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Value};
use php2rs_doctrine_dbal::driver::pdo_sqlite::Inner;
use symfony_http_foundation::header_bag::ResponseHeaderBag;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::exception::Throwable;
use symfony_security_csrf::CsrfTokenManagerInterface;

use crate::error::fail;
use crate::security::CSRF_ID;
use crate::services::Services;
use crate::twig::diff_for_humans;

const FEED: &str = "select c.id, c.user_id, c.message, u.name, u.email, \
    unixepoch(c.created_at), unixepoch(c.updated_at) \
    from chirps c join users u on u.id = c.user_id order by c.created_at desc limit 50";

struct Chirp {
    id: i64,
    mine: bool,
    message: String,
    name: String,
    email: String,
    age: String,
    edited: bool,
}

#[derive(Template)]
#[template(path = "home.html")]
struct Home {
    site: String,
    token: String,
    user_name: Option<String>,
    success: Option<String>,
    error: Option<String>,
    old: String,
    chirps: Vec<Chirp>,
}

fn feed(services: &Services, user: Option<i64>) -> Result<Vec<Chirp>, Throwable> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| i64::try_from(time.as_secs()).unwrap_or(i64::MAX));
    let native = services.sqlite();
    let inner = native
        .downcast_ref::<Mutex<Inner>>()
        .ok_or_else(|| fail(std::io::Error::other("not a SQLite connection")))?
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut query = inner.connection().prepare_cached(FEED).map_err(fail)?;
    let rows = query
        .query_map([], |row| {
            let (created, updated): (Option<i64>, Option<i64>) = (row.get(5)?, row.get(6)?);
            Ok(Chirp {
                id: row.get(0)?,
                mine: user == Some(row.get(1)?),
                message: row.get(2)?,
                name: row.get(3)?,
                email: row.get(4)?,
                age: created
                    .and_then(|created| diff_for_humans(created, now).ok())
                    .unwrap_or_default(),
                edited: created
                    .zip(updated)
                    .is_some_and(|(created, updated)| updated > created + 5),
            })
        })
        .map_err(fail)?;
    rows.collect::<Result<_, _>>().map_err(fail)
}

fn text(value: Option<&Value>) -> Option<String> {
    let text = value?.to_php_string()?;
    Some(text.to_string_lossy().into_owned())
}

/// `GET /typed`.
pub fn index(services: &Services, request: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    let flashes = services.flashes()?;
    let take = |name| flashes.get(name, PhpArray::new()).map_err(fail);
    let (success, errors, old) = (take("success")?, take("errors")?, take("old")?);
    let message = Key::from("message");
    let error = match errors.get(&message) {
        Some(Value::Array(errors)) => text(errors.values().next()),
        other => text(other),
    };
    let user = services.user()?;
    let site = request
        .with_mut(Request::get_scheme_and_http_host)
        .map_err(fail)?;
    let page = Home {
        site: site.to_string_lossy().into_owned(),
        token: services
            .csrf
            .get_token(CSRF_ID)
            .map_err(fail)?
            .get_value()
            .to_owned(),
        user_name: user.as_ref().map(|user| user.name().to_owned()),
        success: text(success.get(&Key::Int(0))),
        error,
        old: text(old.get(&message)).unwrap_or_default(),
        chirps: feed(services, user.as_ref().map(|user| user.id))?,
    }
    .render()
    .map_err(fail)?;
    let headers = ResponseHeaderBag::new(Vec::<(&str, &str)>::new()).map_err(fail)?;
    Response::new(Some(PhpString::from(page)), 200, headers).map_err(fail)
}
