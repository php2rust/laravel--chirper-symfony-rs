//! Who is signed in, and the checks before a controller runs.
//!
//! The original has middleware for this. Here one `kernel.request` listener
//! does it, with Symfony's token storage, CSRF tokens and "Remember me"
//! handler. It is not Symfony's firewall: a session keeps only the number of
//! the user, as in Laravel, and not a serialized token.

use std::any::Any;
use std::sync::{Arc, LazyLock};

use php2rs_compatibility_tools::value::reflection::{ClassInfo, MethodInfo};
use php2rs_compatibility_tools::value::{Object, PhpArray, PhpObject, Thrown, Value};
use php2rs_doctrine_orm::entity_manager::EntityManager;
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::redirect_response::RedirectResponse;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::event::RequestEvent;
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::http_kernel::response_handle;
use symfony_security_core::Error;
use symfony_security_core::authentication::token::UsernamePasswordToken;
use symfony_security_core::authentication::token::storage::token_storage::TokenStorageInterface;
use symfony_security_core::exception::Class;
use symfony_security_core::user::user_provider_interface::UserProviderInterface;
use symfony_security_core::user::{UserInterface, UserRef};
use symfony_security_csrf::token_storage::ClearableTokenStorageInterface;
use symfony_security_csrf::{CsrfToken, CsrfTokenManagerInterface};
use symfony_security_http::remember_me::{RememberMeDetails, RememberMeHandlerInterface};

use crate::entity::{self, USER};
use crate::error::{abort, fail};
use crate::services::{REMEMBER_COOKIE, Services};
use crate::validation::{input, wants_json};

/// The route default that names the visitors a route is for.
pub const ACCESS: &str = "_access";
/// The page that a guest asked for, to go there after the sign-in.
pub const TARGET_PATH: &str = "_security.main.target_path";
/// The id of the CSRF token of all forms.
pub const CSRF_ID: &str = "app";
/// The number of the signed-in user, in the session.
const SESSION_USER: &str = "user_id";

/// The signed-in person, as the templates and Symfony's security see them.
#[derive(Debug)]
pub struct User {
    /// `users.id`.
    pub id: i64,
    /// The row, for Doctrine.
    pub entity: Object,
    name: String,
    email: String,
    password: String,
}

/// The property accessor asks which methods there are.
static CLASS: LazyLock<ClassInfo> = LazyLock::new(|| {
    ["getId", "getName", "getPassword"]
        .into_iter()
        .fold(ClassInfo::new(USER), |class, name| {
            class.method(MethodInfo::new(name))
        })
});

impl User {
    /// The name to show.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The stored hash of the password.
    pub fn password(&self) -> &str {
        &self.password
    }

    /// The user of a row.
    ///
    /// # Errors
    ///
    /// What the load of a lazy object reports.
    pub fn new(entity: Object) -> Result<Self, Thrown> {
        let text = |property| -> Result<String, Thrown> {
            let value = entity::get(&entity, property)?;
            Ok(value
                .to_php_string()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned())
        };
        let (name, email, password) = (text("name")?, text("email")?, text("password")?);
        let Value::Int(id) = entity::get(&entity, "id")? else {
            return Err(Thrown::new("TypeError", "a user without a number", 0));
        };
        Ok(Self {
            id,
            entity,
            name,
            email,
            password,
        })
    }
}

impl PhpObject for User {
    fn class(&self) -> &str {
        USER
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn class_info(&self) -> Option<&ClassInfo> {
        Some(&CLASS)
    }

    fn methods(&self) -> Vec<String> {
        CLASS
            .methods
            .iter()
            .map(|method| method.name.clone())
            .collect()
    }

    fn call_method(&self, name: &str, _: &[Value]) -> Option<Result<Value, Thrown>> {
        Some(Ok(match name.to_ascii_lowercase().as_str() {
            "getid" => Value::Int(self.id),
            "getname" => Value::from(self.name.as_str()),
            "getpassword" => Value::from(self.password.as_str()),
            _ => return None,
        }))
    }
}

impl UserInterface for User {
    fn get_roles(&self) -> Vec<String> {
        vec!["ROLE_USER".to_owned()]
    }

    fn get_user_identifier(&self) -> String {
        self.email.clone()
    }
}

/// `App\Repository\UserRepository`, for the "Remember me" handler.
pub struct Users(pub Arc<EntityManager>);

impl Users {
    /// `findOneBy(['email' => $email])`. Upper and lower case are different, as in the original.
    ///
    /// # Errors
    ///
    /// What the database reports.
    pub fn find_by_email(&self, email: &str) -> Result<Option<User>, Thrown> {
        let criteria = PhpArray::from_iter([("email", Value::from(email))]);
        let users = self.0.get_repository(USER)?;
        run_now(users.find_one_by(&criteria, None))?
            .map(User::new)
            .transpose()
    }
}

impl UserProviderInterface for Users {
    fn refresh_user(&self, user: &UserRef) -> Result<UserRef, Error> {
        self.load_user_by_identifier(&user.get_user_identifier())
    }

    fn supports_class(&self, class: &str) -> bool {
        class == USER
    }

