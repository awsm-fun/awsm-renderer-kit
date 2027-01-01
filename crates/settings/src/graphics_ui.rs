//! The web-sys panel of Advanced graphics: the twin of `js/graphics.js`, with
//! the same DOM and the same look ([`GRAPHICS_CSS`], under any rule of the
//! app's).
//!
//! What the Settings, the auto-tuner and the stats panel send to the renderer
//! goes through [`GraphicsPanel::post`]. That way the panel knows what is
//! drawn, and keeps those three quiet while costs are measured.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use awsm_renderer_kit_web::dom::{
    append, attr, document, el, el_text, is_shown, on, on_with_capture, set_shown,
};
use awsm_renderer_kit_web::message::{from_js, message_type, to_js};
use awsm_renderer_kit_web::{storage, url};
use serde::Serialize;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{
    Element, HtmlButtonElement, HtmlElement, HtmlInputElement, HtmlTextAreaElement, KeyboardEvent,
};

use crate::graphics::GRAPHICS_STYLE_ID;
use crate::{
    AaMode, Base, Cost, Drawing, GraphicsReport, GraphicsToPage, GraphicsToWorker, Measured, Probe,
    SettingsPanel, SettingsStore, SettingsToWorker, SwitchCost, SwitchInfo, Switches,
    DRAWING_SWITCHES, GRAPHICS_CSS, MEASURE_ROUNDS, MEASURE_SAMPLES, MEASURE_SETTLE,
    MEASURE_TAA_SCALES, SWITCHES,
};

/// Compiling can take this long on a first visit.
const ANSWER_MS: i32 = 45_000;
const IDLE: &str = "Flips each switch a few times and times your GPU. Takes up to a minute.";

impl Drawing {
    /// What the address, the choice stored here or else the app's own default
    /// says. Call it after [`SettingsStore::reset_if_asked`], and give the
    /// worker the answer.
    pub fn of_page(store: &SettingsStore, forward_by_default: bool) -> Self {
        Self::choose(
            url::query_has,
            store.get_bool("forward"),
            store.get_bool("prepass"),
            forward_by_default,
        )
    }
}

/// What the panel needs from the app.
pub struct GraphicsHooks {
    /// Posts a message to the worker that runs the renderer.
    pub post: Box<dyn Fn(&JsValue)>,
    /// While costs are measured: the app can stand still, for steadier
    /// figures.
    pub freeze: Option<Box<dyn Fn(bool)>>,
}

struct Row {
    info: SwitchInfo,
    label: HtmlElement,
    input: HtmlInputElement,
    cost: HtmlElement,
}

struct Dom {
    panel: HtmlElement,
    close: HtmlElement,
    now: HtmlElement,
    go: HtmlButtonElement,
    state: HtmlElement,
    report: HtmlElement,
    text: HtmlTextAreaElement,
    form: HtmlElement,
    drawing: Vec<Row>,
    rows: Vec<Row>,
}

struct Inner {
    title: String,
    store: SettingsStore,
    drawing: Drawing,
    hooks: GraphicsHooks,
    settings: RefCell<Option<SettingsPanel>>,
    dom: Dom,
    changes: RefCell<Switches>,
    /// The switches there are, as the scene has them.
    scene: RefCell<Switches>,
    ready: Cell<bool>,
    measuring: Cell<bool>,
    stop: Cell<bool>,
    last_id: Cell<u32>,
    /// What to call once the message with that id is answered.
    waiting: RefCell<BTreeMap<u32, js_sys::Function>>,
    answers: RefCell<BTreeMap<u32, GraphicsToPage>>,
    // What the renderer was last told, by way of `post`.
    size: Cell<Option<(u32, u32)>>,
    aa: Cell<Option<AaMode>>,
    taa_scale: Cell<Option<f32>>,
    stats_view: RefCell<Option<JsValue>>,
    /// The mode the renderer has while costs are measured.
    drawn: Cell<Option<AaMode>>,
}

/// See the module docs. Cheap to clone (a handle). Lives as long as the page.
#[derive(Clone)]
pub struct GraphicsPanel {
    inner: Rc<Inner>,
}

