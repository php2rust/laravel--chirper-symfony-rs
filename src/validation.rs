//! Reads the fields of a form and checks them with Symfony's validator. The
//! texts are Laravel's.

use std::sync::{Arc, LazyLock};

use email_validator::EmailValidator;
use email_validator::validation::RfcValidation;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Value};
use symfony_http_foundation::json_response::JsonResponse;
use symfony_http_foundation::redirect_response::RedirectResponse;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::exception::Throwable;
use symfony_validator::ConstraintRef;
use symfony_validator::constraints::Common;
use symfony_validator::constraints::abstract_comparison::ComparisonOptions;
use symfony_validator::constraints::comparisons::IdenticalTo;
use symfony_validator::constraints::length::{Length, LengthOptions};
use symfony_validator::constraints::not_blank::{NotBlank, NotBlankOptions};
use symfony_validator::constraints::type_constraint::Type;
use symfony_validator::validation;
use symfony_validator::validator::recursive_validator::RecursiveValidator;
use symfony_validator::validator::{Constraints, ValidatorInterface};

use crate::error::fail;
use crate::services::Services;

static VALIDATOR: LazyLock<Arc<RecursiveValidator>> = LazyLock::new(validation::create_validator);

/// `$request->expectsJson()`.
///
/// # Errors
///
/// What the request reports.
pub fn wants_json(request: &mut Request) -> Result<bool, Throwable> {
    let accepts = request.get_acceptable_content_types().map_err(fail)?;
    let first = accepts.first().map(PhpString::as_bytes);
    let any = matches!(first, None | Some(b"*/*" | b"*"));
    let json = first.is_some_and(|first| {
        let first = first.to_ascii_lowercase();
        first.ends_with(b"/json") || first.ends_with(b"+json")
    });
    Ok(json || (any && request.is_xml_http_request()))
}

/// A field as Laravel gives it: without spaces at the ends, and null when it
/// is empty. A password keeps its spaces.
///
/// # Errors
///
/// The body is not correct JSON.
pub fn input(request: &mut Request, name: &str) -> Result<Value, Throwable> {
    let is_json = request
        .headers()
        .get("Content-Type", None)
        .is_some_and(|ty| ty.as_bytes().starts_with(b"application/json"));
    let fields = if is_json {
        request.get_payload().map_err(fail)?.all().clone()
    } else {
        request.request().all().clone()
    };
    let value = fields.get(&Key::from(name)).cloned().unwrap_or(Value::Null);
    let Value::String(text) = value else {
        return Ok(value);
    };
    let text = if name.starts_with("password") {
        text
    } else {
        trim(&text)
    };
    Ok(if text.as_bytes().is_empty() {
        Value::Null
    } else {
        Value::String(text)
    })
}

/// Laravel's `Str::trim()`.
fn trim(text: &PhpString) -> PhpString {
    let extra = ['\0', '\u{180e}', '\u{200b}', '\u{200e}', '\u{feff}'];
    match std::str::from_utf8(text.as_bytes()) {
        Ok(text) => text
            .trim_matches(|c: char| c.is_whitespace() || extra.contains(&c))
            .into(),
        Err(_) => text.clone(),
    }
}

/// `$request->boolean($name)`.
///
/// # Errors
///
/// As [`input`].
pub fn checked(request: &mut Request, name: &str) -> Result<bool, Throwable> {
    let value = input(request, name)?.to_php_string().unwrap_or_default();
    let value = value.as_bytes().to_ascii_lowercase();
    Ok(matches!(value.as_slice(), b"1" | b"true" | b"on" | b"yes"))
}

