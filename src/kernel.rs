//! The kernel of each request, and the server in front of it.
//!
//! `symfony-runtime` runs each request as PHP-FPM does: on its own thread, with
//! a new kernel. The routes, the controller classes and Doctrine's mapping are
//! made one time.

use std::sync::Arc;

use axum::Router;
use axum::extract::Request as HttpRequest;
use axum::routing::any;
use php2rs_compatibility_tools::value::{Handle, PhpArray, Value};
use psr_container::ContainerInterface;
use symfony_event_dispatcher::{
    CompiledEventDispatcher, EventSubscriber, Listener, ListenerMap, Throwable as ListenerError,
};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::sapi::Ini;
use symfony_http_foundation::session::session_interface::SessionInterface;
use symfony_http_kernel::argument_resolver::ArgumentResolver;
use symfony_http_kernel::container_controller_resolver::{
    ContainerControllerResolver, ControllerContainer, DependencyInjectionContainer,
};
use symfony_http_kernel::controller_resolver::ClassRegistry;
use symfony_http_kernel::event::{ExceptionEvent, RequestEvent};
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::http_kernel::{HttpKernel, KernelEvents, Options as KernelOptions};
use symfony_http_kernel::response_listener::ResponseListener;
use symfony_http_kernel::router_listener::{Matcher, Options as RouterOptions, RouterListener};
use symfony_http_kernel::session_listener::{AbstractSessionListener, SessionSource};
use symfony_routing::exception::Error as RoutingError;
use symfony_routing::request_context::RequestContext;
use symfony_routing::route::Route;
use symfony_routing::route_collection::RouteCollection;
use symfony_routing::url_matcher::UrlMatcher;
use symfony_runtime::http_kernel_runner::RunnableKernel;
use symfony_runtime::server::{FrontController, ServerConfig};
use symfony_security_http::remember_me::ResponseListener as RememberMeListener;
use tower_http::services::ServeDir;

use crate::config::Config;
use crate::controller::{ControllerObject, chirp, user};
use crate::database::Database;
use crate::error::{fail, on_exception};
use crate::security::ACCESS;
use crate::services::Services;

/// The routes of the original's `routes/web.php`: name, method, path, controller, method of it,
/// and the visitors it is for.
const ROUTES: [(&str, &str, &str, &str, &str, &str); 10] = [
    ("home", "GET", "/", chirp::CLASS, "index", "all"),
    (
        "chirps_store",
        "POST",
        "/chirps",
        chirp::CLASS,
        "store",
        "user",
    ),
    (
        "chirps_edit",
        "GET",
        "/chirps/{chirp}/edit",
        chirp::CLASS,
        "edit",
        "user",
    ),
    (
        "chirps_update",
        "PUT",
        "/chirps/{chirp}",
        chirp::CLASS,
        "update",
        "user",
    ),
    (
        "chirps_destroy",
        "DELETE",
        "/chirps/{chirp}",
        chirp::CLASS,
        "destroy",
        "user",
    ),
    (
        "register",
        "GET",
        "/register",
        user::CLASS,
        "showRegister",
        "guest",
    ),
    (
        "register_store",
        "POST",
        "/register",
        user::CLASS,
        "register",
        "guest",
    ),
    ("login", "GET", "/login", user::CLASS, "showLogin", "guest"),
    (
        "login_store",
        "POST",
        "/login",
        user::CLASS,
        "login",
        "guest",
    ),
    ("logout", "POST", "/logout", user::CLASS, "logout", "user"),
];

fn routes() -> Result<RouteCollection, RoutingError> {
    let mut routes = RouteCollection::new();
    for (name, method, path, class, action, access) in ROUTES {
        let mut route = Route::new(path)?;
        route.set_methods([method]);
        route.set_default(b"_controller", Value::from(format!("{class}::{action}")))?;
        route.set_default(ACCESS.as_bytes(), Value::from(access))?;
        routes.add(name, route, 0);
    }
    Ok(routes)
}

/// What is made one time.
struct App {
    config: Arc<Config>,
    database: Arc<Database>,
    matcher: Arc<UrlMatcher>,
    classes: Arc<ClassRegistry>,
}

/// The container that the controller resolver asks for the controllers.
struct Controllers(Arc<Services>);

impl ContainerInterface for Controllers {
    fn get(&self, id: &[u8]) -> Result<Value, psr_container::Throwable> {
        let class = [chirp::CLASS, user::CLASS]
            .into_iter()
            .find(|class| class.as_bytes() == id)
            .ok_or_else(|| fail(std::io::Error::other("there is no such controller")))?;
        let services = Arc::clone(&self.0);
        Ok(Value::new_object(ControllerObject { class, services }))
    }

    fn has(&self, id: &[u8]) -> bool {
        id == chirp::CLASS.as_bytes() || id == user::CLASS.as_bytes()
    }
}

