//! The controllers, as classes that Symfony's kernel finds by their name.

pub mod chirp;
pub mod user;

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Value};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::controller::{
    Controller, ControllerResult, Parameter, REQUEST_CLASS, as_request,
};
use symfony_http_kernel::controller_resolver::{Class, Method};
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::http_kernel::response_handle;

use crate::error::fail;
use crate::services::Services;

/// A method of a controller: the request, then the `{chirp}` of the path.
type Action = fn(&Services, &RequestHandle, &str) -> Result<Response, Throwable>;

/// A controller with the services of its request.
pub struct ControllerObject {
    /// The name of its class.
    pub class: &'static str,
    /// What its methods use.
    pub services: Arc<Services>,
}

impl std::fmt::Debug for ControllerObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.class)
    }
}

impl PhpObject for ControllerObject {
    fn class(&self) -> &str {
        self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

fn wrong(what: &'static str) -> Throwable {
    fail(std::io::Error::other(what))
}

/// Declares a controller class.
fn class(name: &str, actions: &[(&str, Action)]) -> Class {
    actions
        .iter()
        .fold(Class::new(name), |class, &(name, action)| {
            let declared = Controller::new(|_| Err(wrong("a controller without its object")))
                .with_parameters([
                    Parameter::new("request").typed(REQUEST_CLASS),
                    Parameter::new("chirp")
                        .typed("string")
                        .with_default(Value::from("")),
                ]);
            class.with_method(
                Method::new(name, declared).with_this(move |this, arguments| {
                    let controller = match this {
                        Value::Object(object) => object.downcast_ref::<ControllerObject>(),
                        _ => None,
                    }
                    .ok_or_else(|| wrong("a method of another object"))?;
                    let request = arguments
                        .first()
                        .and_then(as_request)
                        .ok_or_else(|| wrong("no request"))?;
                    let chirp = arguments
                        .get(1)
                        .and_then(Value::to_php_string)
                        .unwrap_or_default();
                    let response =
                        action(&controller.services, &request, &chirp.to_string_lossy())?;
                    Ok(ControllerResult::Response(response_handle(response)))
                }),
            )
        })
}