/// A rule of a field, with its message.
pub enum Rule<'a> {
    /// `required`.
    Required,
    /// `required`, with a text of the application.
    RequiredWith(&'a str),
    /// `min:8`.
    Min(i64),
    /// `max:255`.
    Max(i64),
    /// `max:255`, with a text of the application.
    MaxWith(i64, &'a str),
    /// `confirmed`: the value of the second field.
    Confirmed(Value),
}

/// `The $name field ...`, as Laravel writes it.
fn constraint(name: &str, rule: Rule<'_>) -> Result<ConstraintRef, Throwable> {
    let say = |rest: &str| Some(format!("The {name} field {rest}"));
    let length = |options: LengthOptions| -> Result<ConstraintRef, Throwable> {
        Ok(Arc::new(Length::new(options).map_err(fail)?))
    };
    let max = |max, max_message| {
        length(LengthOptions {
            max: Some(max),
            max_message,
            ..LengthOptions::default()
        })
    };
    let required = |message| -> ConstraintRef {
        Arc::new(NotBlank::new(NotBlankOptions {
            message,
            ..NotBlankOptions::default()
        }))
    };
    Ok(match rule {
        Rule::Required => required(say("is required.")),
        Rule::RequiredWith(message) => required(Some(message.to_owned())),
        Rule::Min(min) => {
            let min_message = say(&format!("must be at least {min} characters."));
            length(LengthOptions {
                min: Some(min),
                min_message,
                ..LengthOptions::default()
            })?
        }
        Rule::Max(limit) => max(
            limit,
            say(&format!("must not be greater than {limit} characters.")),
        )?,
        Rule::MaxWith(limit, message) => max(limit, Some(message.to_owned()))?,
        Rule::Confirmed(value) => {
            let message = say("confirmation does not match.");
            // `IdenticalTo` does not take null. No password that comes here is empty.
            let value = if value == Value::Null {
                "".into()
            } else {
                value
            };
            let options = ComparisonOptions {
                value,
                message,
                ..ComparisonOptions::default()
            };
            Arc::new(IdenticalTo::new(options).map_err(fail)?)
        }
    })
}

/// The messages of each field that has some.
#[derive(Debug, Default)]
pub struct Violations(PhpArray);

impl Violations {
    /// Adds a message.
    pub fn add(&mut self, field: &str, message: impl Into<Value>) {
        let mut messages = match self.0.get(&Key::from(field)) {
            Some(Value::Array(messages)) => messages.clone(),
            _ => PhpArray::new(),
        };
        // It fails only when an array has the largest key already.
        let _ = messages.push(message.into());
        self.0.insert(field, Value::Array(messages));
    }

    /// Laravel's `email` rule: the rules of RFC 5322. Symfony's `Email` constraint uses the same
    /// library, but its modes are more strict or less strict than Laravel.
    pub fn check_email(&mut self, name: &str, value: &Value) {
        if let Value::String(email) = value
            && !EmailValidator::new().is_valid(email.as_bytes(), &mut RfcValidation::new())
        {
            self.add(
                name,
                format!("The {name} field must be a valid email address."),
            );
        }
    }

    /// Whether the field has a message.
    pub fn has(&self, field: &str) -> bool {
        self.0.get(&Key::from(field)).is_some()
    }

    /// Whether there is no message.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Checks one field.
    ///
    /// # Errors
    ///
    /// What the validator reports.
    pub fn check<'a>(
        &mut self,
        name: &str,
        value: &Value,
        rules: impl IntoIterator<Item = Rule<'a>>,
    ) -> Result<(), Throwable> {
        // The other rules need a text.
        let constraints = if matches!(value, Value::Null | Value::String(_)) {
            let rules = rules.into_iter().map(|rule| constraint(name, rule));
            rules.collect::<Result<Vec<_>, _>>()?
        } else if self.has(name) {
            return Ok(());
        } else {
            let message = Some(format!("The {name} field must be a string."));
            let string = Type::new(Some("string".into()), message, Common::default());
            vec![Arc::new(string.map_err(fail)?) as ConstraintRef]
        };
        // A field without a value fails `NotBlank` only: the other constraints skip null.
        let constraints = Some(Constraints::List(constraints));
        let found = VALIDATOR.validate(value, constraints, None).map_err(fail)?;
        for violation in found.iter() {
            self.add(name, violation.get_message().to_value());
        }
        Ok(())
    }

    /// The answer for a form with mistakes: back to the form, with the
    /// messages and the fields, or JSON.
    ///
    /// # Errors
    ///
    /// What the session reports.
    pub fn response(
        self,
        services: &Services,
        request: &RequestHandle,
        form: &str,
    ) -> Result<Response, Throwable> {
        if request.with_mut(wants_json)? {
            return self.json();
        }
        let mut old = PhpArray::new();
        for name in ["name", "email", "message"] {
            let sent = request.with(|request| request.request().has(name));
            let value = request.with_mut(|request| input(request, name))?;
            // No field of a page can show an array.
            if sent && matches!(value, Value::Null | Value::String(_)) {
                old.insert(name, value);
            }
        }
        let flashes = services.flashes()?;
        flashes.set("errors", Value::Array(self.0)).map_err(fail)?;
        flashes.set("old", Value::Array(old)).map_err(fail)?;
        redirect(&request.with_mut(|request| back(request, form))?)
    }

    fn json(self) -> Result<Response, Throwable> {
        let messages: Vec<&Value> = self
            .0
            .values()
            .filter_map(|messages| match messages {
                Value::Array(messages) => Some(messages.values()),
                _ => None,
            })
            .flatten()
            .collect();
        let first = messages.first().and_then(|message| message.to_php_string());
        let mut summary = first.unwrap_or_default().to_string_lossy().into_owned();
        match messages.len() {
            0 | 1 => {}
            2 => summary.push_str(" (and 1 more error)"),
            count => summary.push_str(&format!(" (and {} more errors)", count - 1)),
        }
        let body = [
            ("message", Value::from(summary)),
            ("errors", Value::Array(self.0)),
        ];
        let body = Value::Array(PhpArray::from_iter(body));
        let response = JsonResponse::new(body, 422, Vec::<(&str, &str)>::new(), false);
        Ok(response.map_err(fail)?.into())
    }
}

/// The page that the visitor came from, when it is of this site; else the page of the form.
fn back(request: &mut Request, form: &str) -> Result<String, Throwable> {
    let site = request.get_scheme_and_http_host().map_err(fail)?;
    let referer = request.headers().get("Referer", None).unwrap_or_default();
    let path = referer
        .as_bytes()
        .strip_prefix(site.as_bytes())
        .filter(|path| path.starts_with(b"/") && !path.starts_with(b"//"));
    Ok(path.map_or(form.into(), |path| {
        String::from_utf8_lossy(path).into_owned()
    }))
}

/// `$this->redirect($path)`.
///
/// # Errors
///
/// The path is empty.
pub fn redirect(path: &str) -> Result<Response, Throwable> {
    let response = RedirectResponse::new(path, 302, Vec::<(&str, &str)>::new());
    Ok(response.map_err(fail)?.into())
}
