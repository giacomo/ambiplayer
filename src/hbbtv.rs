//! HbbTV: die Seite eines Senders über dem laufenden Bild.
//!
//! Die Seiten erwarten einen Fernseher. `hbbtv.js` bildet das Nötigste davon nach,
//! die Fernbedienung ersetzt die Tastatur. WebView2 zeichnet in eine eigene Ebene
//! über dem Video, denn ein Kindfenster ließe das Video nicht durchscheinen.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::io::Read;
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_COLOR, CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2,
    ICoreWebView2_4, ICoreWebView2_8, ICoreWebView2CompositionController, ICoreWebView2Controller,
    ICoreWebView2Controller2, ICoreWebView2Environment3, ICoreWebView2EnvironmentOptions,
    ICoreWebView2Settings2,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2,
};
use ureq::ResponseExt;
use windows::core::{HSTRING, IUnknown, Interface, PWSTR, w};
use winit::event_loop::EventLoopProxy;

use crate::app::UserEvent;
use crate::layout::Settings;
use crate::vlc::Frame;

const AGENT: &str = "HbbTV/1.5.1 (+DRM; AmbiPlayer; AmbiPlayer; 0.4; ; ;)";
/// Für diese Breite sind die Seiten gezeichnet.
const WIDTH: f64 = 1280.0;
const SHIM: &str = include_str!("hbbtv.js");
/// So viel reicht, um eine Fernseherseite zu erkennen.
const PEEK: u64 = 400_000;

/// Tastennummern einer Fernbedienung.
pub mod key {
    pub const RED: u32 = 403;
    pub const GREEN: u32 = 404;
    pub const YELLOW: u32 = 405;
    pub const BLUE: u32 = 406;

    /// Die Gruppe, mit der eine Seite diese Taste anmeldet (`keyset.setValue`).
    pub fn group(code: u32) -> u32 {
        match code {
            RED => 0x1,
            GREEN => 0x2,
            YELLOW => 0x4,
            BLUE => 0x8,
            // Ziffern, sonst Pfeile, OK und Zurück.
            48..=57 => 0x100,
            _ => 0x10,
        }
    }
    pub const BACK: u32 = 461;
    pub const ENTER: u32 = 13;
    pub const LEFT: u32 = 37;
    pub const UP: u32 = 38;
    pub const RIGHT: u32 = 39;
    pub const DOWN: u32 = 40;
}

/// Was die Seite vom Player will.
#[derive(Debug, PartialEq)]
pub enum Request {
    Close,
    /// Die Seite ist geladen.
    Ready,
    /// Die Tastengruppen, die die Seite haben will.
    Keys(u32),
    /// Ein Video aus der Seite, das der Player abspielen soll.
    Play(String),
    Resume,
    Pause,
    Stop,
    Seek(i64),
    /// Die Seite spielt selbst Ton (oder wieder nicht mehr).
    Quiet(bool),
    /// Die Seite zeigt selbst ein Video, das sie füllt (oder wieder nicht mehr).
    Picture(bool),
}

/// Liest eine Nachricht aus `hbbtv.js`.
fn request(message: &str) -> Option<Request> {
    let message: Value = serde_json::from_str(message).ok()?;
    Some(match message["do"].as_str()? {
        "close" => Request::Close,
        "keys" => Request::Keys(u32::try_from(message["mask"].as_u64()?).ok()?),
        "play" => Request::Play(message["url"].as_str().filter(|u| is_web(u))?.to_owned()),
        "resume" => Request::Resume,
        "pause" => Request::Pause,
        "stop" => Request::Stop,
        "seek" => Request::Seek(message["ms"].as_f64()? as i64),
        "quiet" => Request::Quiet(message["on"].as_bool()?),
        "picture" => Request::Picture(message["on"].as_bool()?),
        _ => return None,
    })
}

pub fn is_web(url: &str) -> bool {
    let start = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    start.starts_with("http://") || start.starts_with("https://")
}

/// Eine Adresse als Herkunft (`http://host:port`), wie Chromium sie erwartet. Nur einfaches
/// HTTP braucht die Ausnahme. Was weitere Startoptionen einschleusen könnte, fällt weg.
fn origin(address: &str) -> Option<String> {
    let (scheme, rest) = address.trim().split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._:[]".contains(c);
    (scheme.eq_ignore_ascii_case("http") && !host.is_empty() && host.chars().all(plain))
        .then(|| format!("http://{}", host.to_ascii_lowercase()))
}

