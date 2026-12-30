//! The settings, from environment variables.

use std::env;
use std::net::SocketAddr;

use symfony_http_kernel::exception::Throwable;

use crate::error::fail;

/// The settings of the program.
#[derive(Debug)]
pub struct Config {
    /// `BIND_ADDR`: the address of the server.
    pub address: SocketAddr,
    /// `DATABASE_PATH`: the SQLite file.
    pub database: String,
    /// `STATIC_DIR`: the folder of the CSS file and the icon.
    pub static_dir: String,
    /// `APP_SECRET`: signs the "Remember me" cookies.
    pub secret: String,
    /// `APP_URL` starts with `https://`: the cookies are for HTTPS only.
    pub https: bool,
    /// `BCRYPT_ROUNDS`: 12, as in Laravel 12.
    pub bcrypt_cost: i64,
    /// `MAX_CHILDREN`: how many requests run at once, as `pm.max_children` of PHP-FPM.
    pub max_children: usize,
}

fn setting<T: std::str::FromStr>(name: &str, default: T) -> Result<T, Throwable> {
    match env::var(name) {
        Err(_) => Ok(default),
        Ok(text) => text.parse().map_err(|_| {
            fail(std::io::Error::other(format!(
                "{name} has a wrong value: {text}"
            )))
        }),
    }
}

impl Config {
    /// Reads the environment.
    ///
    /// # Errors
    ///
    /// A variable with a wrong value.
    pub fn from_env() -> Result<Self, Throwable> {
        let mut secret: String = setting("APP_SECRET", String::new())?;
        if secret.is_empty() {
            eprintln!("APP_SECRET is not set: \"Remember me\" ends when the server stops.");
            secret = random_secret()?;
        }
        Ok(Self {
            address: setting("BIND_ADDR", SocketAddr::from(([127, 0, 0, 1], 8080)))?,
            database: setting("DATABASE_PATH", "database.sqlite".to_owned())?,
            static_dir: setting("STATIC_DIR", "static".to_owned())?,
            secret,
            https: env::var("APP_URL").is_ok_and(|url| url.starts_with("https://")),
            bcrypt_cost: setting("BCRYPT_ROUNDS", 12)?,
            max_children: setting("MAX_CHILDREN", 10)?,
        })
    }
}

/// A secret for this run only.
///
/// # Errors
///
/// The system gives no random bytes.
pub fn random_secret() -> Result<String, Throwable> {
    use symfony_security_csrf::token_generator::token_generator_interface::TokenGeneratorInterface;
    use symfony_security_csrf::token_generator::uri_safe_token_generator::UriSafeTokenGenerator;
    UriSafeTokenGenerator::default()
        .generate_token()
        .map_err(fail)
}
