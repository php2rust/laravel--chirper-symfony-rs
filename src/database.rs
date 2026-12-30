//! The SQLite connections, for Doctrine and for the session handler.

use std::sync::{Arc, Mutex, PoisonError};

use php_pdo::Pdo;
use php2rs_compatibility_tools::value::{PhpArray, Thrown};
use php2rs_doctrine_dbal::driver::api::ExceptionConverter;
use php2rs_doctrine_dbal::driver::{
    BoxFuture, Connection as DriverConnection, Driver, PlatformBox, pdo_sqlite,
};
use php2rs_doctrine_dbal::{Connection, Exception, ServerVersionProvider};
use php2rs_doctrine_orm::cache::pool::{ArrayAdapter, CacheItemPool};
use php2rs_doctrine_orm::configuration::Configuration;
use php2rs_doctrine_orm::mapping::UnderscoreNamingStrategy;
use php2rs_doctrine_orm::mapping::driver::AttributeDriver;
use symfony_http_kernel::exception::Throwable;

use crate::entity;
use crate::error::fail;

/// The settings of the other Rust ports. PHP opens its connection with `foreign_keys` only.
const PRAGMAS: &str = "pragma foreign_keys = on; pragma journal_mode = wal; \
    pragma synchronous = normal; pragma busy_timeout = 5000;";

/// A driver whose connection is open already, so that Doctrine and the
/// session handler of a request use the same one.
struct OpenConnection(Pdo);

impl Driver for OpenConnection {
    fn class(&self) -> &str {
        "App\\Doctrine\\OpenConnection"
    }

    fn connect<'a>(
        &'a self,
        _: &'a PhpArray,
    ) -> BoxFuture<'a, Result<Arc<dyn DriverConnection>, Exception>> {
        Box::pin(async { Ok(Arc::clone(self.0.connection())) })
    }

    fn get_database_platform<'a>(
        &'a self,
        version_provider: &'a dyn ServerVersionProvider,
    ) -> BoxFuture<'a, Result<PlatformBox, Exception>> {
        pdo_sqlite::Driver.get_database_platform(version_provider)
    }

    fn get_exception_converter(&self) -> Arc<dyn ExceptionConverter> {
        pdo_sqlite::Driver.get_exception_converter()
    }
}

/// One connection, as PDO and as Doctrine's DBAL.
struct Open {
    pdo: Pdo,
    dbal: Arc<Connection>,
}

/// The database file, its idle connections, and Doctrine's configuration,
/// which keeps the mapping and the parsed queries.
pub struct Database {
    path: String,
    configuration: Configuration,
    idle: Mutex<Vec<Open>>,
}

impl Database {
    /// Opens the file and makes the tables that are not there.
    ///
    /// # Errors
    ///
    /// What the database or the mapping reports.
    pub fn open(path: &str) -> Result<Arc<Self>, Throwable> {
        let database = Arc::new(Self {
            path: path.to_owned(),
            configuration: configuration().map_err(fail)?,
            idle: Mutex::default(),
        });
        let lease = database.lease()?;
        let schema = include_str!("../schema.sql");
        php_pdo::PdoInterface::exec(lease.pdo(), schema).map_err(fail)?;
        drop(lease);
        Ok(database)
    }

    /// The configuration of the entity managers.
    pub fn configuration(&self) -> Configuration {
        self.configuration.clone()
    }

    /// The last connection that a request gave back, or a new one. The server
    /// limits the requests that run at once, and so the connections.
    ///
    /// # Errors
    ///
    /// SQLite cannot open the file.
    pub fn lease(self: &Arc<Self>) -> Result<Lease, Throwable> {
        let idle = self
            .idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop();
        let open = match idle {
            Some(open) => open,
            None => self.connect()?,
        };
        Ok(Lease {
            open: Some(open),
            database: Arc::clone(self),
        })
    }

    fn connect(&self) -> Result<Open, Throwable> {
        let pdo = Pdo::new(&format!("sqlite:{}", self.path), None, None).map_err(fail)?;
        php_pdo::PdoInterface::exec(&pdo, PRAGMAS).map_err(fail)?;
        let driver = Arc::new(OpenConnection(pdo.clone()));
        let dbal = Arc::new(Connection::new(PhpArray::new(), driver, None));
        Ok(Open { pdo, dbal })
    }
}

/// A connection for one request. It goes back when this is dropped.
pub struct Lease {
    open: Option<Open>,
    database: Arc<Database>,
}

impl Lease {
    fn open(&self) -> &Open {
        self.open
            .as_ref()
            .expect("the connection is there until the drop")
    }

    /// The connection as PDO.
    pub fn pdo(&self) -> &Pdo {
        &self.open().pdo
    }

    /// The connection as DBAL.
    pub fn dbal(&self) -> &Arc<Connection> {
        &self.open().dbal
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // A connection with an open transaction is closed, and SQLite rolls back.
        if let Some(open) = self.open.take()
            && !open.dbal.is_transaction_active()
        {
            self.database
                .idle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(open);
        }
    }
}

fn configuration() -> Result<Configuration, Thrown> {
    entity::register();
    let configuration = Configuration::new();
    configuration
        .set_metadata_driver_impl(Arc::new(AttributeDriver::new(entity::classes(), true)?));
    configuration.set_naming_strategy(Arc::new(UnderscoreNamingStrategy::default()));
    configuration.enable_native_lazy_objects(true)?;
    let cache: Arc<dyn CacheItemPool> = Arc::new(ArrayAdapter::new());
    configuration.set_metadata_cache(Arc::clone(&cache));
    configuration.set_query_cache(cache);
    Ok(configuration)
}