/// Startoptionen für WebView2. Am Fernseher darf eine Seite jederzeit mit Ton abspielen;
/// die nachgereichten Tasten hält Chromium dagegen nicht für eine Eingabe. Er ruft auch
/// `http` als `http` ab: Manche Senderseiten gibt es nur so, und Chromiums Versuch mit
/// `https` endet dort in einer Warnung statt auf der Seite. `secure` sind Adressen, die als
/// sicherer Kontext gelten sollen.
fn arguments(secure: &BTreeSet<String>) -> String {
    let mut arguments = String::from(
        "--autoplay-policy=no-user-gesture-required \
         --disable-features=HttpsUpgrades,HttpsFirstBalancedModeAutoEnable",
    );
    let origins: Vec<_> = secure.iter().filter_map(|a| origin(a)).collect();
    if !origins.is_empty() {
        arguments += " --unsafely-treat-insecure-origin-as-secure=";
        arguments += &origins.join(",");
    }
    arguments
}

/// Das eigene Skript aus den Einstellungen.
fn extra(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    std::fs::read_to_string(path).map_err(|e| eprintln!("hbbtv: {path}: {e}")).ok()
}

fn for_tv(content_type: &str, body: &str) -> bool {
    let kind = content_type.to_ascii_lowercase();
    let body = body.to_ascii_lowercase();
    kind.contains("hbbtv")
        || kind.contains("ce-html")
        || ["oipf", "video/broadcast", "//hbbtv//"].iter().any(|mark| body.contains(mark))
}

/// Wohin eine Seite sofort weiterleitet (`<meta http-equiv="refresh">`).
fn refresh(body: &str) -> Option<&str> {
    // Nur die Buchstaben werden klein, die Stellen bleiben dieselben.
    let lower = body.to_ascii_lowercase();
    lower.match_indices("<meta").find_map(|(start, _)| {
        let end = start + lower[start..].find('>')?;
        let tag = &lower[start..end];
        if !tag.contains("http-equiv=\"refresh\"") && !tag.contains("http-equiv='refresh'") {
            return None;
        }
        let target = body[start + tag.find("url=")? + 4..end].trim_start_matches(['\'', '"']);
        let target = target.split(['\'', '"']).next().unwrap_or_default().trim();
        Some(target).filter(|t| !t.is_empty())
    })
}

/// Fragt die Adresse ab, ohne etwas daraus auszuführen. Blockiert, gehört also in einen
/// eigenen Thread.
pub fn available(url: &str) -> bool {
    let mut url = url.to_owned();
    // Manche Sender leiten erst weiter, und die Fernseherseite steht dahinter. Die Zahl ist
    // begrenzt, damit sich zwei Seiten nicht endlos hin- und herschicken.
    for _ in 0..3 {
        if !is_web(&url) {
            return false;
        }
        let request = crate::playlist::agent().get(&url).header("User-Agent", AGENT);
        let Ok(mut response) = request.call() else { return false };
        let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok());
        let kind = kind.unwrap_or_default().to_owned();
        let mut body = Vec::new();
        if response.body_mut().as_reader().take(PEEK).read_to_end(&mut body).is_err() {
            return false;
        }
        let body = String::from_utf8_lossy(&body);
        if for_tv(&kind, &body) {
            return true;
        }
        let Some(next) = refresh(&body) else { return false };
        url = crate::playlist::resolve(&response.get_uri().to_string(), next);
    }
    false
}

/// Fernseherseiten tragen einen Typ, den Chromium nicht anzeigt, sondern speichern
/// will. Liefert für solche Antworten die Kopfzeilen mit einem Typ, den es anzeigt.
fn retyped(paused: &Value) -> Option<Vec<Value>> {
    let mut found = false;
    let mut headers = Vec::new();
    for header in paused["responseHeaders"].as_array()? {
        let name = header["name"].as_str().unwrap_or_default().to_ascii_lowercase();
        match name.as_str() {
            // Der Inhalt kommt ausgepackt zurück.
            "content-encoding" | "content-length" => {}
            "content-type" => {
                let value = header["value"].as_str().unwrap_or_default();
                let kind = value.split(';').next().unwrap_or_default().to_ascii_lowercase();
                found = kind.contains("vnd.hbbtv.xhtml") || kind.contains("ce-html");
                let mut header = header.clone();
                header["value"] = json!("application/xhtml+xml; charset=utf-8");
                headers.push(header);
            }
            _ => headers.push(header.clone()),
        }
    }
    found.then_some(headers)
}

/// Antwortet hier ein Video oder Ton statt einer Seite?
fn is_media(paused: &Value) -> bool {
    paused["responseHeaders"].as_array().into_iter().flatten().any(|header| {
        let name = header["name"].as_str().unwrap_or_default();
        let value = header["value"].as_str().unwrap_or_default().to_ascii_lowercase();
        name.eq_ignore_ascii_case("content-type")
            && (value.starts_with("video/")
                || value.starts_with("audio/")
                || value.contains("dash+xml")
                || value.contains("mpegurl"))
    })
}