impl GraphicsPanel {
    /// Builds the panel into `container` (hidden). `title`: the app's name, for
    /// the report. `drawing`: what the worker was started with.
    pub fn new(
        container: &Element,
        store: SettingsStore,
        title: &str,
        drawing: Drawing,
        hooks: GraphicsHooks,
    ) -> Self {
        let changes = storage::get(&store.key("graphics"))
            .and_then(|text| js_sys::JSON::parse(&text).ok())
            .map(|stored| known(&stored))
            .unwrap_or_default();
        add_style();
        let dom = build(container);
        let panel = Self {
            inner: Rc::new(Inner {
                title: title.to_string(),
                store,
                drawing,
                hooks,
                settings: RefCell::new(None),
                dom,
                changes: RefCell::new(changes),
                scene: RefCell::default(),
                ready: Cell::new(false),
                measuring: Cell::new(false),
                stop: Cell::new(false),
                last_id: Cell::new(0),
                waiting: RefCell::default(),
                answers: RefCell::default(),
                size: Cell::new(None),
                aa: Cell::new(None),
                taa_scale: Cell::new(None),
                stats_view: RefCell::new(None),
                drawn: Cell::new(None),
            }),
        };
        panel.listen();
        panel.show();
        panel
    }

    /// How the renderer draws, for the worker.
    pub fn drawing(&self) -> Drawing {
        self.inner.drawing
    }

    /// The way here, for `SettingsHooks::extra_rows`.
    pub fn settings_row(&self) -> Element {
        let button = el_text("button", "settings-graphics", "Advanced graphics…");
        attr(&button, "type", "button");
        let panel = self.clone();
        on(&button, "click", move |_| {
            if let Some(settings) = panel.settings() {
                settings.close();
            }
            panel.open();
        });
        button.into()
    }

    /// The renderer has started (the app's `init` was posted) with what
    /// `settings` says.
    pub fn started(&self, settings: &SettingsPanel) {
        self.inner.size.set(Some(settings.backing()));
        self.set_mode(settings.aa());
        *self.inner.settings.borrow_mut() = Some(settings.clone());
    }

    /// To the renderer: every message from the Settings, the auto-tuner and
    /// the stats panel.
    pub fn post<T: Serialize + ?Sized>(&self, message: &T) {
        let Ok(message) = to_js(message) else {
            return;
        };
        if message_type(&message).as_deref() == Some("stats-view") {
            *self.inner.stats_view.borrow_mut() = Some(message.clone());
        } else if let Some(Ok(message)) = SettingsToWorker::from_js(&message) {
            match message {
                SettingsToWorker::Resize { width, height } => {
                    self.inner.size.set(Some((width, height)));
                }
                SettingsToWorker::TaaScale { scale } => self.inner.taa_scale.set(Some(scale)),
                SettingsToWorker::AntiAlias { mode } => self.set_mode(mode),
            }
        }
        if !self.inner.measuring.get() {
            (self.inner.hooks.post)(&message);
        }
    }

    /// What is drawn, for the stats panel's GPU group: (label, value).
    pub fn rows(&self) -> Vec<(String, String)> {
        let inner = &self.inner;
        let scale = self.settings().map_or(1.0, |settings| settings.scale());
        let canvas = inner.size.get().map_or("—".into(), |(width, height)| {
            format!("{width} × {height} ({:.0}%)", scale * 100.0)
        });
        let mut mode = inner.aa.get().map_or("—", AaMode::label).to_string();
        if let Some(scale) = inner.taa_scale.get() {
            mode.push_str(&format!(", drawing at {:.0}%", scale * 100.0));
        }
        vec![
            ("drawn".into(), inner.drawing.label().into()),
            ("canvas".into(), canvas),
            ("anti-aliasing".into(), mode),
        ]
    }

    /// A worker message. Whether it was for here.
    pub fn handle_js(&self, value: &JsValue) -> bool {
        let kind = message_type(value);
        if !matches!(
            kind.as_deref(),
            Some("graphics-options" | "graphics-done" | "measured")
        ) {
            return false;
        }
        let inner = &self.inner;
        match from_js::<GraphicsToPage>(value.clone()) {
            Ok(GraphicsToPage::GraphicsOptions { values }) => {
                *inner.scene.borrow_mut() = values;
                self.show();
            }
            Ok(answer) => {
                let id = match &answer {
                    GraphicsToPage::Measured(measured) => measured.id,
                    GraphicsToPage::GraphicsDone { id, error } => {
                        if let Some(error) = error {
                            self.state(&format!("That didn't work: {error}."));
                        }
                        *id
                    }
                    GraphicsToPage::GraphicsOptions { .. } => return true,
                };
                // The renderer leaves out a message that a newer one has
                // replaced, so this answers the older ones too.
                let newer = inner.waiting.borrow_mut().split_off(&(id + 1));
                let answered = inner.waiting.replace(newer);
                for (id, resolve) in answered {
                    inner.answers.borrow_mut().insert(id, answer.clone());
                    let _ = resolve.call0(&JsValue::NULL);
                }
            }
            Err(error) => self.state(&format!("That didn't work: {error}.")),
        }
        true
    }

