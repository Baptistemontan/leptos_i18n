#![cfg(target_arch = "wasm32")]
//! Browser regression tests verifying that locale prefix correction preserves
//! history entries for asynchronous route navigations.
//!
//! These tests run in a browser: they need a WebDriver (for example chromedriver) and
//! `wasm-bindgen-test-runner` with the same version as the `wasm-bindgen` crate in
//! `Cargo.lock`:
//!
//! ```sh
//! CHROMEDRIVER=/path/to/chromedriver \
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
//!     cargo test -p leptos_i18n_router --target wasm32-unknown-unknown --test history_entry
//! ```

use std::{cell::RefCell, rc::Rc, time::Duration};

use futures::channel::oneshot;
use leptos::{either::Either, mount::UnmountHandle, prelude::*};
use leptos_i18n::Locale as _;
use leptos_i18n_router::{I18nRoute, i18n_path};
use leptos_router::{Lazy, LazyRoute, components::*, hooks::use_navigate, path};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{History, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

leptos_i18n::declare_locales! {
    path: leptos_i18n,
    default: "en",
    locales: ["en", "fr"],
    en: { about: "about" },
    fr: { about: "a-propos" },
}

use i18n::*;

struct Slow;

impl LazyRoute for Slow {
    fn data() -> Self {
        Self
    }
    async fn view(_this: Self) -> AnyView {
        sleep(300).await;
        view! { <main id="slow"/> }.into_any()
    }
}

#[component]
fn Data() -> impl IntoView {
    let data = LocalResource::new(|| async { sleep(300).await });
    view! {
        <Suspense fallback=|| view! { <div id="loading"/> }>
            {move || data.get().map(|_| view! { <main id="data"/> })}
        </Suspense>
    }
}

#[component]
fn AppBody() -> impl IntoView {
    let i18n = use_i18n();
    let navigate = use_navigate();
    view! {
        <Routes fallback=|| view! { <main id="not-found"/> }>
            <I18nRoute<Locale, _, _> view=|| view! { <Outlet/> }>
                <Route path=path!("/") view=|| view! { <main id="home"/> }/>
                <Route path=i18n_path!(Locale, |l| td_string!(l, about)) view=|| view! { <main id="about"/> }/>
                <Route path=path!("/slow") view={Lazy::<Slow>::new()}/>
                <Route path=path!("/data") view=Data/>
            </I18nRoute<Locale, _, _>>
        </Routes>
        <p id="locale">{move || i18n.get_locale().as_str()}</p>
        <a id="to-about" href="/fr/a-propos">"About"</a>
        <a id="to-slow" href="/slow">"Slow"</a>
        <a id="to-data" href="/data">"Data"</a>
        <button id="nav-slow" on:click=move |_| navigate("/slow", Default::default())>"Nav"</button>
        <button id="to-fr" on:click=move |_| i18n.set_locale(Locale::fr)>"FR"</button>
    }
}

#[component]
fn App(set_is_routing: bool) -> impl IntoView {
    let (_, set_routing) = signal(false);
    view! {
        <I18nContextProvider enable_cookie=false>
            {if set_is_routing {
                Either::Left(view! { <Router set_is_routing=set_routing><AppBody/></Router> })
            } else {
                Either::Right(view! { <Router><AppBody/></Router> })
            }}
        </I18nContextProvider>
    }
}

struct MountedApp<M: Mountable>(Option<Owner>, Option<UnmountHandle<M>>);

impl<M: Mountable> Drop for MountedApp<M> {
    fn drop(&mut self) {
        // Unmount DOM first, then clean up Owner so window listeners are detached.
        drop(self.1.take());
        if let Some(owner) = self.0.take() {
            owner.cleanup();
        }
    }
}

fn history() -> History {
    window().history().unwrap()
}

fn pathname() -> String {
    window().location().pathname().unwrap()
}

fn page() -> Option<String> {
    document().query_selector("main").unwrap().map(|el| el.id())
}

fn locale() -> Option<String> {
    document().get_element_by_id("locale")?.text_content()
}

fn click(sel: &str) {
    let el = document().query_selector(sel).unwrap().expect(sel);
    el.unchecked_into::<HtmlElement>().click();
}

async fn sleep(ms: u64) {
    let (tx, rx) = oneshot::channel::<()>();
    set_timeout(move || _ = tx.send(()), Duration::from_millis(ms));
    let _ = rx.await;
}

async fn settle() {
    sleep(500).await;
}

/// Waits for `cond`; on timeout unmounts the app (a panic aborts in wasm32, Drop would not
/// run) and panics with the current state.
async fn expect<M: Mountable>(
    app: MountedApp<M>,
    what: &str,
    mut cond: impl FnMut() -> bool,
    timeout_ms: u64,
) -> MountedApp<M> {
    for _ in 0..timeout_ms / 20 {
        if cond() {
            return app;
        }
        sleep(20).await;
    }
    if cond() {
        return app;
    }
    let state = (pathname(), page(), locale());
    drop(app);
    settle().await;
    panic!("timed out waiting for {what}: {state:?}");
}

async fn mount_home(
    set_is_routing: bool,
    start: &str,
    expected_locale: &str,
) -> MountedApp<impl Mountable> {
    history()
        .replace_state_with_url(&JsValue::NULL, "", Some(start))
        .unwrap();
    // Prevent `<Router>` from pinning the first test's `Owner` in `server_fn`'s global OnceLock.
    let _ = leptos::server_fn::redirect::set_redirect_hook(|_: &str| {});
    let owner = Rc::new(RefCell::new(None));
    let owner_in = Rc::clone(&owner);
    let handle = leptos::mount::mount_to(document().body().unwrap(), move || {
        *owner_in.borrow_mut() = Owner::current();
        view! { <App set_is_routing/> }
    });
    let app = MountedApp(owner.borrow_mut().take(), Some(handle));
    let ready =
        || page().as_deref() == Some("home") && locale().as_deref() == Some(expected_locale);
    expect(app, "home", ready, 3000).await
}

async fn follow_link(
    set_is_routing: bool,
    link: &str,
    dest: &str,
) -> (String, i64, String, Option<String>) {
    let app = mount_home(set_is_routing, "/fr", "fr").await;
    click("#to-about");
    let app = expect(app, "about", || page().as_deref() == Some("about"), 3000).await;
    settle().await;

    let before = history().length().unwrap();
    click(link);
    let app = expect(app, dest, || page().as_deref() == Some(dest), 3000).await;
    settle().await;

    let path = pathname();
    let delta = i64::from(history().length().unwrap()) - i64::from(before);
    // /fr/a-propos was pushed inside this test, so back() stays on the test page.
    history().back().unwrap();
    settle().await;

    let (back_path, back_page) = (pathname(), page());
    drop(app);
    settle().await;
    (path, delta, back_path, back_page)
}

#[wasm_bindgen_test]
async fn link_to_a_lazy_route_adds_one_history_entry() {
    let r = follow_link(false, "#to-slow", "slow").await;
    assert_eq!(
        (r.0.as_str(), r.1, r.2.as_str(), r.3.as_deref()),
        ("/fr/slow", 1, "/fr/a-propos", Some("about")),
    );
}

#[wasm_bindgen_test]
async fn link_with_set_is_routing_adds_one_history_entry() {
    let r = follow_link(true, "#to-data", "data").await;
    assert_eq!(
        (r.0.as_str(), r.1, r.2.as_str(), r.3.as_deref()),
        ("/fr/data", 1, "/fr/a-propos", Some("about")),
    );
}

#[wasm_bindgen_test]
async fn navigate_to_a_lazy_route_adds_one_history_entry() {
    let app = mount_home(false, "/fr", "fr").await;
    settle().await;

    let before = history().length().unwrap();
    click("#nav-slow");
    let app = expect(app, "slow", || page().as_deref() == Some("slow"), 3000).await;
    settle().await;

    let path = pathname();
    let delta = i64::from(history().length().unwrap()) - i64::from(before);
    let back_path = if delta > 0 {
        history().back().unwrap();
        settle().await;
        pathname()
    } else {
        String::new()
    };
    drop(app);
    settle().await;

    assert_eq!(
        (path.as_str(), delta, back_path.as_str()),
        ("/fr/slow", 1, "/fr")
    );
}

/// After Back across locales, a link with a locale prefix keeps its locale.
#[wasm_bindgen_test]
async fn link_with_a_locale_prefix_after_back_keeps_its_locale() {
    let app = mount_home(false, "/", "en").await;
    click("#to-fr");
    let app = expect(
        app,
        "fr home",
        || pathname() == "/fr" && locale().as_deref() == Some("fr"),
        3000,
    )
    .await;
    settle().await;

    // Switching locale pushed /fr inside this test, so back() returns to /.
    history().back().unwrap();
    settle().await;
    let app = expect(
        app,
        "en home after back",
        || pathname() == "/" && locale().as_deref() == Some("en"),
        3000,
    )
    .await;

    click("#to-about");
    let app = expect(app, "about", || page().as_deref() == Some("about"), 3000).await;
    settle().await;

    let (path, pg, loc) = (pathname(), page(), locale());
    drop(app);
    settle().await;

    assert_eq!(
        (path.as_str(), pg.as_deref(), loc.as_deref()),
        ("/fr/a-propos", Some("about"), Some("fr")),
    );
}
