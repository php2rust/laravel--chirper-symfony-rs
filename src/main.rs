//! Chirper, the demo application of the Laravel Bootcamp, on the Rust port of
//! the Symfony components.
//!
//! It has the routes, the pages and the texts of the original, and works with
//! the database that the original made.

mod config;
mod controller;
mod database;
mod entity;
mod error;
mod kernel;
mod security;
mod services;
mod twig;
mod typed;
mod validation;

use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use mimalloc::MiMalloc;
use php_pdo::PdoInterface;
use php2rs_compatibility_tools::value::Value;
use symfony_http_kernel::exception::Throwable;
use tokio::net::TcpListener;

use crate::config::Config;
use crate::database::Database;
use crate::error::fail;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("chirper: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Throwable> {
    let config = Arc::new(Config::from_env()?);
    let database = Database::open(&config.database)?;
    match env::args().nth(1).as_deref() {
        None => serve(config, database).await,
        Some("chirps:delete-all") => delete_all(&database),
        Some(other) => Err(fail(std::io::Error::other(format!(
            "there is no command {other}"
        )))),
    }
}

async fn serve(config: Arc<Config>, database: Arc<Database>) -> Result<(), Throwable> {
    let listener = TcpListener::bind(config.address).await.map_err(fail)?;
    println!("Chirper is on http://{}", config.address);
    let app = kernel::router(config, database)?;
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).await.map_err(fail)
}

/// The original's command `chirps:delete-all`. The next chirp gets the number 1.
fn delete_all(database: &Arc<Database>) -> Result<(), Throwable> {
    let lease = database.lease()?;
    let count = lease
        .pdo()
        .query_column("select count(*) from chirps")
        .map_err(fail)?;
    lease
        .pdo()
        .exec("delete from chirps; delete from sqlite_sequence where name = 'chirps';")
        .map_err(fail)?;
    let count = if let Value::Int(count) = count {
        count
    } else {
        0
    };
    println!("Successfully deleted {count} chirps.");
    Ok(())
}
