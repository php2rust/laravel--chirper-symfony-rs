//! Shows a Twig template with what every page needs: the signed-in person,
//! the CSRF token, and the messages that the last request left.

mod callables;

/// Made by `build.rs`.
#[allow(
    warnings,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::restriction
)]
mod templates {
    include!(concat!(env!("OUT_DIR"), "/templates.rs"));
}

use std::rc::Rc;

use php2rs_compatibility_tools::date::DateTimeImmutable as Date;
use php2rs_compatibility_tools::value::date_interval::DateInterval;
use php2rs_compatibility_tools::value::datetime::{DateTimeImmutable, TimeZone};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Value};
use symfony_http_foundation::header_bag::ResponseHeaderBag;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::exception::Throwable;
use symfony_twig_bridge::app_variable::AppVariable;
use symfony_twig_bridge::extension::{CsrfExtension, CsrfRuntime};
use twig::environment::Autoescape;
use twig::loader::{CompiledArrayLoader, TemplateLoader};
use twig::runtime::{Call, R};
use twig::runtime_loader::FactoryRuntimeLoader;
use twig::{Environment, EnvironmentOptions, Error};

use self::callables::AppExtension;
use crate::error::fail;
use crate::services::Services;

fn environment() -> Result<Environment, Error> {
    let environment = Environment::with_options(
        vec![Rc::new(AppExtension), Rc::new(CsrfExtension)],
        EnvironmentOptions {
            autoescape: Autoescape::Name,
            ..EnvironmentOptions::default()
        },
    )?;
    let loader: Rc<dyn TemplateLoader> = Rc::new(CompiledArrayLoader {
        templates: templates::TEMPLATES,
    });
    environment.set_loader(loader);
    Ok(environment)
}

/// `$this->render($template, $parameters)`.
///
/// # Errors
///
/// What the session or the template throws.
pub fn render(
    services: &Services,
    template: &str,
    mut parameters: PhpArray,
) -> Result<Response, Throwable> {
    // All pages show these once, also a page that has no place for them.
    let flashes = services.flashes()?;
    let empty = PhpArray::new;
    let success = flashes.get("success", empty()).map_err(fail)?;
    parameters.insert(
        "success",
        success.get(&Key::Int(0)).cloned().unwrap_or(Value::Null),
    );
    for name in ["errors", "old"] {
        let value = flashes.get(name, empty()).map_err(fail)?;
        parameters.insert(name, Value::Array(value));
    }

    let environment = environment().map_err(fail)?;
    let app = AppVariable::new();
    app.set_request_stack(services.requests.clone());
    app.set_token_storage(services.tokens.clone());
    environment
        .add_global("app", Value::new_object(app))
        .map_err(fail)?;
    let csrf = services.csrf.clone();
    let runtimes = FactoryRuntimeLoader::default().with(CsrfRuntime::CLASS, move || {
        Ok(Rc::new(CsrfRuntime::new(csrf.clone())) as _)
    });
    environment.add_runtime_loader(Rc::new(runtimes));
    html(&environment, template, parameters, 200)
}

/// The page for an error. It needs no session and no database.
///
/// # Errors
///
/// What the template throws.
pub fn error_page(status: i64, title: &str, message: PhpString) -> Result<Response, Throwable> {
    let mut parameters = PhpArray::new();
    parameters.insert("status", Value::Int(status));
    parameters.insert("title", Value::from(title));
    parameters.insert("message", Value::String(message));
    let environment = environment().map_err(fail)?;
    html(&environment, "error.html.twig", parameters, status)
}

fn html(
    environment: &Environment,
    template: &str,
    parameters: PhpArray,
    status: i64,
) -> Result<Response, Throwable> {
    let page = environment
        .render(template.as_bytes(), parameters)
        .map_err(fail)?;
    let headers = ResponseHeaderBag::new(Vec::<(&str, &str)>::new()).map_err(fail)?;
    Response::new(Some(PhpString::from(page)), status, headers).map_err(fail)
}

/// `date|ago`: the text of Carbon's `diffForHumans()`.
pub fn ago(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let date = match arguments.first() {
        Some(Value::Object(date)) => date.downcast_ref::<DateTimeImmutable>(),
        _ => None,
    };
    // The column can be null in a row that another program made.
    let Some(date) = date else {
        return Ok(Value::Null);
    };
    let now = DateTimeImmutable::now(TimeZone::Offset(0));
    diff_for_humans(date.timestamp(), now.timestamp())
        .map(Value::from)
        .map_err(Error::logic)
}

/// The text of Carbon's `diffForHumans()` for two times.
pub fn diff_for_humans(then: i64, now: i64) -> Result<String, String> {
    let date = |time| Date::create_from_timestamp(time).map_err(|error| error.to_string());
    let difference = date(then)?
        .diff(&date(now)?)
        .map_err(|error| error.to_string())?;
    let DateInterval {
        y, m, d, h, i, s, ..
    } = difference.interval;
    let (count, unit) = [
        (y, "year"),
        (m, "month"),
        (d / 7, "week"),
        (d, "day"),
        (h, "hour"),
        (i, "minute"),
    ]
    .into_iter()
    .find(|(count, _)| *count > 0)
    .unwrap_or((s, "second"));
    let plural = if count == 1 { "" } else { "s" };
    let side = if then > now { "from now" } else { "ago" };
    Ok(format!("{count} {unit}{plural} {side}"))
}

#[cfg(test)]
mod tests {
    use super::diff_for_humans;

    #[test]
    fn ages_read_as_in_carbon() {
        const DAY: i64 = 86_400;
        // 2026-03-01 00:00:00 UTC. The month before it has 28 days.
        let now = 1_772_323_200;
        for (age, text) in [
            (0, "0 seconds ago"),
            (1, "1 second ago"),
            (59, "59 seconds ago"),
            (60, "1 minute ago"),
            (7_200, "2 hours ago"),
            (6 * DAY, "6 days ago"),
            (13 * DAY, "1 week ago"),
            (28 * DAY, "1 month ago"),
            (365 * DAY, "1 year ago"),
            (-120, "2 minutes from now"),
        ] {
            assert_eq!(diff_for_humans(now - age, now).as_deref(), Ok(text));
        }
    }
}