/// Ein Befehl an die Entwicklerschnittstelle; `then` bekommt ihre Antwort.
fn devtools(
    webview: &ICoreWebView2,
    method: &str,
    params: &Value,
    then: impl FnOnce(Option<Value>) -> windows::core::Result<()> + 'static,
) -> windows::core::Result<()> {
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, text| {
        then(result.ok().and_then(|()| serde_json::from_str(&text).ok()))
    }));
    let (method, params) = (HSTRING::from(method), HSTRING::from(params.to_string()));
    // SAFETY: Beide Zeichenketten leben über den Aufruf hinaus.
    unsafe { webview.CallDevToolsProtocolMethod(&method, &params, &done) }
}

/// Lässt eine angehaltene Antwort weiterlaufen, Fernseherseiten mit neuem Typ.
fn resume(webview: ICoreWebView2, paused: &Value) -> windows::core::Result<()> {
    let id = paused["requestId"].clone();
    let original = json!({ "requestId": id });
    if is_media(paused) {
        let blocked = json!({ "requestId": id, "errorReason": "BlockedByClient" });
        return devtools(&webview, "Fetch.failRequest", &blocked, |_| Ok(()));
    }
    let status = paused["responseStatusCode"].as_u64();
    let Some((status, headers)) = status.zip(retyped(paused)) else {
        return devtools(&webview, "Fetch.continueRequest", &original, |_| Ok(()));
    };
    let view = webview.clone();
    devtools(&webview, "Fetch.getResponseBody", &json!({ "requestId": id }), move |answer| {
        let body = answer.as_ref().and_then(|a| {
            let body = a["body"].as_str()?;
            Some(if a["base64Encoded"].as_bool()? { body.to_owned() } else { BASE64.encode(body) })
        });
        match body {
            Some(body) => {
                let page = json!({
                    "requestId": id, "responseCode": status,
                    "responseHeaders": headers, "body": body,
                });
                devtools(&view, "Fetch.fulfillRequest", &page, |_| Ok(()))
            }
            // Sonst bliebe die Seite für immer angehalten.
            None => devtools(&view, "Fetch.continueRequest", &original, |_| Ok(())),
        }
    })
}

/// Hält jede Seite vor dem Anzeigen an und lädt dann `url`.
fn load(webview: ICoreWebView2, url: &str) -> windows::core::Result<()> {
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(|webview, args| {
        let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
        let mut text = PWSTR::null();
        // SAFETY: `take_pwstr` gibt die gelieferte Zeichenkette wieder frei.
        unsafe { args.ParameterObjectAsJson(&mut text)? };
        let Ok(paused) = serde_json::from_str::<Value>(&take_pwstr(text)) else { return Ok(()) };
        resume(webview, &paused)
    }));
    // SAFETY: Aufrufe auf dem Thread, dem die Ansicht gehört.
    unsafe {
        let paused = webview.GetDevToolsProtocolEventReceiver(w!("Fetch.requestPaused"))?;
        let mut token = 0;
        paused.add_DevToolsProtocolEventReceived(&handler, &mut token)?;
    }
    let patterns = json!({ "patterns": [{ "resourceType": "Document", "requestStage": "Response" }] });
    let (page, url) = (webview.clone(), HSTRING::from(url));
    // SAFETY: wie oben.
    devtools(&webview, "Fetch.enable", &patterns, move |_| unsafe { page.Navigate(&url) })
}

/// Das größte 16:9-Feld in der Mitte des Fensters: links, oben, Breite, Höhe.
fn field(width: u32, height: u32) -> (u32, u32, u32, u32) {
    let w = width.min(height * 16 / 9);
    let h = height.min(width * 9 / 16);
    ((width - w) / 2, (height - h) / 2, w, h)
}

/// Wo die Seite im Fenster steht: links, oben, Breite, Höhe und Vergrößerung.
#[derive(Clone, Copy, PartialEq)]
pub struct Place {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    zoom: f64,
}

impl Place {
    /// Für ein Fenster dieser Größe bei dieser Windows-Skalierung.
    pub fn new(width: u32, height: u32, scale: f64) -> Self {
        let (x, y, width, height) = field(width, height);
        let zoom = f64::from(width.max(1)) / (WIDTH * scale);
        Self { x, y, width, height, zoom }
    }
}

/// Der laufende Sender, wie ihn die Seite zu sehen bekommt.
#[derive(Clone, Copy)]
pub struct Channel<'a> {
    pub name: &'a str,
    /// `onid.tsid.sid` aus der Playlist, oder leer.
    pub triplet: &'a str,
}