impl DependencyInjectionContainer for Controllers {
    fn get_removed_ids(&self) -> PhpArray {
        PhpArray::new()
    }
}

/// Gives the session listener the session of the request.
struct Session(Arc<Services>);

impl SessionSource for Session {
    fn get_session(
        &self,
        _: Option<&Arc<dyn ContainerInterface>>,
    ) -> Result<Option<Arc<dyn SessionInterface>>, Throwable> {
        self.0.create_session().map(Some)
    }
}

fn boxed(result: Result<(), Throwable>) -> Result<(), ListenerError> {
    // The kernel takes the shared error out of the box again.
    result.map_err(|error| Box::new(error) as _)
}

impl App {
    fn kernel(&self) -> Result<Arc<dyn RunnableKernel>, Throwable> {
        let services = Arc::new(Services::new(&self.config, &self.database)?);
        let requests = services.requests.clone();
        let router = RouterListener::new(
            Matcher::Request(self.matcher.clone()),
            requests.clone(),
            RouterOptions {
                context: Some(Handle::new(RequestContext::default())),
                debug: false,
                ..RouterOptions::default()
            },
        )?;
        let session = AbstractSessionListener::with_source(
            Session(Arc::clone(&services)),
            None,
            false,
            Services::session_options(&self.config),
        );
        let mut listeners = ListenerMap::new();
        let subscribers: [Arc<dyn EventSubscriber>; 4] = [
            Arc::new(router),
            Arc::new(session),
            Arc::new(ResponseListener::new("UTF-8", false)),
            Arc::new(RememberMeListener),
        ];
        for subscriber in &subscribers {
            listeners.add_subscriber(subscriber).map_err(fail)?;
        }
        let guard = Arc::clone(&services);
        // The priority of Symfony's firewall: after the session and the router.
        listeners.add_listener(
            KernelEvents::REQUEST,
            Listener::closure(
                move |event, _, _| match event.downcast_mut::<RequestEvent>() {
                    Some(event) => boxed(guard.guard(event)),
                    None => Ok(()),
                },
            ),
            8,
        );
        listeners.add_listener(
            KernelEvents::EXCEPTION,
            Listener::closure(|event, _, _| match event.downcast_mut::<ExceptionEvent>() {
                Some(event) => boxed(on_exception(event)),
                None => Ok(()),
            }),
            0,
        );
        let resolver = ContainerControllerResolver::new(
            ControllerContainer::DependencyInjection(Arc::new(Controllers(services))),
            Arc::clone(&self.classes),
            None,
        );
        Ok(HttpKernel::new(
            Arc::new(CompiledEventDispatcher::from(listeners)),
            Arc::new(resolver),
            KernelOptions {
                request_stack: Some(requests),
                argument_resolver: Arc::new(ArgumentResolver::default()),
                handle_all_throwables: true,
            },
        ))
    }
}

/// The application, as a service for Axum.
///
/// # Errors
///
/// A mistake in the routes or the controllers.
pub fn router(config: Arc<Config>, database: Arc<Database>) -> Result<Router, Throwable> {
    let mut classes = ClassRegistry::new();
    for class in [chirp::class(), user::class()] {
        classes.declare_class(class).map_err(fail)?;
    }
    let server = ServerConfig {
        server_addr: config.address,
        https: config.https,
        max_children: config.max_children,
        ..ServerConfig::default()
    };
    let files = ServeDir::new(&config.static_dir);
    let app = App {
        config,
        database,
        matcher: Arc::new(UrlMatcher::new(
            routes().map_err(fail)?,
            RequestContext::default(),
        )),
        classes: Arc::new(classes),
    };
    let front = FrontController::new(server, Ini::default(), Arc::new(move || app.kernel()))
        // PHP keeps this setting for one request only.
        .with_bootstrap(Arc::new(Request::enable_http_method_parameter_override));
    let front = Arc::new(front);
    // No page has a dot at its end, so only an address with one is a file.
    let pages = any(move |request: HttpRequest| Arc::clone(&front).handle(request));
    Ok(Router::new().fallback(move |request: HttpRequest| {
        let (files, pages) = (files.clone(), pages.clone());
        async move { dispatch(files, pages, request).await }
    }))
}

