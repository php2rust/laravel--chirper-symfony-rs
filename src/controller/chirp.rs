//! `App\Controller\ChirpController`: the feed, and the chirps of a person.

use php2rs_compatibility_tools::value::{Object, PhpArray, Value};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;

use crate::entity::{self, CHIRP};
use crate::error::{abort, fail};
use crate::services::Services;
use crate::twig::render;
use crate::validation::{Rule, Violations, input, redirect};

/// `App\Controller\ChirpController::class`.
pub const CLASS: &str = "App\\Controller\\ChirpController";
/// `AbstractQuery::HYDRATE_OBJECT`.
const HYDRATE_OBJECT: i64 = 1;

/// The declared class.
pub fn class() -> Class {
    super::class(
        CLASS,
        &[
            ("index", index),
            ("typed", crate::typed::index),
            ("store", store),
            ("edit", edit),
            ("update", update),
            ("destroy", destroy),
        ],
    )
}

fn index(services: &Services, _: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    let query = services.entities.create_query(
        "SELECT c, u FROM App\\Entity\\Chirp c JOIN c.user u ORDER BY c.createdAt DESC",
    );
    query.set_max_results(Some(50));
    let chirps = run_now(query.get_result(HYDRATE_OBJECT)).map_err(fail)?;
    render(
        services,
        "home.html.twig",
        PhpArray::from_iter([("chirps", chirps)]),
    )
}

/// `auth()->user()`: the routes that call this are only for signed-in people.
fn author(services: &Services) -> Result<std::sync::Arc<crate::security::User>, Throwable> {
    services.user()?.ok_or_else(|| abort(403, "Unauthorized"))
}

/// The chirp of the path, when it is of the signed-in person.
fn own_chirp(services: &Services, id: &str) -> Result<Object, Throwable> {
    let not_found = || abort(404, "Not Found");
    let id: i64 = id.parse().map_err(|_| not_found())?;
    let chirp = run_now(services.entities.find(CHIRP, Value::Int(id)))
        .map_err(fail)?
        .ok_or_else(not_found)?;
    let owner = match entity::get(&chirp, "user").map_err(fail)? {
        Value::Object(owner) => entity::get(&owner, "id").map_err(fail)?,
        _ => Value::Null,
    };
    if owner != Value::Int(author(services)?.id) {
        return Err(abort(403, "Unauthorized"));
    }
    Ok(chirp)
}

fn done(services: &Services, message: &str) -> Result<Response, Throwable> {
    services
        .flashes()?
        .add("success", Value::from(message))
        .map_err(fail)?;
    redirect("/")
}

fn store(services: &Services, request: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    let message = request.with_mut(|request| input(request, "message"))?;
    let mut violations = Violations::default();
    violations.check(
        "message",
        &message,
        [
            Rule::RequiredWith("Please write something to chirp!"),
            Rule::MaxWith(255, "Chirps must be 255 characters or less."),
        ],
    )?;
    if !violations.is_empty() {
        return violations.response(services, request, "/");
    }
    let user = Value::Object(author(services)?.entity.clone());
    let now = entity::now();
    let chirp = entity::new(CHIRP).map_err(fail)?;
    for (property, value) in [
        ("user", user),
        ("message", message),
        ("createdAt", now.clone()),
        ("updatedAt", now),
    ] {
        entity::set(&chirp, property, value).map_err(fail)?;
    }
    services.entities.persist(&chirp).map_err(fail)?;
    run_now(services.entities.flush()).map_err(fail)?;
    done(services, "Your chirp has been posted!")
}

fn edit(services: &Services, _: &RequestHandle, id: &str) -> Result<Response, Throwable> {
    let chirp = Value::Object(own_chirp(services, id)?);
    render(
        services,
        "chirps/edit.html.twig",
        PhpArray::from_iter([("chirp", chirp)]),
    )
}

fn update(services: &Services, request: &RequestHandle, id: &str) -> Result<Response, Throwable> {
    let chirp = own_chirp(services, id)?;
    let message = request.with_mut(|request| input(request, "message"))?;
    let mut violations = Violations::default();
    violations.check("message", &message, [Rule::Required, Rule::Max(255)])?;
    if !violations.is_empty() {
        return violations.response(services, request, &format!("/chirps/{id}/edit"));
    }
    // Like Eloquent: the same text is not a change, so the time stays.
    if entity::get(&chirp, "message").map_err(fail)? != message {
        entity::set(&chirp, "message", message).map_err(fail)?;
        entity::set(&chirp, "updatedAt", entity::now()).map_err(fail)?;
        run_now(services.entities.flush()).map_err(fail)?;
    }
    done(services, "Chirp updated!")
}

fn destroy(services: &Services, _: &RequestHandle, id: &str) -> Result<Response, Throwable> {
    let chirp = own_chirp(services, id)?;
    run_now(services.entities.remove(&chirp)).map_err(fail)?;
    run_now(services.entities.flush()).map_err(fail)?;
    done(services, "Chirp deleted!")
}