/// `hbbtv.js` mit den Angaben zum Sender.
fn script(channel: Channel) -> String {
    let [onid, tsid, sid] = triplet(channel.triplet);
    SHIM.replace("__TRIPLET__", &format!("[{onid}, {tsid}, {sid}]"))
        .replace("__CHANNEL__", &quoted(channel.name))
}

/// Die drei Zahlen der Kennung, lauter Nullen, wenn sie fehlt oder nicht stimmt.
fn triplet(text: &str) -> [u16; 3] {
    let parts: Vec<_> = text.split('.').map(|p| p.trim().parse::<u16>()).collect();
    match parts[..] {
        [Ok(onid), Ok(tsid), Ok(sid)] => [onid, tsid, sid],
        _ => [0; 3],
    }
}

/// Als Zeichenkette in JavaScript.
fn quoted(text: &str) -> String {
    let inner: String = text
        .chars()
        .map(|c| match c {
            '"' | '\\' => format!("\\{c}"),
            c if c.is_control() || matches!(c, '<' | '\u{2028}' | '\u{2029}') => {
                format!("\\u{:04x}", u32::from(c))
            }
            c => c.to_string(),
        })
        .collect();
    format!("\"{inner}\"")
}

/// Die Ebene über dem Video. Je Fenster gibt es nur eine, sie bleibt bestehen.
pub struct Layer {
    device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
}

impl Layer {
    pub fn new(window: isize) -> windows::core::Result<Self> {
        // SAFETY: `window` ist das Handle des Hauptfensters.
        unsafe {
            let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
            // „topmost“: über allem, was das Fenster sonst zeigt.
            let target = device.CreateTargetForHwnd(HWND(window as _), true)?;
            let root = device.CreateVisual()?;
            target.SetRoot(&root)?;
            device.Commit()?;
            Ok(Self { device, _target: target, root })
        }
    }
}

struct View {
    composition: ICoreWebView2CompositionController,
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
}

struct Shared {
    layer: Rc<Layer>,
    visual: IDCompositionVisual2,
    /// Erst da, wenn WebView2 gestartet ist.
    view: RefCell<Option<View>>,
    closed: Cell<bool>,
    place: Cell<Place>,
    muted: Cell<bool>,
    covered: Cell<bool>,
    /// Die rote Taste nach dem Laden drücken.
    menu: Cell<bool>,
}

impl Shared {
    fn arrange(&self) -> windows::core::Result<()> {
        let place = self.place.get();
        let view = self.view.borrow();
        let Some(view) = view.as_ref() else { return Ok(()) };
        let bounds = RECT { left: 0, top: 0, right: place.width as i32, bottom: place.height as i32 };
        // SAFETY: Aufrufe auf dem Thread, dem die Ansicht gehört.
        unsafe {
            view.controller.SetBounds(bounds)?;
            view.controller.SetZoomFactor(place.zoom)?;
            self.visual.SetOffsetX2(place.x as f32)?;
            self.visual.SetOffsetY2(place.y as f32)?;
            self.layer.device.Commit()
        }
    }

    fn silence(&self) -> windows::core::Result<()> {
        let view = self.view.borrow();
        let Some(view) = view.as_ref() else { return Ok(()) };
        // SAFETY: Aufruf auf dem Thread, dem die Ansicht gehört.
        unsafe { view.webview.cast::<ICoreWebView2_8>()?.SetIsMuted(self.muted.get()) }
    }
}

/// Was eine neue Ansicht braucht.
struct Setup {
    window: isize,
    url: String,
    script: String,
    extra: Option<String>,
    arguments: String,
    proxy: EventLoopProxy<UserEvent>,
}

/// WebView2 startet in Schritten; scheitert einer, wird die Seite wieder geschlossen.
fn check(proxy: &EventLoopProxy<UserEvent>, result: windows::core::Result<()>) {
    if let Err(e) = result {
        eprintln!("hbbtv: {e}");
        let _ = proxy.send_event(UserEvent::Hbbtv(Request::Close));
    }
}

fn start(shared: Rc<Shared>, setup: Setup) -> windows::core::Result<()> {
    // Ohne eigenen Ordner legt WebView2 einen neben der EXE an.
    let data = crate::cache::folder().map(|f| HSTRING::from(f.join("hbbtv").as_path()));
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: Noch hat niemand sonst Zugriff auf die Optionen.
    unsafe { options.set_additional_browser_arguments(setup.arguments.clone()) };
    let options = ICoreWebView2EnvironmentOptions::from(options);
    let created = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, environment| {
            let proxy = setup.proxy.clone();
            let next = result.and_then(|()| {
                let Some(environment) = environment else { return Ok(()) };
                let environment: ICoreWebView2Environment3 = environment.cast()?;
                let window = HWND(setup.window as _);
                let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(
                    Box::new(move |result, composition| {
                        let proxy = setup.proxy.clone();
                        let next = result.and_then(|()| match composition {
                            Some(composition) => show(shared, setup, composition),
                            None => Ok(()),
                        });
                        check(&proxy, next);
                        Ok(())
                    }),
                );
                // SAFETY: Das Fenster besteht, solange die Seite offen sein kann.
                unsafe { environment.CreateCoreWebView2CompositionController(window, &handler) }
            });
            check(&proxy, next);
            Ok(())
        },
    ));
    // SAFETY: Zeichenketten leben über den Aufruf hinaus.
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            None,
            data.as_ref().map(|d| windows::core::PCWSTR(d.as_ptr())).unwrap_or_default(),
            &options,
            &created,
        )
    }
}

