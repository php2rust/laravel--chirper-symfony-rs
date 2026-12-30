//! The Twig filter of the application, as the template compiler sees it.
//! `build.rs` includes this file too.

use twig::TwigCallable;
use twig::extension::Extension;
use twig::util::callable_arguments::Parameter;

/// `App\Twig\AppExtension`.
#[derive(Debug)]
pub struct AppExtension;

impl Extension for AppExtension {
    fn name(&self) -> &'static str {
        "App\\Twig\\AppExtension"
    }

    fn filters(&self) -> Vec<TwigCallable> {
        vec![
            TwigCallable::filter("ago", None)
                .rust("crate::twig::ago", vec![Parameter::required("date")]),
        ]
    }
}