    /// The scene is being loaded again.
    pub fn loading(&self) {
        self.inner.ready.set(false);
        self.inner.dom.go.set_disabled(true);
        self.inner.stop.set(true);
    }

    /// The scene is on screen, for the first time or again, and as it was
    /// made.
    pub fn ready(&self) {
        self.inner.ready.set(true);
        self.inner.dom.go.set_disabled(false);
        if !self.inner.changes.borrow().is_empty() {
            self.send();
        }
        let key = self.inner.store.key("graphics_open");
        if let Some(session) = session() {
            if session.get_item(&key).ok().flatten().is_some() {
                let _ = session.remove_item(&key);
                self.open();
            }
        }
    }

    /// The GPU is gone for good (`on_device_lost` in the worker), and only a
    /// reload brings it back. Something that was tried here may be why, and
    /// kept it would be sent again on every visit, and be too much again: so
    /// it is all forgotten. Returns whether something was being tried: then
    /// the device itself may be fine.
    pub fn lost(&self) -> bool {
        let mut tried = self.is_open();
        for name in ["graphics", "forward", "prepass"] {
            let key = self.inner.store.key(name);
            tried |= storage::get(&key).is_some();
            storage::remove(&key);
        }
        self.inner.changes.borrow_mut().clear();
        self.show();
        self.loading();
        tried
    }

    /// From every stats report: the GPU group's headline, and the frame rate.
    pub fn stats(&self, gpu: Option<&str>, fps: Option<f64>) {
        if self.is_open() {
            let fps = fps.map_or(String::new(), |fps| format!(" · {fps:.0} fps"));
            let text = format!("GPU {}{fps}", gpu.unwrap_or("—"));
            self.inner.dom.now.set_text_content(Some(&text));
        }
    }

    /// While true, don't feed the auto-tuner: the reports are about another
    /// picture.
    pub fn is_measuring(&self) -> bool {
        self.inner.measuring.get()
    }

    pub fn is_open(&self) -> bool {
        is_shown(&self.inner.dom.panel)
    }

    pub fn open(&self) {
        self.show();
        let dom = &self.inner.dom;
        set_shown(&dom.panel, true);
        dom.panel.scroll_to_with_x_and_y(0.0, 0.0);
        let _ = dom.close.focus();
    }

    pub fn close(&self) {
        self.inner.stop.set(true);
        set_shown(&self.inner.dom.panel, false);
    }

    fn settings(&self) -> Option<SettingsPanel> {
        self.inner.settings.borrow().clone()
    }

    fn set_mode(&self, mode: AaMode) {
        self.inner.aa.set(Some(mode));
        self.inner.taa_scale.set(mode.taa_render_scale());
    }

    fn state(&self, text: &str) {
        self.inner.dom.state.set_text_content(Some(text));
    }

    /// Every switch as it is set.
    fn values(&self) -> Switches {
        let mut values = self.inner.scene.borrow().clone();
        for (name, on) in self.inner.changes.borrow().iter() {
            if let Some(value) = values.get_mut(name) {
                *value = *on;
            }
        }
        values
    }

    fn show(&self) {
        let dom = &self.inner.dom;
        let drawing = self.inner.drawing;
        dom.drawing[0].input.set_checked(drawing.forward);
        dom.drawing[1].input.set_checked(drawing.prepass);
        dom.drawing[1].input.set_disabled(!drawing.forward);
        let values = self.values();
        for row in &dom.rows {
            let value = values.get(row.info.name);
            set_shown(&row.label, value.is_some());
            row.input.set_checked(value.copied().unwrap_or(false));
        }
        let mut from = 0;
        let groups = dom.form.children();
        for (index, (_, switches)) in SWITCHES.iter().enumerate() {
            let rows = &dom.rows[from..from + switches.len()];
            from += switches.len();
            // The first group is how things are drawn.
            if let Some(group) = groups.item(index as u32 + 1) {
                let any = rows.iter().any(|row| values.contains_key(row.info.name));
                set_shown(group.unchecked_ref(), any);
            }
        }
    }