    fn load_user_by_identifier(&self, identifier: &str) -> Result<UserRef, Error> {
        match self.find_by_email(identifier).map_err(Error::thrown)? {
            Some(user) => Ok(Arc::new(user)),
            None => Err(Error::new(
                Class::UserNotFound(Some(identifier.to_owned())),
                "There is no such user.",
            )),
        }
    }
}

impl Services {
    /// `$this->getUser()`.
    ///
    /// # Errors
    ///
    /// What the token storage reports.
    pub fn user(&self) -> Result<Option<Arc<User>>, Throwable> {
        let token = self.tokens.get_token().map_err(fail)?;
        let user: Option<Arc<dyn Any + Send + Sync>> = token
            .and_then(|token| token.get_user())
            .map(|user| user as _);
        Ok(user.and_then(|user| user.downcast().ok()))
    }

    fn set_user(&self, user: Arc<User>) -> Result<(), Throwable> {
        let roles = user.get_roles();
        let token = UsernamePasswordToken::new(user, "main", roles).map_err(fail)?;
        self.tokens.set_token(Some(token.into_ref())).map_err(fail)
    }

    /// Signs the person in: a new session number, so that nobody can prepare
    /// one for them, and a new CSRF token.
    ///
    /// # Errors
    ///
    /// What the session reports.
    pub fn sign_in(&self, user: Arc<User>) -> Result<(), Throwable> {
        let session = self.session()?;
        session.migrate(true, None).map_err(fail)?;
        self.csrf_storage.clear().map_err(fail)?;
        session
            .set(SESSION_USER, Value::Int(user.id))
            .map_err(fail)?;
        self.set_user(user)
    }

    /// Signs the person out and removes the session.
    ///
    /// # Errors
    ///
    /// What the session reports.
    pub fn sign_out(&self) -> Result<(), Throwable> {
        self.tokens.set_token(None).map_err(fail)?;
        self.session()?.invalidate(None).map_err(fail)?;
        self.remember_me.clear_remember_me_cookie().map_err(fail)
    }

    /// Finds the person of the session, or else of the "Remember me" cookie.
    fn load_user(&self, request: &RequestHandle) -> Result<(), Throwable> {
        if request
            .with_mut(Request::has_previous_session)
            .map_err(fail)?
        {
            let session = self.session()?;
            if let id @ Value::Int(_) = session.get(SESSION_USER, Value::Null).map_err(fail)?
                && let Some(user) = run_now(self.entities.find(USER, id)).map_err(fail)?
            {
                return self.set_user(Arc::new(User::new(user).map_err(fail)?));
            }
        }
        let cookie = request.with(|request| request.cookies().get(REMEMBER_COOKIE, Value::Null));
        match cookie.map_err(fail)? {
            Value::String(cookie) => self.remember(&cookie.to_string_lossy()),
            _ => Ok(()),
        }
    }

    fn remember(&self, cookie: &str) -> Result<(), Throwable> {
        let user = RememberMeDetails::from_raw_cookie(cookie)
            .and_then(|details| self.remember_me.consume_remember_me_cookie(&details));
        let user: Arc<dyn Any + Send + Sync> = match user {
            Ok(user) => user,
            // A wrong or old cookie: the visitor is a guest.
            Err(_) => return self.remember_me.clear_remember_me_cookie().map_err(fail),
        };
        match user.downcast::<User>() {
            Ok(user) => self.sign_in(user),
            Err(_) => Ok(()),
        }
    }

    /// The `kernel.request` listener, after the router: the CSRF token, the
    /// signed-in person, and whether the route is for them.
    ///
    /// # Errors
    ///
    /// 419 without a correct CSRF token, 401 for a guest that wants JSON.
    pub fn guard(&self, event: &mut RequestEvent) -> Result<(), Throwable> {
        if !event.is_main_request() {
            return Ok(());
        }
        let request = event.get_request().clone();
        self.check_csrf(&request)?;
        self.load_user(&request)?;
        let signed_in = self.user()?.is_some();
        let access = request.with(|request| request.attributes().get(ACCESS, Value::Null));
        let to = match access.to_php_string().unwrap_or_default().as_bytes() {
            b"user" if !signed_in => {
                if request.with_mut(wants_json)? {
                    return Err(abort(401, "Unauthenticated."));
                }
                if request
                    .with_mut(|request| request.is_method("GET"))
                    .map_err(fail)?
                {
                    let url = request.with_mut(Request::get_request_uri).map_err(fail)?;
                    self.session()?
                        .set(TARGET_PATH, Value::String(url))
                        .map_err(fail)?;
                }
                "/login"
            }
            b"guest" if signed_in => "/",
            _ => return Ok(()),
        };
        let response = RedirectResponse::new(to, 302, Vec::<(&str, &str)>::new()).map_err(fail)?;
        event.set_response(response_handle(response.into()));
        Ok(())
    }

    // The token manager reads the request too, so no closure here keeps it locked.
    fn check_csrf(&self, request: &RequestHandle) -> Result<(), Throwable> {
        if request
            .with_mut(|request| request.is_method_safe())
            .map_err(fail)?
        {
            return Ok(());
        }
        let token = match request.with_mut(|request| input(request, "_token"))? {
            Value::String(token) => Some(token),
            _ => request.with(|request| request.headers().get("X-CSRF-TOKEN", None)),
        };
        let token = token.map(|token| token.to_string_lossy().into_owned());
        let token = CsrfToken::new(CSRF_ID, token.as_deref());
        if self.csrf.is_token_valid(&token).map_err(fail)? {
            return Ok(());
        }
        Err(abort(419, "Page Expired"))
    }
}