fn show(
    shared: Rc<Shared>,
    setup: Setup,
    composition: ICoreWebView2CompositionController,
) -> windows::core::Result<()> {
    let controller: ICoreWebView2Controller = composition.cast()?;
    // SAFETY: Aufrufe auf dem Thread, dem die Ansicht gehört.
    unsafe {
        if shared.closed.get() {
            return controller.Close();
        }
        let webview = controller.CoreWebView2()?;
        composition.SetRootVisualTarget(&shared.visual)?;
        let clear = COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 };
        controller.cast::<ICoreWebView2Controller2>()?.SetDefaultBackgroundColor(clear)?;
        controller.SetIsVisible(true)?;
        guard(&webview, &setup.proxy)?;
        ready(&webview, &setup.proxy)?;
        pictures(&webview, &setup.proxy)?;
        if shared.menu.get() {
            call_up(&webview)?;
        }
        *shared.view.borrow_mut() =
            Some(View { composition, controller, webview: webview.clone() });
        shared.arrange()?;
        shared.silence()?;

        let (page, url) = (webview.clone(), setup.url);
        let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
            move |result, _| {
                check(&setup.proxy, result.and_then(|()| load(page, &url)));
                Ok(())
            },
        ));
        let mut script = setup.script;
        if let Some(extra) = setup.extra {
            // Angemeldete Skripte laufen der Reihe nach, das eigene also nach `hbbtv.js`.
            let first = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
            webview.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &first)?;
            script = extra;
        }
        webview.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &added)
    }
}

fn execute(webview: &ICoreWebView2, js: &str) -> windows::core::Result<()> {
    let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    // SAFETY: Aufruf auf dem Thread, dem die Ansicht gehört.
    unsafe { webview.ExecuteScript(&HSTRING::from(js), &done) }
}

/// Am Fernseher wartet die Seite unsichtbar auf die rote Taste. Wurde die schon
/// gedrückt, um sie zu öffnen, bekommt die erste geladene Seite sie nach.
fn call_up(webview: &ICoreWebView2) -> windows::core::Result<()> {
    let waiting = Rc::new(Cell::new(true));
    let loaded = NavigationCompletedEventHandler::create(Box::new(move |webview, _| {
        let Some(webview) = webview.filter(|_| waiting.get()) else { return Ok(()) };
        // Die Seiten richten ihre Tasten erst kurz nach dem Laden ein. Auf einer bloßen
        // Weiterleitung käme die Taste nie an, dann gilt die Seite dahinter.
        let js = format!(
            "document.querySelector('meta[http-equiv=\"refresh\" i]') ? false : \
             (setTimeout(() => window.__apKey && window.__apKey({}), 700), true)",
            key::RED
        );
        let waiting = waiting.clone();
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |_, result| {
            if result == "true" {
                waiting.set(false);
            }
            Ok(())
        }));
        // SAFETY: Aufruf auf dem Thread, dem die Ansicht gehört.
        unsafe { webview.ExecuteScript(&HSTRING::from(js), &done) }
    }));
    let mut token = 0;
    // SAFETY: wie oben.
    unsafe { webview.add_NavigationCompleted(&loaded, &mut token) }
}

