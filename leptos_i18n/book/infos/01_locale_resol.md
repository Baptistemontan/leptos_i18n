# Locale Resolution

This library handles the detection of what locale to use for you, but it can be done in a multitude of ways.

Here is the list of detection methods, sorted in priorities:

1. A locale prefix is present in the URL pathname when using `I18nRoute` (e.g. `/en/about`)
2. A cookie is present that contains a previously detected locale
3. A locale can be matched based on the [`Accept-Language` header](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Accept-Language) in SSR
4. A locale can be matched based on the [`navigator.languages` API](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/languages) in CSR
5. As a last resort, the default locale is used.

In SSR, it is always the server that resolves what locale to use; the client does not try to compute a locale when loading; the only locale changes that can happen are by explicitly setting it in the context.

_note_: On the server, the URL pathname locale is applied when the `I18nRoute` component is created, before anything is rendered. In the browser (CSR), it only resolves when the `I18nRoute` component starts rendering, so if anything relied on the resolved locale before that,
it may have used a different locale than it should. You can learn more on the [caveat section of the router chapter][router_caveat].

<!-- {{#include ../links.md}} -->
