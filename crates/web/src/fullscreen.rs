//! Fullscreen for an app's page (its Fullscreen button and the F key): the
//! twin of `js/fullscreen.js`.
//!
//! This is the browser's real fullscreen (the Fullscreen API), not a CSS
//! imitation: the display shows the page and nothing else. It is the whole
//! page that goes fullscreen, not the canvas alone, so the HUD, menus and
//! panels drawn over the canvas stay. The canvas follows the screen through
//! the settings' canvas observer, within the resolution policy's pixel
//! budget. In an iframe that allows it (`allow="fullscreen"`, as awsm.fun's
//! does) the frame fills the screen with it; the host page sees its iframe
//! become `:fullscreen` and can hide everything else.
//!
//! The app owns the button: where it sits, how it looks, what it says. The
//! kit wires it: a click (or F) toggles, `aria-pressed` follows the state (a
//! stylesheet can swap the icon on it), and the button is hidden where the
//! page cannot go fullscreen (an iPhone; an iframe without
//! `allow="fullscreen"`).
//!
//! The browser keeps Escape while fullscreen (it leaves fullscreen, and the
//! page never sees that keydown), so a game that pauses on Escape should
//! pause from `on_change(false, false)` too: the second argument tells a
//! change this page asked for (its button, F) from one the browser made.

use std::cell::Cell;

use js_sys::{Function, Object, Promise, Reflect};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, HtmlElement, KeyboardEvent};

use crate::dom::{attr, document, on, set_shown};

thread_local! {
    /// Set by [`toggle`] until the change it asked for arrives.
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
}

/// The key that toggles fullscreen (a `KeyboardEvent.code`).
pub const FULLSCREEN_KEY: &str = "KeyF";

/// Whether this page may go fullscreen at all.
pub fn available() -> bool {
    document().fullscreen_enabled()
}

/// Whether the page (or something in it) is fullscreen now.
pub fn is_fullscreen() -> bool {
    document().fullscreen_element().is_some()
}

/// Enters or leaves fullscreen. Entering needs a user gesture (a click or a
/// key press); without one, or where fullscreen is unavailable, nothing
/// happens.
pub fn toggle() {
    let document = document();
    if is_fullscreen() {
        REQUESTED.set(true);
        call_quietly(document.as_ref(), "exitFullscreen", None);
    } else if available() {
        if let Some(root) = document.document_element() {
            let options = Object::new();
            let _ = Reflect::set(&options, &"navigationUI".into(), &"hide".into());
            REQUESTED.set(true);
            call_quietly(root.as_ref(), "requestFullscreen", Some(&options));
        }
    }
}

/// What [`install`] wires besides the button.
pub struct FullscreenHooks {
    /// The key that toggles (`None` for none). Default [`FULLSCREEN_KEY`].
    pub key: Option<&'static str>,
    /// Runs whenever the page enters (`active` true) or leaves (false)
    /// fullscreen, however it happened: `by_page` is true for this page's
    /// own toggle (the button, the key), false for the browser's (Escape,
    /// its UI). Called as `on_change(active, by_page)`.
    pub on_change: Option<Box<dyn FnMut(bool, bool)>>,
}

impl Default for FullscreenHooks {
    fn default() -> Self {
        Self {
            key: Some(FULLSCREEN_KEY),
            on_change: None,
        }
    }
}

/// Wires the app's Fullscreen `button` (optional) and the hooks. Call once;
/// the listeners live as long as the page.
pub fn install(button: Option<&HtmlElement>, hooks: FullscreenHooks) {
    let FullscreenHooks { key, mut on_change } = hooks;
    let available = available();
    let button = button.cloned();
    if let Some(button) = &button {
        set_shown(button, available);
        attr(button, "aria-pressed", &is_fullscreen().to_string());
        on(button, "click", |_| toggle());
    }
    if let (Some(key), true) = (key, available) {
        if let Some(window) = web_sys::window() {
            on(&window, "keydown", move |event| {
                let Some(event) = event.dyn_ref::<KeyboardEvent>() else {
                    return;
                };
                if event.code() != key || event.repeat() {
                    return;
                }
                if event.ctrl_key() || event.meta_key() || event.alt_key() || event.shift_key() {
                    return;
                }
                if is_typing(event.target()) {
                    return;
                }
                event.prevent_default();
                toggle();
            });
        }
    }
    on(&document(), "fullscreenchange", move |_| {
        let active = is_fullscreen();
        let by_page = REQUESTED.replace(false);
        if let Some(button) = &button {
            attr(button, "aria-pressed", &active.to_string());
        }
        if let Some(on_change) = on_change.as_mut() {
            on_change(active, by_page);
        }
    });
}

/// Keys typed into a field are text, not a shortcut.
fn is_typing(target: Option<web_sys::EventTarget>) -> bool {
    let Some(element) = target.and_then(|target| target.dyn_into::<Element>().ok()) else {
        return false;
    };
    let editable = element
        .dyn_ref::<HtmlElement>()
        .is_some_and(HtmlElement::is_content_editable);
    editable || matches!(element.closest("input, textarea, select"), Ok(Some(_)))
}

/// `target[method](arg)`. A request the browser turns down (no user gesture)
/// is not an error worth a console line: its rejection only clears
/// `REQUESTED`, since no change is coming.
fn call_quietly(target: &JsValue, method: &str, arg: Option<&JsValue>) {
    let Some(function) = Reflect::get(target, &JsValue::from_str(method))
        .ok()
        .and_then(|value| value.dyn_into::<Function>().ok())
    else {
        return;
    };
    let result = match arg {
        Some(arg) => function.call1(target, arg),
        None => function.call0(target),
    };
    if let Some(promise) = result
        .ok()
        .and_then(|value| value.dyn_into::<Promise>().ok())
    {
        thread_local! {
            static REFUSED: Closure<dyn FnMut(JsValue)> =
                Closure::new(|_: JsValue| REQUESTED.set(false));
        }
        REFUSED.with(|refused| {
            let _ = promise.catch(refused);
        });
    }
}
