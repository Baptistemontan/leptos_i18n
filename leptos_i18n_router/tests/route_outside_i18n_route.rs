#![cfg(target_arch = "wasm32")]
//! Routes outside `I18nRoute` stay reachable, in the visitor's locale,
//! for a visitor whose locale is not the default one.
//!
//! `/admin` is lazy so the `I18nRoute` view is still mounted when the next animation frame comes
//! (with leptos 0.8 a synchronous route shows the bug too; leptos 0.9 cancels the frame when a
//! synchronous route disposes the view).
//!
//! These tests run in a browser: they need a WebDriver (for example chromedriver) and
//! `wasm-bindgen-test-runner` with the same version as the `wasm-bindgen` crate in
//! `Cargo.lock`:
//!
//! ```sh
//! CHROMEDRIVER=/path/to/chromedriver \
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
//!     cargo test -p leptos_i18n_router --target wasm32-unknown-unknown --test route_outside_i18n_route
//! ```

use std::{cell::RefCell, rc::Rc, time::Duration};

use futures::channel::oneshot;
use leptos::{
    mount::{UnmountHandle, mount_to},
    prelude::*,
};
use leptos_i18n::Locale as _;
use leptos_i18n_router::{I18nRoute, i18n_path};
use leptos_router::{
    Lazy, LazyRoute,
    components::{Outlet, Route, Router, Routes},
    hooks::use_navigate,
    path,
};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

leptos_i18n::declare_locales! {
    path: leptos_i18n,
    default: "en",
    locales: ["en", "fr"],
    en: { about: "about" },
    fr: { about: "a-propos" },
}

use i18n::*;

struct Admin;

impl LazyRoute for Admin {
    fn data() -> Self {
        Self
    }

    async fn view(_this: Self) -> AnyView {
        sleep(300).await;
        view! { <main id="admin" /> }.into_any()
    }
}

#[component]
fn Controls() -> impl IntoView {
    let i18n = use_i18n();
    let navigate = use_navigate();
    view! {
        <p id="locale">{move || i18n.get_locale().as_str()}</p>
        <a id="to-admin" href="/admin">"admin"</a>
        <a id="to-about" href="/fr/a-propos">"about"</a>
        <button id="nav-admin" on:click=move |_| navigate("/admin", Default::default())>"nav admin"</button>
        <button id="to-fr" on:click=move |_| i18n.set_locale(Locale::fr)>"fr"</button>
    }
}

#[component]
fn App() -> impl IntoView {
    view! {
        <I18nContextProvider enable_cookie=false>
            <Router>
                <Routes fallback=|| view! { <main id="not-found" /> }>
                    <Route path=path!("/admin") view={Lazy::<Admin>::new()} />
                    <I18nRoute<Locale, _, _> view=|| view! { <Outlet /> }>
                        <Route path=path!("/") view=|| view! { <main id="home" /> } />
                        <Route path=i18n_path!(Locale, |l| td_string!(l, about)) view=|| view! { <main id="about" /> } />
                    </I18nRoute<Locale, _, _>>
                </Routes>
                <Controls />
            </Router>
        </I18nContextProvider>
    }
}

fn history() -> web_sys::History {
    window().history().expect("window.history")
}

fn query(sel: &str) -> Option<web_sys::Element> {
    document().query_selector(sel).expect(sel)
}

fn page() -> Option<String> {
    query("main").map(|e| e.id())
}

fn locale() -> Option<String> {
    query("#locale").and_then(|e| e.text_content())
}

fn click(sel: &str) {
    query(sel)
        .unwrap_or_else(|| panic!("missing element {sel:?}"))
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap_or_else(|_| panic!("{sel:?} is not an HtmlElement"))
        .click();
}

async fn sleep(ms: u64) {
    let (tx, rx) = oneshot::channel();
    set_timeout(move || _ = tx.send(()), Duration::from_millis(ms));
    let _ = rx.await;
}

async fn wait_for(mut cond: impl FnMut() -> bool, timeout_ms: u64) -> bool {
    for _ in 0..=(timeout_ms / 20) {
        if cond() {
            return true;
        }
        sleep(20).await;
    }
    cond()
}