    fn listen(&self) {
        let dom = &self.inner.dom;
        let panel = self.clone();
        on(&dom.close, "click", move |_| panel.close());
        let panel = self.clone();
        on(&dom.go, "click", move |_| {
            if panel.is_measuring() {
                panel.inner.stop.set(true);
            } else if panel.inner.ready.get() {
                let panel = panel.clone();
                spawn_local(async move { panel.measure().await });
            }
        });
        for (row, key) in dom.drawing.iter().zip(["forward", "prepass"]) {
            let (panel, input) = (self.clone(), row.input.clone());
            on(&row.input, "change", move |_| {
                if panel.is_measuring() {
                    return panel.show();
                }
                for (key, on) in panel.inner.drawing.choice(key, input.checked()) {
                    panel.inner.store.set_bool(key, on);
                }
                panel.draw_again();
            });
        }
        for row in &dom.rows {
            let (panel, input, name) = (self.clone(), row.input.clone(), row.info.name);
            on(&row.input, "change", move |_| {
                if panel.is_measuring() {
                    return panel.show();
                }
                let as_in_scene = panel.inner.scene.borrow().get(name) == Some(&input.checked());
                {
                    let mut changes = panel.inner.changes.borrow_mut();
                    if as_in_scene {
                        changes.remove(name);
                    } else {
                        changes.insert(name.to_string(), input.checked());
                    }
                }
                panel.changed();
            });
        }
        if let Ok(Some(back)) = dom.panel.query_selector(".graphics-back") {
            let panel = self.clone();
            on(&back, "click", move |_| {
                panel.close();
                if let Some(settings) = panel.settings() {
                    settings.open();
                }
            });
        }
        if let Ok(Some(normal)) = dom.panel.query_selector(".graphics-normal") {
            let panel = self.clone();
            on(&normal, "click", move |_| {
                if !panel.is_measuring() {
                    panel.inner.changes.borrow_mut().clear();
                    panel.changed();
                }
            });
        }
        if let Ok(Some(copy)) = dom.report.query_selector("button") {
            let (text, button) = (dom.text.clone(), copy.clone());
            on(&copy, "click", move |_| {
                // Selected in any case: then there is Ctrl+C.
                text.select();
                let Some(clipboard) = clipboard() else { return };
                let (value, button) = (text.value(), button.clone());
                spawn_local(async move {
                    if JsFuture::from(clipboard.write_text(&value)).await.is_ok() {
                        button.set_text_content(Some("Copied"));
                    }
                });
            });
        }
        // Keys pressed in here are not the app's, nor the page's.
        on(&dom.panel, "keydown", |event| {
            if !is_escape(&event) {
                event.stop_propagation();
            }
        });
        // Escape closes it, wherever the focus is, and goes no further: a game
        // opens its settings with it. Those can be open over this, and are
        // first then.
        if let Some(window) = web_sys::window() {
            let panel = self.clone();
            on_with_capture(&window, "keydown", true, move |event| {
                let settings_open = panel.settings().is_some_and(|settings| settings.is_open());
                if is_escape(&event) && panel.is_open() && !settings_open {
                    event.prevent_default();
                    event.stop_immediate_propagation();
                    panel.close();
                }
            });
        }
    }

    /// Something was switched: remembers and sends it.
    fn changed(&self) {
        let key = self.inner.store.key("graphics");
        {
            let changes = self.inner.changes.borrow();
            let text = to_js(&*changes)
                .ok()
                .and_then(|value| js_sys::JSON::stringify(&value).ok());
            match text {
                Some(text) if !changes.is_empty() => storage::set(&key, &String::from(text)),
                _ => storage::remove(&key),
            }
        }
        self.show();
        self.send();
    }

    fn send(&self) {
        if self.inner.ready.get() {
            let values = self.inner.changes.borrow().clone();
            let id = self.next_id();
            self.tell(&GraphicsToWorker::Graphics { id, values });
        }
    }

