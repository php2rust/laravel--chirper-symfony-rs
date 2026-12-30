//! The services of one request, as Symfony's container makes them.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_dbal::driver::NativeConnection;
use php2rs_doctrine_orm::entity_manager::EntityManager;
use symfony_http_foundation::request_stack::RequestStack;
use symfony_http_foundation::session::flash::flash_bag_interface::FlashBagInterface;
use symfony_http_foundation::session::session_factory::SessionFactory;
use symfony_http_foundation::session::session_factory_interface::SessionFactoryInterface;
use symfony_http_foundation::session::session_interface::SessionInterface;
use symfony_http_foundation::session::storage::handler::pdo_session_handler::{
    LOCK_NONE, Options, PdoOrDsn, PdoSessionHandler,
};
use symfony_http_foundation::session::storage::native_session_storage::SaveHandler;
use symfony_http_foundation::session::storage::native_session_storage_factory::NativeSessionStorageFactory;
use symfony_http_kernel::exception::Throwable;
use symfony_password_hasher::NativePasswordHasher;
use symfony_property_access::PropertyAccess;
use symfony_security_core::authentication::token::storage::token_storage::TokenStorage;
use symfony_security_core::signature::SignatureHasher;
use symfony_security_csrf::csrf_token_manager::{CsrfTokenManager, Namespace};
use symfony_security_csrf::token_storage::session_token_storage::SessionTokenStorage;
use symfony_security_http::remember_me::{RememberMeOptions, SignatureRememberMeHandler};

use crate::config::Config;
use crate::database::{Database, Lease};
use crate::error::fail;
use crate::security::Users;

/// The name of the session cookie.
const SESSION_COOKIE: &str = "chirper_session";
/// The name of the "Remember me" cookie.
pub const REMEMBER_COOKIE: &str = "chirper_remember";
/// A session ends after two hours without a request, as in the original.
const SESSION_LIFETIME: i64 = 2 * 60 * 60;

/// What the controllers and the listeners use.
pub struct Services {
    /// The current request.
    pub requests: RequestStack,
    /// `doctrine.orm.entity_manager`.
    pub entities: Arc<EntityManager>,
    /// `security.token_storage`.
    pub tokens: Arc<TokenStorage>,
    /// `security.csrf.token_manager`.
    pub csrf: Arc<CsrfTokenManager>,
    /// The tokens of the session, to remove them when a person signs in.
    pub csrf_storage: Arc<SessionTokenStorage>,
    /// `security.password_hasher`.
    pub hasher: NativePasswordHasher,
    /// `security.authenticator.remember_me_handler`.
    pub remember_me: SignatureRememberMeHandler,
    config: Arc<Config>,
    lease: Lease,
}

impl Services {
    /// The services for a new request.
    ///
    /// # Errors
    ///
    /// SQLite cannot open the file, or a wrong setting.
    pub fn new(config: &Arc<Config>, database: &Arc<Database>) -> Result<Self, Throwable> {
        let lease = database.lease()?;
        let requests = RequestStack::default();
        let entities =
            EntityManager::create(Arc::clone(lease.dbal()), database.configuration(), None)
                .map_err(fail)?;
        let csrf_storage = Arc::new(SessionTokenStorage::new(requests.clone(), None));
        let csrf = Arc::new(CsrfTokenManager::new(
            None,
            Some(Arc::clone(&csrf_storage) as _),
            Namespace::RequestStack(requests.clone()),
        ));
        // A new password makes the old cookies invalid.
        let signature = SignatureHasher::new(
            Arc::new(PropertyAccess::create_property_accessor()),
            vec!["password".to_owned()],
            config.secret.as_bytes(),
            None,
            None,
        )
        .map_err(fail)?;
        let remember_me = SignatureRememberMeHandler::new(
            Arc::new(signature),
            Arc::new(Users(Arc::clone(&entities))),
            requests.clone(),
            RememberMeOptions {
                name: REMEMBER_COOKIE.to_owned(),
                secure: Some(config.https),
                samesite: Some("lax".to_owned()),
                ..RememberMeOptions::default()
            },
            None,
        );
        Ok(Self {
            requests,
            entities,
            tokens: Arc::new(TokenStorage::new()),
            csrf,
            csrf_storage,
            hasher: NativePasswordHasher::new(None, None, Some(config.bcrypt_cost), None)
                .map_err(fail)?,
            remember_me,
            config: Arc::clone(config),
            lease,
        })
    }

    /// The connection of the request, for typed SQL.
    pub fn sqlite(&self) -> NativeConnection {
        self.lease.pdo().connection().get_native_connection()
    }

    /// The options of the session, for its storage and its listener.
    pub fn session_options(config: &Config) -> PhpArray {
        [
            ("name", Value::from(SESSION_COOKIE)),
            // As in the framework bundle: the response has its own `Cache-Control`.
            ("cache_limiter", Value::from("0")),
            ("cookie_secure", Value::Bool(config.https)),
            ("cookie_httponly", Value::Bool(true)),
            ("cookie_samesite", Value::from("lax")),
            ("gc_maxlifetime", Value::Int(SESSION_LIFETIME)),
            // Like Laravel: 2 requests in 100 also remove the old sessions.
            ("gc_probability", Value::Int(2)),
            ("gc_divisor", Value::Int(100)),
        ]
        .into_iter()
        .collect()
    }

    /// `session.factory`: a session in the database.
    ///
    /// # Errors
    ///
    /// What the handler reports.
    pub fn create_session(&self) -> Result<Arc<dyn SessionInterface>, Throwable> {
        let handler = PdoSessionHandler::new(
            PdoOrDsn::Pdo(Arc::new(self.lease.pdo().clone())),
            Options {
                db_table: "sf_sessions".to_owned(),
                // Laravel does not lock a session. The default of Symfony would let one
                // request at a time use the SQLite file.
                lock_mode: LOCK_NONE,
                ..Options::default()
            },
        )
        .map_err(fail)?;
        let storage = NativeSessionStorageFactory::new(
            Self::session_options(&self.config),
            Some(SaveHandler::Handler(Arc::new(handler))),
            None,
            false,
        );
        SessionFactory::new(self.requests.clone(), Arc::new(storage), None, None)
            .create_session()
            .map_err(fail)
    }

    /// `$requestStack->getSession()`.
    ///
    /// # Errors
    ///
    /// What the session reports.
    pub fn session(&self) -> Result<Arc<dyn SessionInterface>, Throwable> {
        self.requests.get_session().map_err(fail)
    }

    /// `$session->getFlashBag()`.
    ///
    /// # Errors
    ///
    /// What the session reports.
    pub fn flashes(&self) -> Result<Arc<dyn FlashBagInterface>, Throwable> {
        let session = self.session()?;
        let session = session
            .as_flash_bag_aware()
            .ok_or_else(|| fail(std::io::Error::other("the session has no flash bag")))?;
        session.get_flash_bag().map_err(fail)
    }
}
