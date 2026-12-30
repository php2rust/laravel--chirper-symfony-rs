//! Errors: how the code passes them on, and what a visitor sees.

use std::error::Error;
use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value};
use symfony_http_foundation::json_response::JsonResponse;
use symfony_http_kernel::event::ExceptionEvent;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};
use symfony_http_kernel::http_kernel::response_handle;

use crate::twig;
use crate::validation::wants_json;

/// An error of a component as the kernel's exception type.
pub fn fail(error: impl Error + Send + Sync + 'static) -> Throwable {
    Arc::new(error)
}

/// `abort($status, $message)`.
pub fn abort(status: i64, message: &str) -> Throwable {
    HttpException::from_status_code(status, HttpArgs::message(message)).throwable()
}

/// The `kernel.exception` listener: a page or JSON for each error. The details
/// of an error of the program go to the log only.
///
/// # Errors
///
/// What the error page throws.
pub fn on_exception(event: &mut ExceptionEvent) -> Result<(), Throwable> {
    let error = event.get_throwable().clone();
    let http = error.downcast_ref::<HttpException>();
    if http.is_none() {
        eprintln!("error: {error}");
    }
    let status = http.map_or(500, HttpException::get_status_code);
    let title = match status {
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        419 => "Page Expired",
        500.. => "Server Error",
        _ => "Bad Request",
    };
    // The messages of Symfony's own exceptions name routes and classes.
    let message = match http.map(HttpException::get_message) {
        Some(message) if matches!(status, 401 | 403 | 419) && !message.as_bytes().is_empty() => {
            message.clone()
        }
        _ => PhpString::from(title),
    };
    let response = if event.get_request().with_mut(wants_json)? {
        let mut body = PhpArray::new();
        body.insert("message", Value::String(message));
        JsonResponse::new(
            Value::Array(body),
            status,
            Vec::<(&str, &str)>::new(),
            false,
        )
        .map_err(fail)?
        .into()
    } else {
        twig::error_page(status, title, message)?
    };
    event.set_response(response_handle(response));
    Ok(())
}
