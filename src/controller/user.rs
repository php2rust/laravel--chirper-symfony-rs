//! `App\Controller\UserController`: registration, sign-in and sign-out.

use std::sync::{Arc, LazyLock};

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;
use symfony_password_hasher::PasswordHasherInterface;
use symfony_security_core::user::UserRef;
use symfony_security_http::remember_me::RememberMeHandlerInterface;

use crate::entity::{self, USER};
use crate::error::fail;
use crate::security::{TARGET_PATH, User, Users};
use crate::services::Services;
use crate::twig::render;
use crate::validation::{Rule, Violations, checked, input, redirect};

/// `App\Controller\UserController::class`.
pub const CLASS: &str = "App\\Controller\\UserController";

/// The declared class.
pub fn class() -> Class {
    super::class(
        CLASS,
        &[
            ("showRegister", show_register),
            ("register", register),
            ("showLogin", show_login),
            ("login", login),
            ("logout", logout),
        ],
    )
}

fn show_register(services: &Services, _: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    render(services, "auth/register.html.twig", PhpArray::new())
}

fn show_login(services: &Services, _: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    render(services, "auth/login.html.twig", PhpArray::new())
}

fn text(value: &Value) -> String {
    value
        .to_php_string()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn register(services: &Services, request: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    let field = |name: &str| request.with_mut(|request| input(request, name));
    let (name, email, password) = (field("name")?, field("email")?, field("password")?);
    let confirmation = field("password_confirmation")?;
    let mut violations = Violations::default();
    violations.check("name", &name, [Rule::Required, Rule::Max(255)])?;
    violations.check("email", &email, [Rule::Required])?;
    violations.check_email("email", &email);
    violations.check("email", &email, [Rule::Max(255)])?;
    let users = Users(Arc::clone(&services.entities));
    if !violations.has("email") && users.find_by_email(&text(&email)).map_err(fail)?.is_some() {
        violations.add("email", "The email has already been taken.");
    }
    let rules = [Rule::Required, Rule::Min(8), Rule::Confirmed(confirmation)];
    violations.check("password", &password, rules)?;
    if !violations.is_empty() {
        return violations.response(services, request, "/register");
    }

    let hash = services.hasher.hash(&text(&password), None).map_err(fail)?;
    let now = entity::now();
    let user = entity::new(USER).map_err(fail)?;
    for (property, value) in [
        ("name", name),
        ("email", email),
        ("password", Value::from(hash)),
        ("createdAt", now.clone()),
        ("updatedAt", now),
    ] {
        entity::set(&user, property, value).map_err(fail)?;
    }
    services.entities.persist(&user).map_err(fail)?;
    run_now(services.entities.flush()).map_err(fail)?;
    services.sign_in(Arc::new(User::new(user).map_err(fail)?))?;
    done(services, "/", "Welcome to Chirper!")
}

fn done(services: &Services, path: &str, message: &str) -> Result<Response, Throwable> {
    services
        .flashes()?
        .add("success", Value::from(message))
        .map_err(fail)?;
    redirect(path)
}

/// The hash of a password that nobody has. The check of an unknown address takes the same time as
/// the check of a wrong password, so the time does not tell who has an account.
static NOBODY: LazyLock<String> =
    LazyLock::new(|| crate::config::random_secret().unwrap_or_default());

fn login(services: &Services, request: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    let field = |name: &str| request.with_mut(|request| input(request, name));
    let (email, password) = (field("email")?, field("password")?);
    let mut violations = Violations::default();
    violations.check("email", &email, [Rule::Required])?;
    violations.check_email("email", &email);
    violations.check("password", &password, [Rule::Required])?;
    if !violations.is_empty() {
        return violations.response(services, request, "/login");
    }

    let users = Users(Arc::clone(&services.entities));
    let user = users.find_by_email(&text(&email)).map_err(fail)?;
    let correct = match &user {
        Some(user) => services
            .hasher
            .verify(user.password(), &text(&password), None)
            .map_err(fail)?,
        None => {
            services.hasher.hash(&NOBODY, None).map_err(fail)?;
            false
        }
    };
    let Some(user) = user.filter(|_| correct).map(Arc::new) else {
        violations.add(
            "email",
            "The provided credentials do not match our records.",
        );
        return violations.response(services, request, "/login");
    };

    services.sign_in(Arc::clone(&user))?;
    if request.with_mut(|request| checked(request, "remember"))? {
        services
            .remember_me
            .create_remember_me_cookie(&(user as UserRef))
            .map_err(fail)?;
    }
    let target = services.session()?.remove(TARGET_PATH).map_err(fail)?;
    let target = match target {
        Value::String(path) => path.to_string_lossy().into_owned(),
        _ => "/".to_owned(),
    };
    done(services, &target, "Welcome back!")
}

fn logout(services: &Services, _: &RequestHandle, _: &str) -> Result<Response, Throwable> {
    services.sign_out()?;
    done(services, "/", "You have been logged out.")
}