    /// Loads the page again, and the panel comes back. The address must not win
    /// over the choice, or forget it.
    fn draw_again(&self) {
        if let Some(session) = session() {
            let _ = session.set_item(&self.inner.store.key("graphics_open"), "1");
        }
        let Some(window) = web_sys::window() else {
            return;
        };
        let location = window.location();
        if let Some(url) = location
            .href()
            .ok()
            .and_then(|href| web_sys::Url::new(&href).ok())
        {
            for name in ["forward", "visibility", "prepass", "reset"] {
                url.search_params().delete(name);
            }
            if let Ok(history) = window.history() {
                let href = url.href();
                let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&href));
            }
        }
        let _ = location.reload();
    }

    // ── Measuring ──

    fn next_id(&self) -> u32 {
        self.inner.last_id.set(self.inner.last_id.get() + 1);
        self.inner.last_id.get()
    }

    /// Past [`Self::post`], which is quiet while costs are measured.
    fn tell<T: Serialize>(&self, message: &T) {
        if let Ok(message) = to_js(message) {
            (self.inner.hooks.post)(&message);
        }
    }

    async fn ask(&self, id: u32, message: GraphicsToWorker) -> Result<GraphicsToPage, String> {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            if let Some(window) = web_sys::window() {
                let _ = window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ANSWER_MS);
            }
            self.inner.waiting.borrow_mut().insert(id, resolve);
        });
        self.tell(&message);
        let _ = JsFuture::from(promise).await;
        self.inner.waiting.borrow_mut().remove(&id);
        let answer = self.inner.answers.borrow_mut().remove(&id);
        answer.ok_or_else(|| "the renderer did not answer".to_string())
    }

    async fn apply(&self, values: &Switches) -> Result<(), String> {
        let (id, values) = (self.next_id(), values.clone());
        match self
            .ask(id, GraphicsToWorker::Graphics { id, values })
            .await?
        {
            GraphicsToPage::GraphicsDone {
                error: Some(error), ..
            } => Err(error),
            _ => Ok(()),
        }
    }

    /// Times the picture as it is.
    async fn time(&self) -> Result<Measured, String> {
        if self.inner.stop.get() {
            return Err("stopped".into());
        }
        if document().hidden() {
            return Err("the page was hidden".into());
        }
        let id = self.next_id();
        let (settle, samples) = (MEASURE_SETTLE, MEASURE_SAMPLES);
        match self
            .ask(
                id,
                GraphicsToWorker::Measure {
                    id,
                    settle,
                    samples,
                },
            )
            .await?
        {
            GraphicsToPage::Measured(measured) => Ok(measured),
            _ => Err("the renderer did something else".into()),
        }
    }

    /// The picture as it is set, for the total, too.
    async fn time_as_set(&self, all: &mut Vec<Measured>) -> Result<f64, String> {
        let measured = self.time().await?;
        let figure = measured.figure();
        all.push(measured);
        Ok(figure)
    }

    /// As set, and drawn another way.
    async fn probe(
        &self,
        label: &str,
        (share, aa, scale): (f64, Option<AaMode>, Option<f32>),
        all: &mut Vec<Measured>,
    ) -> Result<Probe, String> {
        self.state(&format!("{label}."));
        let (mut as_set, mut another) = (Vec::new(), Vec::new());
        for round in 0..MEASURE_ROUNDS {
            // In turns, as for a switch.
            for changed in [round % 2 == 1, round % 2 == 0] {
                if changed {
                    self.picture(share, aa, scale);
                    another.push(self.time().await?.figure());
                } else {
                    self.picture_as_set();
                    as_set.push(self.time_as_set(all).await?);
                }
            }
        }
        Ok(Probe {
            label: label.to_string(),
            cost: Cost::of(&another),
            as_set: Cost::of(&as_set).ms,
        })
    }

    /// While costs are measured the picture is not the Settings': a share of
    /// the canvas size, another mode, another scale for TAA to draw at.
    fn picture(&self, share: f64, aa: Option<AaMode>, scale: Option<f32>) {
        let inner = &self.inner;
        if let Some((width, height)) = inner.size.get() {
            let part = |side: u32| ((f64::from(side) * share).round() as u32).max(1);
            let (width, height) = (part(width), part(height));
            self.tell(&SettingsToWorker::Resize { width, height });
        }
        if let Some(mode) = aa.filter(|_| aa != inner.drawn.get()) {
            self.tell(&SettingsToWorker::AntiAlias { mode });
            inner.drawn.set(aa);
        }
        // After the mode, which brings a scale of its own.
        if let Some(scale) = scale.filter(|_| aa == inner.aa.get()) {
            self.tell(&SettingsToWorker::TaaScale { scale });
        }
    }

    fn picture_as_set(&self) {
        self.picture(1.0, self.inner.aa.get(), self.inner.taa_scale.get());
    }

    async fn measure(&self) {
        let inner = &self.inner;
        inner.measuring.set(true);
        inner.stop.set(false);
        inner.drawn.set(inner.aa.get());
        inner.dom.go.set_text_content(Some("Stop"));
        let _ = inner.dom.panel.class_list().add_1("measuring");
        for row in &inner.dom.rows {
            row.cost.set_text_content(None);
        }
        let freeze = |on: bool| {
            if let Some(freeze) = &inner.hooks.freeze {
                freeze(on);
            }
        };
        freeze(true);
        // Timing every pass for the stats costs something itself.
        if let Ok(quiet) = js_sys::JSON::parse(r#"{"type":"stats-view","shown":false,"open":[]}"#) {
            (inner.hooks.post)(&quiet);
        }
        match self.measure_all().await {
            Ok(report) => {
                let text = report.text();
                inner.dom.text.set_value(&text);
                set_shown(&inner.dom.report, true);
                web_sys::console::info_1(&text.into());
                self.state("Done. The figures are milliseconds of GPU time per frame.");
            }
            Err(error) => self.state(&format!("Not finished: {error}.")),
        }
        self.picture_as_set();
        inner.measuring.set(false);
        if let Some(view) = &*inner.stats_view.borrow() {
            (inner.hooks.post)(view);
        }
        freeze(false);
        self.send();
        inner.dom.go.set_text_content(Some("Measure again"));
        let _ = inner.dom.panel.class_list().remove_1("measuring");
    }

    async fn measure_all(&self) -> Result<GraphicsReport, String> {
        let set = self.values();
        self.apply(&set).await?;
        let mut all = Vec::new();
        self.time_as_set(&mut all).await?;
        let rows = &self.inner.dom.rows;
        let mut switches = Vec::new();
        for row in rows.iter().filter(|row| set.contains_key(row.info.name)) {
            let (name, label) = (row.info.name, row.info.label);
            let on = set[name];
            self.state(&format!(
                "{} of {}: {label}.",
                switches.len() + 1,
                set.len()
            ));
            let mut switched = set.clone();
            switched.insert(name.to_string(), !on);
            let mut pairs = Vec::new();
            for round in 0..MEASURE_ROUNDS {
                // As set and switched, then the other way round: whatever
                // drifts, drifts for both.
                let mut pair = (0.0, 0.0);
                for changed in [round % 2 == 1, round % 2 == 0] {
                    if changed {
                        self.apply(&switched).await?;
                        pair.1 = self.time().await?.figure();
                    } else {
                        self.apply(&set).await?;
                        pair.0 = self.time_as_set(&mut all).await?;
                    }
                }
                pairs.push(pair);
            }
            let cost = Cost::of_switch(&pairs, on);
            let text = if cost.is_clear() {
                format!("{} ms", cost.signed())
            } else {
                "~0".into()
            };
            row.cost.set_text_content(Some(&text));
            switches.push(SwitchCost {
                label: label.to_string(),
                on,
                cost,
            });
        }
        self.apply(&set).await?;
        let (aa, scale) = (self.inner.aa.get(), self.inner.taa_scale.get());
        let mut probes = Vec::new();
        let mut ways = vec![
            ("Half as wide and high".to_string(), (0.5, aa, scale)),
            (
                "Without anti-aliasing".into(),
                (1.0, Some(AaMode::Off), None),
            ),
        ];
        if scale.is_some() {
            ways.extend(MEASURE_TAA_SCALES.map(|scale| {
                let label = format!("TAA drawing at {:.0}%", scale * 100.0);
                (label, (1.0, aa, Some(scale)))
            }));
        }
        for (label, way) in ways {
            probes.push(self.probe(&label, way, &mut all).await?);
        }
        let mut about = self.rows();
        if let Some(window) = web_sys::window() {
            about.push((
                "pixel ratio".into(),
                window.device_pixel_ratio().to_string(),
            ));
            about.push((
                "browser".into(),
                window.navigator().user_agent().unwrap_or_default(),
            ));
        }
        Ok(GraphicsReport {
            title: self.inner.title.clone(),
            about,
            base: Base::of(&all),
            switches,
            probes,
        })
    }
}

