#![cfg(feature = "ssr")]
//! On the server, the locale of the URL must apply to the whole response,
//! also to the content that is rendered before `<Routes>`.

use std::sync::{Arc, Mutex, Once};

use any_spawner::{CustomExecutor, Executor, PinnedFuture, PinnedLocalFuture};
use hydration_context::SsrSharedContext;
use leptos::prelude::*;
use leptos_i18n::context::UseLocalesOptions;
use leptos_i18n_router::I18nRoute;
use leptos_router::{components::*, location::RequestUrl, path};

leptos_i18n::declare_locales! {
    path: leptos_i18n,
    default: "en",
    locales: ["en", "fr"],
    en: { header: "HEADER-EN", page: "PAGE-EN", footer: "FOOTER-EN" },
    fr: { header: "HEADER-FR", page: "PAGE-FR", footer: "FOOTER-FR" },
}

use i18n::*;

#[component]
fn Header() -> impl IntoView {
    let i18n = use_i18n();
    view! { <header>{t!(i18n, header)}</header> }
}

#[component]
fn Home() -> impl IntoView {
    let i18n = use_i18n();
    view! { <main>{t!(i18n, page)}</main> }
}

#[component]
fn Footer() -> impl IntoView {
    let i18n = use_i18n();
    view! { <footer>{t!(i18n, footer)}</footer> }
}

/// No-op executor so reactive tasks spawned during SSR do not require a server runtime
/// during synchronous `to_html()` tests.
struct NoopExecutor;

impl CustomExecutor for NoopExecutor {
    fn spawn(&self, _fut: PinnedFuture<()>) {}
    fn spawn_local(&self, _fut: PinnedLocalFuture<()>) {}
    fn poll_local(&self) {}
}

fn init_executor() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = Executor::init_custom_executor(NoopExecutor);
    });
}

/// Renders `url` as the server does for a visitor whose `Accept-Language` header is
/// `accept_language`, and returns the HTML and the target of a server redirect, if any.
fn render(url: &str, accept_language: Option<&'static str>) -> (String, Option<String>) {
    init_executor();
    let redirect = Arc::new(Mutex::new(None));
    let redirect_slot = Arc::clone(&redirect);
    let owner = Owner::new_root(Some(Arc::new(SsrSharedContext::new())));
    let html = owner.with(|| {
        provide_context(RequestUrl::new(url));
        provide_server_redirect(move |path| {
            *redirect_slot.lock().expect("redirect mutex poisoned") = Some(path.to_owned());
        });
        view! {
            <I18nContextProvider
                enable_cookie=false
                ssr_lang_header_getter=UseLocalesOptions::default()
                    .ssr_lang_header_getter(move || accept_language.map(String::from))
            >
                <Router>
                    <Header/>
                    <Routes fallback=|| "NOT-FOUND">
                        <I18nRoute<Locale, _, _> view=|| view! { <Outlet/> }>
                            <Route path=path!("/") view=Home/>
                        </I18nRoute<Locale, _, _>>
                    </Routes>
                    <Footer/>
                </Router>
            </I18nContextProvider>
        }
        .to_html()
    });
    owner.unset();
    let target = redirect.lock().expect("redirect mutex poisoned").take();
    (html, target)
}

#[test]
fn french_url_renders_the_header_in_french() {
    let (html, redirect) = render("/fr", None);
    assert_eq!(redirect, None, "unexpected redirect for /fr; html: {html}");
    assert!(
        html.contains("HEADER-FR"),
        "expected French header in html: {html}"
    );
    assert!(
        html.contains("PAGE-FR"),
        "expected French page in html: {html}"
    );
    assert!(
        html.contains("FOOTER-FR"),
        "expected French footer in html: {html}"
    );
}

#[test]
fn english_url_renders_the_header_in_english() {
    let (html, redirect) = render("/en", Some("fr"));
    assert_eq!(redirect, None, "unexpected redirect for /en; html: {html}");
    assert!(
        html.contains("HEADER-EN"),
        "expected English header in html: {html}"
    );
    assert!(
        html.contains("PAGE-EN"),
        "expected English page in html: {html}"
    );
    assert!(
        !html.contains("HEADER-FR"),
        "unexpected French header in html: {html}"
    );
}

#[test]
fn url_without_locale_keeps_the_preferred_locale() {
    let (html, redirect) = render("/", Some("fr"));
    assert!(
        html.contains("HEADER-FR"),
        "expected preferred French header in html: {html}"
    );
    assert_eq!(
        redirect.as_deref(),
        Some("/fr"),
        "expected redirect to /fr; html: {html}"
    );
}