/// Meldet dem Player, dass wirklich eine Seite da ist. Fehlerseiten zählen nicht.
fn ready(webview: &ICoreWebView2, proxy: &EventLoopProxy<UserEvent>) -> windows::core::Result<()> {
    let proxy = proxy.clone();
    let loaded = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut success = Default::default();
        // SAFETY: Aufruf auf dem Thread, dem die Ansicht gehört.
        unsafe { args.IsSuccess(&mut success)? };
        if success.as_bool() {
            let _ = proxy.send_event(UserEvent::Hbbtv(Request::Ready));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: wie oben.
    unsafe { webview.add_NavigationCompleted(&loaded, &mut token) }
}

/// Nimmt die Bilder an, die die Seite von sich selbst schickt (siehe `Page::picture`).
fn pictures(webview: &ICoreWebView2, proxy: &EventLoopProxy<UserEvent>) -> windows::core::Result<()> {
    let proxy = proxy.clone();
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |webview, args| {
        let (Some(webview), Some(args)) = (webview, args) else { return Ok(()) };
        let mut text = PWSTR::null();
        // SAFETY: `take_pwstr` gibt die gelieferte Zeichenkette wieder frei.
        unsafe { args.ParameterObjectAsJson(&mut text)? };
        let Ok(sent) = serde_json::from_str::<Value>(&take_pwstr(text)) else { return Ok(()) };
        if let Some(frame) = sent["data"].as_str().and_then(picture) {
            let _ = proxy.send_event(UserEvent::PageFrame(frame));
        }
        // Erst nach der Bestätigung kommt das nächste.
        let seen = json!({ "sessionId": sent["sessionId"] });
        devtools(&webview, "Page.screencastFrameAck", &seen, |_| Ok(()))
    }));
    // SAFETY: Aufrufe auf dem Thread, dem die Ansicht gehört.
    unsafe {
        let sent = webview.GetDevToolsProtocolEventReceiver(w!("Page.screencastFrame"))?;
        let mut token = 0;
        sent.add_DevToolsProtocolEventReceived(&handler, &mut token)?;
    }
    devtools(webview, "Page.enable", &json!({}), |_| Ok(()))
}

/// Ein JPEG in Base64 als Bild, wie es der Player auch vom Video bekommt.
fn picture(data: &str) -> Option<Frame> {
    let bytes = BASE64.decode(data).ok()?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).ok()?;
    let image = image.to_rgba8();
    let mut frame = Frame::default();
    let canvas = frame.canvas(image.width(), image.height());
    for (to, from) in canvas.chunks_exact_mut(4).zip(image.pixels()) {
        let [r, g, b, a] = from.0;
        to.copy_from_slice(&[b, g, r, a]);
    }
    Some(frame)
}

/// Die Seite kommt von irgendwo aus dem Netz: nichts speichern, nichts öffnen.
fn guard(webview: &ICoreWebView2, proxy: &EventLoopProxy<UserEvent>) -> windows::core::Result<()> {
    let navigating = NavigationStartingEventHandler::create(Box::new(|_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut to = PWSTR::null();
        // SAFETY: `take_pwstr` gibt die gelieferte Zeichenkette wieder frei.
        unsafe {
            args.Uri(&mut to)?;
            let to = take_pwstr(to);
            if !is_web(&to) && to != "about:blank" {
                args.SetCancel(true)?;
            }
        }
        Ok(())
    }));
    let new_window = NewWindowRequestedEventHandler::create(Box::new(|_, args| {
        // SAFETY: gültige Ereignisdaten.
        args.map_or(Ok(()), |args| unsafe { args.SetHandled(true) })
    }));
    let download = DownloadStartingEventHandler::create(Box::new(|_, args| {
        eprintln!("hbbtv: download refused");
        // SAFETY: gültige Ereignisdaten.
        args.map_or(Ok(()), |args| unsafe { args.SetCancel(true) })
    }));
    let proxy = proxy.clone();
    let message = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut text = PWSTR::null();
        // SAFETY: wie oben.
        unsafe { args.TryGetWebMessageAsString(&mut text)? };
        if let Some(request) = request(&take_pwstr(text)) {
            let _ = proxy.send_event(UserEvent::Hbbtv(request));
        }
        Ok(())
    }));
    // SAFETY: Aufrufe auf dem Thread, dem die Ansicht gehört.
    unsafe {
        let settings = webview.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.cast::<ICoreWebView2Settings2>()?.SetUserAgent(&HSTRING::from(AGENT))?;
        let mut token = 0;
        webview.add_NavigationStarting(&navigating, &mut token)?;
        webview.add_NewWindowRequested(&new_window, &mut token)?;
        webview.cast::<ICoreWebView2_4>()?.add_DownloadStarting(&download, &mut token)?;
        webview.add_WebMessageReceived(&message, &mut token)
    }
}

/// Die geöffnete Seite; mit dem Wert verschwindet sie.
pub struct Page(Rc<Shared>);