async fn dispatch(
    files: ServeDir,
    pages: axum::routing::MethodRouter,
    request: HttpRequest,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    use tower::ServiceExt;
    let path = request.uri().path();
    if path
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains('.'))
    {
        return files.fallback(pages).oneshot(request).await.into_response();
    }
    pages.oneshot(request).await.into_response()
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::body::{Body, to_bytes};
    use axum::extract::ConnectInfo;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use super::*;

    /// A visitor: the application, and the cookies that it gave.
    struct Visitor(Router, Vec<(String, String)>);

    impl Visitor {
        async fn send(&mut self, method: &str, path: &str, form: &str) -> (StatusCode, String) {
            let cookies: Vec<_> = self
                .1
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "localhost")
                .header(header::COOKIE, cookies.join("; "))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .header(header::CONTENT_LENGTH, form.len())
                .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1))))
                .body(Body::from(form.to_owned()))
                .expect("a correct request");
            let response = self.0.clone().oneshot(request).await.expect("no error");
            for cookie in response.headers().get_all(header::SET_COOKIE) {
                let cookie = cookie.to_str().expect("text");
                let (name, value) = cookie
                    .split(';')
                    .next()
                    .and_then(|pair| pair.split_once('='))
                    .expect("a pair");
                self.1.retain(|(known, _)| known != name);
                self.1.push((name.to_owned(), value.to_owned()));
            }
            let status = response.status();
            let body = to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("a body");
            (status, String::from_utf8(body.to_vec()).expect("text"))
        }

        /// Sends a form with the CSRF token of the page `/login` or `/`.
        async fn post(&mut self, path: &str, form: &str) -> StatusCode {
            let mut page = self.send("GET", "/login", "").await.1;
            if !page.contains("_token") {
                page = self.send("GET", "/", "").await.1;
            }
            let token = page
                .split("name=\"_token\" value=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .expect("a token");
            self.send("POST", path, &format!("_token={token}&{form}"))
                .await
                .0
        }
    }

    #[tokio::test]
    async fn a_person_registers_posts_and_edits() {
        let folder = std::env::temp_dir().join(format!("chirper-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let config = Arc::new(Config {
            address: SocketAddr::from(([127, 0, 0, 1], 0)),
            database: folder.join("test.sqlite").display().to_string(),
            static_dir: "static".to_owned(),
            secret: "secret".to_owned(),
            https: false,
            bcrypt_cost: 4,
            max_children: 2,
        });
        let database = Database::open(&config.database).expect("a database");
        let app = router(config, database).expect("an application");
        let mut ann = Visitor(app.clone(), Vec::new());

        assert_eq!(ann.send("GET", "/", "").await.0, 200);
        assert_eq!(ann.send("GET", "/robots.txt", "").await.0, 200);
        assert_eq!(ann.send("GET", "/nothing", "").await.0, 404);
        assert_eq!(ann.send("GET", "/logout", "").await.0, 405);
        assert_eq!(ann.send("POST", "/chirps", "message=x").await.0, 419);
        assert_eq!(ann.post("/chirps", "message=x").await, 302);
        let (_, login) = ann.send("GET", "/chirps/1/edit", "").await;
        assert!(login.contains("/login"), "{login}");

        let form = "name=Ann&email=ann@example.com&password=password1&password_confirmation=";
        assert_eq!(ann.post("/register", &format!("{form}wrong")).await, 302);
        let (_, page) = ann.send("GET", "/register", "").await;
        assert!(
            page.contains("The password field confirmation does not match."),
            "{page}"
        );
        assert!(page.contains("value=\"ann@example.com\""), "{page}");
        assert_eq!(
            ann.post("/register", &format!("{form}password1")).await,
            302
        );
        let (_, page) = ann.send("GET", "/", "").await;
        assert!(page.contains("Welcome to Chirper!"), "{page}");

        assert_eq!(ann.post("/chirps", "message=%3Cb%3EHello").await, 302);
        let (_, page) = ann.send("GET", "/", "").await;
        assert!(page.contains("&lt;b&gt;Hello"), "{page}");
        assert_eq!(ann.send("GET", "/chirps/1/edit", "").await.0, 200);
        assert_eq!(
            ann.post("/chirps/1", "_method=PUT&message=New+text").await,
            302
        );
        assert!(ann.send("GET", "/", "").await.1.contains("New text"));

        let mut bob = Visitor(app, Vec::new());
        let form =
            "name=Bob&email=bob@example.com&password=password2&password_confirmation=password2";
        assert_eq!(bob.post("/register", form).await, 302);
        assert_eq!(bob.send("GET", "/chirps/1/edit", "").await.0, 403);
        assert_eq!(bob.post("/chirps/1", "_method=DELETE").await, 403);

        // The "Remember me" cookie signs the person in again when the session is gone.
        assert_eq!(ann.post("/logout", "").await, 302);
        let form = "email=ann@example.com&password=password1&remember=on";
        assert_eq!(ann.post("/login", form).await, 302);
        ann.1
            .retain(|(name, _)| name == crate::services::REMEMBER_COOKIE);
        assert_eq!(ann.send("GET", "/chirps/1/edit", "").await.0, 200);
        assert_eq!(ann.post("/chirps/1", "_method=DELETE").await, 302);
        assert_eq!(ann.send("GET", "/chirps/1/edit", "").await.0, 404);

        std::fs::remove_dir_all(folder).expect("the folder is there");
    }
}