/// Wait long enough for any deferred `request_animation_frame` navigation to run.
async fn settle() {
    sleep(500).await;
}

/// Keeps the mounted app alive until dropped, then runs reactive cleanups (removing
/// window click/popstate listeners that hold clones of the root `Owner`) and unmounts DOM.
struct MountedApp<M: Mountable> {
    owner: Owner,
    _handle: UnmountHandle<M>,
}

impl<M: Mountable> Drop for MountedApp<M> {
    fn drop(&mut self) {
        self.owner.cleanup();
    }
}

fn mount_at(start: &str) -> MountedApp<impl Mountable> {
    // Prevent `<Router>` from pinning the first test's `Owner` in the global OnceLock.
    let _ = leptos::server_fn::redirect::set_redirect_hook(|_: &str| {});
    history()
        .replace_state_with_url(&JsValue::NULL, "", Some(start))
        .expect("replaceState");
    let owner = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&owner);
    let _handle = mount_to(document().body().expect("body"), move || {
        *slot.borrow_mut() = Owner::current();
        view! { <App /> }
    });
    let owner = owner.borrow_mut().take().expect("root owner");
    MountedApp { owner, _handle }
}

fn snapshot() -> (String, Option<String>, Option<String>) {
    let path = window().location().pathname().expect("location.pathname");
    (path, page(), locale())
}

/// Waits for `cond`; on timeout unmounts the app (a panic aborts in wasm32, Drop would not
/// run) and panics with the current (path, page, locale).
async fn expect<M: Mountable>(
    app: MountedApp<M>,
    what: &str,
    cond: impl FnMut() -> bool,
    timeout_ms: u64,
) -> MountedApp<M> {
    if !wait_for(cond, timeout_ms).await {
        let state = snapshot();
        drop(app);
        settle().await;
        panic!("expected {what}, got {state:?}");
    }
    app
}

/// Waits until the navigation to /admin settled, reads (path, page, locale), unmounts the
/// app, then asserts ("/admin", Some("admin"), Some("fr")) with `after` in the message.
async fn assert_on_admin_in_fr<M: Mountable>(app: MountedApp<M>, after: &str) {
    let is_settled = || matches!(page().as_deref(), Some("admin" | "not-found"));
    let _ = wait_for(is_settled, 3_000).await;
    settle().await;

    let got = snapshot();
    drop(app);
    settle().await;

    assert_eq!(
        (got.0.as_str(), got.1.as_deref(), got.2.as_deref()),
        ("/admin", Some("admin"), Some("fr")),
        "unexpected state after {after}",
    );
}

#[wasm_bindgen_test]
async fn link_to_a_route_outside_i18n_route() {
    let app = mount_at("/fr");
    let ready = || page().as_deref() == Some("home") && locale().as_deref() == Some("fr");
    let app = expect(app, "home in fr", ready, 2_000).await;

    click("#to-admin");
    assert_on_admin_in_fr(app, "clicking #to-admin").await;
}

#[wasm_bindgen_test]
async fn navigate_to_a_route_outside_i18n_route() {
    let app = mount_at("/fr");
    let ready = || page().as_deref() == Some("home") && locale().as_deref() == Some("fr");
    let app = expect(app, "home in fr", ready, 2_000).await;

    click("#nav-admin");
    assert_on_admin_in_fr(app, "navigate(\"/admin\")").await;
}

#[wasm_bindgen_test]
async fn back_to_a_route_outside_i18n_route() {
    let app = mount_at("/admin");
    let app = expect(app, "admin", || page().as_deref() == Some("admin"), 3_000).await;

    click("#to-fr");
    let app = expect(app, "fr", || locale().as_deref() == Some("fr"), 2_000).await;

    click("#to-about");
    let app = expect(app, "about", || page().as_deref() == Some("about"), 2_000).await;
    settle().await;

    history().back().expect("history.back");
    assert_on_admin_in_fr(app, "history.back()").await;
}