/// What is stored, without anything that isn't a switch.
fn known(stored: &JsValue) -> Switches {
    SWITCHES
        .iter()
        .flat_map(|(_, switches)| switches.iter())
        .filter_map(|info| {
            let value = js_sys::Reflect::get(stored, &info.name.into()).ok()?;
            Some((info.name.to_string(), value.as_bool()?))
        })
        .collect()
}

fn session() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

/// `None` where the page isn't secure: the binding would be undefined.
fn clipboard() -> Option<web_sys::Clipboard> {
    let clipboard = web_sys::window()?.navigator().clipboard();
    (!clipboard.is_undefined()).then_some(clipboard)
}

fn is_escape(event: &web_sys::Event) -> bool {
    event
        .dyn_ref::<KeyboardEvent>()
        .is_some_and(|key| key.key() == "Escape")
}

fn add_style() {
    let document = document();
    if document.get_element_by_id(GRAPHICS_STYLE_ID).is_some() {
        return;
    }
    if let Some(head) = document.head() {
        let style = el_text("style", "", GRAPHICS_CSS);
        style.set_id(GRAPHICS_STYLE_ID);
        // First, so that the app's own rules win.
        let _ = head.insert_before(&style, head.first_child().as_ref());
    }
}

fn button(class: &str, text: &str) -> HtmlButtonElement {
    let button = el_text("button", class, text);
    attr(&button, "type", "button");
    button.unchecked_into()
}