impl Page {
    pub fn open(
        layer: Rc<Layer>,
        window: isize,
        place: Place,
        url: &str,
        channel: Channel,
        settings: &Settings,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, String> {
        if !is_web(url) {
            return Err(format!("HbbTV: {url}"));
        }
        let failed = |e: windows::core::Error| format!("HbbTV: {e}");
        // SAFETY: Aufrufe auf dem Thread, dem die Ebene gehört.
        let visual = unsafe {
            let visual = layer.device.CreateVisual().map_err(failed)?;
            layer.root.AddVisual(&visual, true, None).map_err(failed)?;
            visual
        };
        let shared = Rc::new(Shared {
            layer,
            visual,
            view: RefCell::new(None),
            closed: Cell::new(false),
            place: Cell::new(place),
            muted: Cell::new(false),
            covered: Cell::new(false),
            menu: Cell::new(false),
        });
        let page = Self(shared.clone());
        let setup = Setup {
            window,
            url: url.to_owned(),
            script: script(channel),
            extra: extra(&settings.script),
            arguments: arguments(&settings.secure),
            proxy,
        };
        start(shared, setup).map_err(failed)?;
        Ok(page)
    }

    pub fn layout(&self, place: Place) {
        if self.0.place.replace(place) == place {
            return;
        }
        if let Err(e) = self.0.arrange() {
            eprintln!("hbbtv: {e}");
        }
    }

    /// Nimmt die Seite aus dem Fenster, solange darunter etwas vom Player zu sehen sein muss.
    /// Sie läuft dabei weiter.
    pub fn cover(&self, covered: bool) {
        if self.0.covered.replace(covered) == covered {
            return;
        }
        let (layer, visual) = (&self.0.layer, &self.0.visual);
        // SAFETY: Aufrufe auf dem Thread, dem die Ebene gehört.
        let moved = unsafe {
            if covered { layer.root.RemoveVisual(visual) } else { layer.root.AddVisual(visual, true, None) }
                .and_then(|()| layer.device.Commit())
        };
        if let Err(e) = moved {
            eprintln!("hbbtv: {e}");
        }
    }

    /// Die Seite soll ihr Menü zeigen, sobald sie geladen ist. Ohne das wartet sie wie am
    /// Fernseher auf die rote Taste. Gleich nach `open` aufrufen.
    pub fn show_menu(&self) {
        self.0.menu.set(true);
    }

    /// Stumm wie der Player. Die Seite hat ihren eigenen Ton, an VLC vorbei.
    pub fn mute(&self, muted: bool) {
        self.0.muted.set(muted);
        if let Err(e) = self.0.silence() {
            eprintln!("hbbtv: {e}");
        }
    }

    fn run(&self, js: &str) {
        let view = self.0.view.borrow();
        let Some(view) = view.as_ref() else { return };
        let _ = execute(&view.webview, js);
    }

    /// Stand des Videos, das der Player für die Seite abspielt. `state` zählt wie bei
    /// HbbTV: 1 läuft, 2 Pause, 3 verbindet, 5 zu Ende, 6 Fehler.
    pub fn media(&self, state: u8, position: i64, length: i64) {
        self.run(&format!("window.__apMedia && window.__apMedia({state}, {position}, {length})"));
    }

    /// Die Seite schickt laufend verkleinerte Bilder von sich, fürs Ambilight.
    pub fn picture(&self, on: bool) {
        let view = self.0.view.borrow();
        let Some(view) = view.as_ref() else { return };
        let (method, params) = if on {
            let size = json!({ "format": "jpeg", "quality": 80, "maxWidth": 640, "maxHeight": 360 });
            ("Page.startScreencast", size)
        } else {
            ("Page.stopScreencast", json!({}))
        };
        if let Err(e) = devtools(&view.webview, method, &params, |_| Ok(())) {
            eprintln!("hbbtv: {e}");
        }
    }

    /// Drückt eine Taste der Fernbedienung.
    pub fn press(&self, code: u32) {
        self.run(&format!("window.__apKey && window.__apKey({code})"));
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.0.closed.set(true);
        // SAFETY: Aufrufe auf dem Thread, dem Ansicht und Ebene gehören.
        unsafe {
            if let Some(view) = self.0.view.borrow_mut().take() {
                let _ = view.composition.SetRootVisualTarget(None::<&IUnknown>);
                let _ = view.controller.Close();
            }
            let _ = self.0.layer.root.RemoveVisual(&self.0.visual);
            let _ = self.0.layer.device.Commit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_identifier_from_the_playlist() {
        assert_eq!(triplet("1.2.3"), [1, 2, 3]);
        for wrong in ["", "1.2", "1.2.3.4", "a.b.c", "1.2.70000", "1); alert(1"] {
            assert_eq!(triplet(wrong), [0; 3], "{wrong}");
        }
        let js = script(Channel { name: "One", triplet: "1.2.3" });
        assert!(js.contains("= [1, 2, 3];") && js.contains("name: \"One\""));
    }

    #[test]
    fn only_plain_origins_are_marked_secure() {
        let list = |a: &[&str]| arguments(&a.iter().map(|a| a.to_string()).collect());
        let always = "--autoplay-policy=no-user-gesture-required \
                      --disable-features=HttpsUpgrades,HttpsFirstBalancedModeAutoEnable";
        assert_eq!(
            list(&["http://Box.lan:5190/app/?a=1", "http://10.0.0.2"]),
            format!("{always} --unsafely-treat-insecure-origin-as-secure=http://10.0.0.2,http://box.lan:5190")
        );
        for wrong in ["", "box:5190", "https://a.de", "http://", "http://a.de --no-sandbox"] {
            assert_eq!(list(&[wrong]), always, "{wrong}");
        }
    }

    #[test]
    fn only_television_pages_count() {
        assert!(for_tv("application/vnd.hbbtv.xhtml+xml; charset=UTF-8", ""));
        assert!(for_tv("text/html", "<object type=\"application/oipfApplicationManager\">"));
        assert!(!for_tv("text/html", "<html><body>Homepage</body></html>"));
        assert!(!for_tv("application/xml", "<Error>AccessDenied</Error>"));
    }

    #[test]
    fn a_redirecting_start_page_is_followed() {
        let page = "<head><META HTTP-EQUIV=\"Refresh\" content=\"0; URL=/App/index.html\">";
        assert_eq!(refresh(page), Some("/App/index.html"));
        assert_eq!(refresh("<meta http-equiv='refresh' content='1;url=b.html'/>"), Some("b.html"));
        assert_eq!(refresh("<meta http-equiv=\"refresh\" content=\"30\">"), None);
        assert_eq!(refresh("<meta charset=\"utf-8\"><a href=\"?url=x\">"), None);
    }

    #[test]
    fn television_pages_are_shown_instead_of_saved() {
        let answer = |kind: &str| {
            json!({ "responseHeaders": [
                { "name": "Content-Type", "value": kind },
                { "name": "Content-Encoding", "value": "gzip" },
                { "name": "Set-Cookie", "value": "a=1" },
            ]})
        };
        let headers = retyped(&answer("application/vnd.hbbtv.xhtml+xml; charset=UTF-8")).unwrap();
        assert_eq!(headers.len(), 2);
        assert_eq!(headers[0]["value"], "application/xhtml+xml; charset=utf-8");
        assert_eq!(headers[1]["value"], "a=1");
        assert!(retyped(&answer("application/ce-html+xml")).is_some());
        assert!(retyped(&answer("text/html")).is_none());
        assert!(retyped(&json!({ "responseErrorReason": "Failed" })).is_none());
    }

    #[test]
    fn the_page_can_only_ask_for_what_is_known() {
        let play = r#"{"do":"play","url":"https://a.de/x.mp4"}"#;
        assert_eq!(request(play), Some(Request::Play("https://a.de/x.mp4".into())));
        assert_eq!(request(r#"{"do":"seek","ms":1500.7}"#), Some(Request::Seek(1500)));
        assert_eq!(request(r#"{"do":"close"}"#), Some(Request::Close));
        assert_eq!(request(r#"{"do":"keys","mask":63}"#), Some(Request::Keys(63)));
        assert_eq!(request(r#"{"do":"keys","mask":-1}"#), None);
        assert!(63 & key::group(38) != 0 && 63 & key::group(51) == 0);
        assert_eq!(request(r#"{"do":"quiet","on":true}"#), Some(Request::Quiet(true)));
        assert_eq!(request(r#"{"do":"picture","on":true}"#), Some(Request::Picture(true)));
        assert_eq!(request(r#"{"do":"play","url":"file:///c:/x"}"#), None);
        assert_eq!(request(r#"{"do":"format"}"#), None);
        assert_eq!(request("close"), None);
    }

    #[test]
    fn videos_are_not_loaded_by_the_page() {
        let kind = |v: &str| json!({ "responseHeaders": [{ "name": "content-type", "value": v }] });
        assert!(is_media(&kind("video/mp4")) && is_media(&kind("application/dash+xml")));
        assert!(!is_media(&kind("text/html")));
        assert!(!is_media(&kind("application/vnd.hbbtv.xhtml+xml; charset=UTF-8")));
    }

    #[test]
    fn only_web_addresses_are_opened() {
        assert!(is_web("http://a.de/") && is_web("HTTPS://a.de/"));
        assert!(!is_web("file:///c:/x") && !is_web("javascript:alert(1)") && !is_web(""));
    }

    #[test]
    fn the_page_stays_sixteen_to_nine() {
        assert_eq!(field(1280, 720), (0, 0, 1280, 720));
        assert_eq!(field(1280, 800), (0, 40, 1280, 720));
        assert_eq!(field(2000, 720), (360, 0, 1280, 720));
    }

    #[test]
    fn channel_names_cannot_leave_the_string() {
        assert_eq!(quoted("a\"b\\c<\n"), "\"a\\\"b\\\\c\\u003c\\u000a\"");
    }
}
