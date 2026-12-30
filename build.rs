//! Compiles the Twig templates to Rust code, so the program does not read them
//! while it runs, and a mistake in a template is a build error.

#[path = "src/twig/callables.rs"]
mod callables;

use std::error::Error;
use std::path::Path;
use std::rc::Rc;
use std::{env, fs};

use symfony_twig_bridge::extension::CsrfExtension;
use twig::environment::Autoescape;
use twig::{Environment, EnvironmentOptions, compiler};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=templates");
    println!("cargo::rerun-if-changed=src/twig/callables.rs");
    let mut sources = Vec::new();
    collect(Path::new("templates"), "", &mut sources)?;
    sources.sort();
    let options = EnvironmentOptions {
        autoescape: Autoescape::Name,
        ..EnvironmentOptions::default()
    };
    let environment = Environment::with_options(
        vec![Rc::new(callables::AppExtension), Rc::new(CsrfExtension)],
        options,
    )
    .map_err(|error| error.to_string())?;
    let code = compiler::compile_set(&environment, &sources).map_err(|error| error.to_string())?;
    fs::write(Path::new(&env::var("OUT_DIR")?).join("templates.rs"), code)?;
    Ok(())
}

/// The `.twig` files under `dir`, by their path from `templates/`.
fn collect(
    dir: &Path,
    prefix: &str,
    sources: &mut Vec<(Vec<u8>, Vec<u8>)>,
) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            collect(&path, &format!("{prefix}{file}/"), sources)?;
        } else if file.ends_with(".twig") {
            sources.push((format!("{prefix}{file}").into_bytes(), fs::read(&path)?));
        }
    }
    Ok(())
}