fn group(form: &Element, title: &str, switches: &[SwitchInfo]) -> Vec<Row> {
    let fieldset = el("fieldset", "");
    append(&fieldset, &el_text("legend", "", title));
    let rows = switches
        .iter()
        .map(|info| {
            let input: HtmlInputElement = el("input", "").unchecked_into();
            input.set_type("checkbox");
            input.set_name(info.name);
            let words = el_text("span", "", info.label);
            append(&words, &el_text("small", "", info.about));
            let cost = el("output", "");
            let label = el("label", "");
            append(&label, &input);
            append(&label, &words);
            append(&label, &cost);
            append(&fieldset, &label);
            Row {
                info: *info,
                label,
                input,
                cost,
            }
        })
        .collect();
    append(form, &fieldset);
    rows
}

fn build(container: &Element) -> Dom {
    let panel = el("aside", "graphics");
    attr(&panel, "aria-label", "Advanced graphics");
    set_shown(&panel, false);
    let close = button("graphics-close", "×");
    attr(&close, "aria-label", "Close");
    let now = el_text("p", "graphics-now", "GPU …");
    let go = button("graphics-go", "Measure what each costs");
    go.set_disabled(true);
    let state = el_text("p", "graphics-state", IDLE);
    attr(&state, "role", "status");
    let report = el("div", "graphics-report");
    set_shown(&report, false);
    let text: HtmlTextAreaElement = el("textarea", "").unchecked_into();
    text.set_read_only(true);
    text.set_rows(12);
    attr(&text, "spellcheck", "false");
    attr(&text, "aria-label", "The report");
    append(&report, &text);
    append(&report, &button("", "Copy the report"));
    let form = el("form", "");
    on(&form, "submit", |event| event.prevent_default());
    let drawing = group(
        &form,
        "How it is drawn (loads the page again)",
        &DRAWING_SWITCHES,
    );
    let rows = SWITCHES
        .iter()
        .flat_map(|(title, switches)| group(&form, title, switches))
        .collect();
    append(&panel, &button("graphics-back", "‹ Settings"));
    append(&panel, &close);
    append(&panel, &el_text("h2", "", "Advanced graphics"));
    for part in [&now, go.as_ref(), &state, &report, &form] {
        append(&panel, part);
    }
    append(&panel, &button("graphics-normal", "Back to normal"));
    append(container, &panel);
    Dom {
        panel,
        close: close.into(),
        now,
        go,
        state,
        report,
        text,
        form,
        drawing,
        rows,
    }
}
