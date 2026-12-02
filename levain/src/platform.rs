//! Platform calls from the app (clipboard, window, menu and app calls), run on the UI thread. GPUI does the
//! clipboard and appearance; Tauri, which is the platform under GPUI here,
//! does windows, menus and opening URLs.

use serde::Deserialize;
use serde_json::{Value, json};
use tauri::Manager;
use tauri_plugin_gpui::gpui::{self, ClipboardItem, WindowAppearance};

use crate::bridge;

/// `{"call": name, "ref": n, "args": {...}}`; the reply carries `ref`.
#[derive(Deserialize, Debug)]
pub struct Request {
    pub call: String,
    #[serde(rename = "ref")]
    pub reference: u64,
    #[serde(default)]
    pub args: Value,
}

#[derive(Deserialize, Debug, Default)]
struct WindowArgs {
    window: u32,
    title: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    /// Turns a setting on or off (`window.set_fullscreen` and the like).
    on: Option<bool>,
}

#[derive(Deserialize, Debug, PartialEq)]
pub struct MenuSpec {
    pub title: String,
    pub items: Vec<ItemSpec>,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(untagged)]
pub enum ItemSpec {
    Separator {
        separator: bool,
    },
    Item {
        id: String,
        label: String,
        #[serde(default)]
        keys: Option<String>,
    },
}

/// What `cli.matches` says when the app declared no `cli`.
const NO_CLI: &str = "the app declares no cli";

/// Runs `json` and sends the app the reply: `result`, or `error` and a nil
/// result. `app.exit` exits the process once its reply is sent.
pub fn handle<R: tauri::Runtime>(
    json: &[u8],
    app: &tauri::AppHandle<R>,
    open: OpenWindow,
    cx: &mut gpui::App,
) {
    handle_with(json, app, open, &|code| app.exit(code), cx)
}

/// [`handle`], with `exit` as what ends the process.
fn handle_with<R: tauri::Runtime>(
    json: &[u8],
    app: &tauri::AppHandle<R>,
    open: OpenWindow,
    exit: &dyn Fn(i32),
    cx: &mut gpui::App,
) {
    let request = match parse(json) {
        Ok(request) => request,
        Err((error, reference)) => {
            crate::log_line(&format!("levain: invalid platform call: {error}"));
            // Answer it if it has a ref, so its caller doesn't wait.
            if let Some(reference) = reference {
                bridge::emit(&crate::events::reply_error(
                    reference.into(),
                    format!("invalid platform call: {error}"),
                ));
            }
            return;
        }
    };
    if crate::dialogs::handles(&request.call) {
        return crate::dialogs::handle(request, app);
    }
    if crate::device::handles(&request.call) {
        return crate::device::handle(request, app);
    }
    if crate::extras::handles(&request.call) {
        return crate::extras::handle(request, app);
    }
    let outcome = run(&request, app, open, cx);
    let exiting = (request.call == "app.exit" && outcome.is_ok())
        .then(|| exit_code(&request.args).unwrap_or(0));
    let restarting = request.call == "app.restart";
    bridge::emit(&reply_for(&request, outcome));
    if restarting {
        app.restart();
    }
    if let Some(code) = exiting {
        // Nothing the app printed may be lost with the process.
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        exit(code);
    }
}

/// The `code` of `app.exit`'s arguments: 0 when there is none.
fn exit_code(args: &Value) -> Result<i32, String> {
    #[derive(Deserialize)]
    struct ExitArgs {
        code: Option<i32>,
    }
    if args.is_null() {
        return Ok(0);
    }
    serde_json::from_value::<ExitArgs>(args.clone())
        .map(|args| args.code.unwrap_or(0))
        .map_err(|e| e.to_string())
}

/// The arguments this process was started with, parsed against the app's
/// `cli` into the plugin's matches, as JSON.
#[cfg(desktop)]
fn cli_matches<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<Value, String> {
    // Registered only when the app declared a `cli`.
    let cli = app.try_state::<tauri_plugin_cli::Cli<R>>().ok_or(NO_CLI)?;
    let matches = cli
        .matches_from(process_args())
        .map_err(|e| e.to_string())?;
    serde_json::to_value(matches).map_err(|e| e.to_string())
}

/// Phones have no command line.
#[cfg(mobile)]
fn cli_matches<R: tauri::Runtime>(_: &tauri::AppHandle<R>) -> Result<Value, String> {
    Err(NO_CLI.into())
}

#[cfg(all(desktop, not(test)))]
fn process_args() -> Vec<String> {
    std::env::args().collect()
}

#[cfg(all(desktop, test))]
thread_local! {
    /// The arguments tests parse instead of the test binary's own.
    static TEST_ARGS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(all(desktop, test))]
fn process_args() -> Vec<String> {
    TEST_ARGS.with(|args| args.borrow().clone())
}

/// The request in `json`; or why it isn't one, and its `ref` if it has one.
fn parse(json: &[u8]) -> Result<Request, (serde_json::Error, Option<u64>)> {
    serde_json::from_slice(json).map_err(|error| {
        let reference = serde_json::from_slice::<Value>(json)
            .ok()
            .and_then(|call| call["ref"].as_u64());
        (error, reference)
    })
}

/// The reply event for how `request` went.
pub(crate) fn reply_for(request: &Request, outcome: Result<Value, String>) -> Value {
    match outcome {
        Ok(result) => crate::events::reply(request.reference.into(), result),
        Err(error) => crate::events::reply_error(
            request.reference.into(),
            format!("{}: {error}", request.call),
        ),
    }
}

/// Opens window `id` with a title and a size, showing the app's first frame.
pub type OpenWindow<'a> =
    &'a dyn Fn(u32, &str, (f64, f64)) -> Result<(), Box<dyn std::error::Error>>;

fn run<R: tauri::Runtime>(
    request: &Request,
    app: &tauri::AppHandle<R>,
    open: OpenWindow,
    cx: &mut gpui::App,
) -> Result<Value, String> {
    let args = || -> Result<WindowArgs, String> {
        serde_json::from_value(request.args.clone()).map_err(|e| e.to_string())
    };
    let text = |key: &str| {
        request.args[key]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("no `{key}`"))
    };
    match request.call.as_str() {
        "clipboard.read" => Ok(json!(cx.read_from_clipboard().and_then(|item| item.text()))),
        "clipboard.write" => {
            cx.write_to_clipboard(ClipboardItem::new_string(text("text")?));
            Ok(Value::Null)
        }
        "app.appearance" => Ok(json!(appearance(crate::portal::appearance(cx)))),
        "app.open_url" => {
            use tauri_plugin_opener::OpenerExt;
            app.opener()
                .open_url(text("url")?, None::<&str>)
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "menu.set" => {
            let menus: Vec<MenuSpec> =
                serde_json::from_value(request.args["menus"].clone()).map_err(|e| e.to_string())?;
            #[cfg(desktop)]
            set_menus(app, &menus).map_err(|e| e.to_string())?;
            // Phones have no menu bar.
            #[cfg(mobile)]
            let _ = menus;
            Ok(Value::Null)
        }
        "cli.matches" => cli_matches(app),
        "app.exit" => exit_code(&request.args).map(|_| Value::Null),
        "app.restart" => {
            // After the reply is sent, as `app.exit` does.
            Ok(Value::Null)
        }
        "window.open" => {
            let args = args()?;
            let title = args.title.unwrap_or_default();
            let size = (args.width.unwrap_or(800.), args.height.unwrap_or(600.));
            open(args.window, &title, size).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "window.close" => {
            let id = args()?.window;
            crate::lifecycle::prevent_close(id, false);
            if let Some(window) = window(app, id) {
                window.close().map_err(|e| e.to_string())?;
            }
            Ok(Value::Null)
        }
        "window.set_title" => {
            let args = args()?;
            let window = window(app, args.window).ok_or("no such window")?;
            window
                .set_title(&args.title.unwrap_or_default())
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "window.set_bounds" => {
            let args = args()?;
            let window = window(app, args.window).ok_or("no such window")?;
            let info = info(&window).map_err(|e| e.to_string())?;
            let at = |key: &str, given: Option<f64>| given.or(info[key].as_f64()).unwrap_or(0.);
            if args.width.is_some() || args.height.is_some() {
                let size =
                    tauri::LogicalSize::new(at("width", args.width), at("height", args.height));
                window.set_size(size).map_err(|e| e.to_string())?;
            }
            if args.x.is_some() || args.y.is_some() {
                let position = tauri::LogicalPosition::new(at("x", args.x), at("y", args.y));
                window.set_position(position).map_err(|e| e.to_string())?;
            }
            Ok(Value::Null)
        }
        "window.info" => match window(app, args()?.window) {
            Some(window) => info(&window).map_err(|e| e.to_string()),
            None => Ok(Value::Null),
        },
        "window.minimize" => desktop_window!(app, args()?, |w, _a| w.minimize()),
        "window.maximize" => desktop_window!(app, args()?, |w, _a| w.maximize()),
        "window.unmaximize" => desktop_window!(app, args()?, |w, _a| w.unmaximize()),
        "window.focus" => act(app, args()?, |w, _| w.set_focus()),
        "window.set_fullscreen" => {
            desktop_window!(app, args()?, |w, a| w.set_fullscreen(a.on.unwrap_or(true)))
        }
        "window.set_always_on_top" => {
            desktop_window!(app, args()?, |w, a| w
                .set_always_on_top(a.on.unwrap_or(true)))
        }
        "window.set_min_size" => act(app, args()?, |w, a| match (a.width, a.height) {
            (None, None) => w.set_min_size(None::<tauri::LogicalSize<f64>>),
            (width, height) => w.set_min_size(Some(tauri::LogicalSize::new(
                width.unwrap_or(0.),
                height.unwrap_or(0.),
            ))),
        }),
        "window.prevent_close" => {
            let args = args()?;
            crate::lifecycle::prevent_close(args.window, args.on.unwrap_or(true));
            Ok(Value::Null)
        }
        "app.paths" => Ok(paths(app)),
        "notification.send" => crate::services::notify(app, &request.args),
        "notification.permission" => crate::services::notification_permission(app, false),
        "notification.request_permission" => crate::services::notification_permission(app, true),
        "menu.popup" => crate::services::popup(app, &request.args),
        "tray.set" => crate::services::tray(app, &request.args),
        "tray.remove" => crate::services::tray_remove(app),
        "shortcut.register" => crate::services::shortcut(app, &request.args, true),
        "shortcut.unregister" => crate::services::shortcut(app, &request.args, false),
        "app.info" => Ok(app_info(app)),
        other => Err(format!("no platform call `{other}`")),
    }
}

/// [`act`] on desktop; on phones, whose windows are their screens, an error.
macro_rules! desktop_window {
    ($app:expr, $args:expr, |$w:ident, $a:ident| $body:expr) => {{
        #[cfg(desktop)]
        let outcome = act($app, $args, |$w, $a| $body);
        #[cfg(mobile)]
        let outcome = {
            let _ = ($app, $args);
            Err::<Value, String>("not available on phones".into())
        };
        outcome
    }};
}
use desktop_window;

/// Runs `f` on the window `args` names: an error if there is none.
fn act<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    args: WindowArgs,
    f: impl FnOnce(&tauri::Window<R>, &WindowArgs) -> tauri::Result<()>,
) -> Result<Value, String> {
    let window = window(app, args.window).ok_or("no such window")?;
    f(&window, &args).map_err(|e| e.to_string())?;
    Ok(Value::Null)
}

/// Where the app keeps its files, and the user's folders: each a path, or
/// `null` where the platform has none.
fn paths<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Value {
    let resolver = app.path();
    let path = |dir: tauri::Result<std::path::PathBuf>| {
        dir.ok()
            .map_or(Value::Null, |p| Value::from(p.to_string_lossy()))
    };
    json!({
        "data": path(resolver.app_data_dir()),
        "local_data": path(resolver.app_local_data_dir()),
        "config": path(resolver.app_config_dir()),
        "cache": path(resolver.app_cache_dir()),
        "log": path(resolver.app_log_dir()),
        "home": path(resolver.home_dir()),
        "documents": path(resolver.document_dir()),
        "downloads": path(resolver.download_dir()),
        "pictures": path(resolver.picture_dir()),
        "temp": path(resolver.temp_dir()),
        "resources": path(resolver.resource_dir()),
    })
}

/// The platform and the app: `os` (`linux`, `macos`, `windows`, `android`,
/// `ios`), `arch`, `family`, the user's `locale` (BCP 47, or `null`), and
/// the app's `name`, `version` and `identifier`.
fn app_info<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Value {
    let package = app.package_info();
    json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "family": std::env::consts::FAMILY,
        "locale": sys_locale::get_locale(),
        "name": package.name,
        "version": package.version.to_string(),
        "identifier": app.config().identifier,
    })
}

pub fn appearance(appearance: WindowAppearance) -> &'static str {
    match appearance {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => "dark",
        WindowAppearance::Light | WindowAppearance::VibrantLight => "light",
    }
}

fn window<R: tauri::Runtime>(app: &tauri::AppHandle<R>, id: u32) -> Option<tauri::Window<R>> {
    app.get_window(&crate::windows::label(id))
}

/// Its title and bounds, in logical pixels.
fn info<R: tauri::Runtime>(window: &tauri::Window<R>) -> tauri::Result<Value> {
    let scale = window.scale_factor()?;
    let size = window.inner_size()?.to_logical::<f64>(scale);
    let position = window.outer_position()?.to_logical::<f64>(scale);
    Ok(json!({
        "title": window.title()?,
        "x": position.x,
        "y": position.y,
        "width": size.width,
        "height": size.height,
    }))
}

#[cfg(desktop)]
fn set_menus<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    menus: &[MenuSpec],
) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let mut bar = MenuBuilder::new(app);
    for menu in menus {
        let mut submenu = SubmenuBuilder::new(app, &menu.title);
        for item in &menu.items {
            submenu = match item {
                ItemSpec::Separator { .. } => submenu.separator(),
                ItemSpec::Item { id, label, keys } => {
                    let mut item = MenuItemBuilder::with_id(id.as_str(), label);
                    if let Some(keys) = keys {
                        item = item.accelerator(accelerator(keys));
                    }
                    submenu.item(&item.build(app)?)
                }
            };
        }
        bar = bar.item(&submenu.build()?);
    }
    app.set_menu(bar.build()?)?;
    Ok(())
}

/// Sends each menu click to window 0's view, as an event named by the
/// item's id.
#[cfg(desktop)]
pub fn on_menu_event(event: tauri::menu::MenuEvent) {
    bridge::emit(&crate::events::menu(&event.id().0));
}

/// A keystroke in GPUI's syntax (`secondary-shift-p`) as a Tauri
/// accelerator (`CmdOrCtrl+Shift+P`).
#[cfg_attr(mobile, allow(dead_code))]
pub fn accelerator(keys: &str) -> String {
    let parts: Vec<&str> = match keys.strip_suffix("--") {
        // `ctrl--` is Ctrl and the minus key.
        Some(rest) => rest.split('-').chain(["-"]).collect(),
        None => keys.split('-').collect(),
    };
    parts
        .into_iter()
        .map(|part| match part {
            "secondary" => "CmdOrCtrl".to_owned(),
            "cmd" | "platform" => "Cmd".to_owned(),
            "ctrl" => "Ctrl".to_owned(),
            "alt" => "Alt".to_owned(),
            "shift" => "Shift".to_owned(),
            "fn" => "Fn".to_owned(),
            key => {
                let mut chars = key.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_requests() {
        let request: Request = serde_json::from_str(
            r#"{"call": "window.set_title", "ref": 7, "args": {"window": 2, "title": "Jobs"}}"#,
        )
        .unwrap();
        assert_eq!(
            (request.call.as_str(), request.reference),
            ("window.set_title", 7)
        );
        let args: WindowArgs = serde_json::from_value(request.args).unwrap();
        assert_eq!((args.window, args.title.as_deref()), (2, Some("Jobs")));
    }

    #[test]
    fn reads_menus() {
        let menus: Vec<MenuSpec> = serde_json::from_str(
            r#"[{"title": "File", "items": [
                {"id": "new", "label": "New", "keys": "secondary-n"},
                {"separator": true},
                {"id": "quit", "label": "Quit"}]}]"#,
        )
        .unwrap();
        assert_eq!(menus[0].items.len(), 3);
        assert_eq!(menus[0].items[1], ItemSpec::Separator { separator: true });
        assert!(matches!(
            &menus[0].items[2],
            ItemSpec::Item { keys: None, .. }
        ));
    }

    #[test]
    fn writes_keystrokes_as_accelerators() {
        assert_eq!(accelerator("secondary-n"), "CmdOrCtrl+N");
        assert_eq!(accelerator("ctrl-shift-p"), "Ctrl+Shift+P");
        assert_eq!(accelerator("cmd-,"), "Cmd+,");
        assert_eq!(accelerator("alt-f4"), "Alt+F4");
        assert_eq!(accelerator("ctrl--"), "Ctrl+-");
    }

    #[test]
    fn names_appearances() {
        assert_eq!(appearance(WindowAppearance::VibrantDark), "dark");
        assert_eq!(appearance(WindowAppearance::Light), "light");
    }

    #[test]
    fn names_every_appearance() {
        assert_eq!(appearance(WindowAppearance::Dark), "dark");
        assert_eq!(appearance(WindowAppearance::VibrantLight), "light");
    }

    #[test]
    fn requests_default_to_no_args() {
        let request = parse(br#"{"call": "clipboard.read", "ref": 1}"#).unwrap();
        assert_eq!(request.args, Value::Null);
        // `ref` is required, and a string is not one.
        assert!(parse(br#"{"call": "clipboard.read"}"#).is_err());
        assert!(parse(br#"{"call": "x", "ref": "1"}"#).is_err());
    }

    #[test]
    fn invalid_calls_keep_their_ref_to_be_answered() {
        // Valid JSON that isn't a request: no `call`.
        let (error, reference) = parse(br#"{"ref": 12, "args": {}}"#).unwrap_err();
        assert_eq!(reference, Some(12));
        assert!(error.to_string().contains("call"), "{error}");
        // Not JSON at all: nothing to answer.
        assert_eq!(parse(b"not json").unwrap_err().1, None);
        // A ref that isn't a number can't be answered either.
        assert_eq!(parse(br#"{"ref": "x"}"#).unwrap_err().1, None);
    }

    #[test]
    fn replies_carry_the_ref_and_the_result_or_error() {
        let request =
            parse(br#"{"call": "window.info", "ref": 5, "args": {"window": 1}}"#).unwrap();
        assert_eq!(
            reply_for(&request, Ok(json!({"title": "T"}))),
            json!({"type": "reply", "ref": 5, "result": {"title": "T"}})
        );
        assert_eq!(
            reply_for(&request, Err("no such window".into())),
            json!({
                "type": "reply",
                "ref": 5,
                "result": null,
                "error": "window.info: no such window",
            })
        );
    }

    #[test]
    fn menu_items_need_an_id_and_a_label() {
        assert!(
            serde_json::from_str::<MenuSpec>(r#"{"title": "File", "items": [{"id": "new"}]}"#)
                .is_err()
        );
        let menu: MenuSpec = serde_json::from_str(
            r#"{"title": "File", "items": [{"id": "new", "label": "New", "keys": null}]}"#,
        )
        .unwrap();
        assert_eq!(
            menu.items,
            [ItemSpec::Item {
                id: "new".into(),
                label: "New".into(),
                keys: None
            }]
        );
    }

    #[test]
    fn window_args_need_only_a_window() {
        let args: WindowArgs =
            serde_json::from_value(json!({"window": 1, "width": 640.5})).unwrap();
        assert_eq!(
            (args.window, args.width, args.height),
            (1, Some(640.5), None)
        );
        assert!(serde_json::from_value::<WindowArgs>(json!({"title": "x"})).is_err());
    }

    #[test]
    fn accelerators_keep_unknown_parts_and_capitalise_keys() {
        assert_eq!(accelerator("platform-q"), "Cmd+Q");
        assert_eq!(accelerator("fn-f1"), "Fn+F1");
        assert_eq!(accelerator("escape"), "Escape");
        assert_eq!(accelerator("secondary-shift--"), "CmdOrCtrl+Shift+-");
    }
}

/// `handle` against Tauri's mock runtime and GPUI's test platform: the
/// requests the app sends, and the replies it gets.
#[cfg(test)]
mod call_tests {
    use super::*;
    use crate::bridge::testing::{Harness, harness};
    use std::cell::RefCell;

    type Opened = RefCell<Vec<(u32, String, (f64, f64))>>;

    /// Sends `request` and returns the one reply event.
    fn call(
        h: &Harness,
        app: &tauri::App<tauri::test::MockRuntime>,
        cx: &mut gpui_kit::TestAppContext,
        opened: &Opened,
        request: Value,
    ) -> Value {
        let open = |id: u32, title: &str, size| {
            opened.borrow_mut().push((id, title.to_owned(), size));
            // The window of a mock app, without GPUI in it.
            crate::windows::build(app.handle(), id, title, size)
                .map(drop)
                .map_err(Into::into)
        };
        let json = serde_json::to_vec(&request).unwrap();
        cx.update(|cx| handle(&json, app.handle(), &open, cx));
        let mut events = h.events();
        assert_eq!(events.len(), 1, "{events:?}");
        events.remove(0)
    }

    fn setup() -> (Harness, tauri::App<tauri::test::MockRuntime>, Opened) {
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_opener::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("a mock app");
        (harness(), app, Opened::default())
    }

    #[gpui_kit::test]
    fn the_clipboard_holds_what_was_written(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        let reply = |cx: &mut _, request| call(&h, &app, cx, &opened, request);
        assert_eq!(
            reply(cx, json!({"call": "clipboard.read", "ref": 1})),
            json!({"type": "reply", "ref": 1, "result": null})
        );
        assert_eq!(
            reply(
                cx,
                json!({"call": "clipboard.write", "ref": 2, "args": {"text": "hello"}})
            ),
            json!({"type": "reply", "ref": 2, "result": null})
        );
        assert_eq!(
            reply(cx, json!({"call": "clipboard.read", "ref": 3})),
            json!({"type": "reply", "ref": 3, "result": "hello"})
        );
        assert_eq!(
            reply(cx, json!({"call": "clipboard.write", "ref": 4, "args": {}})),
            json!({"type": "reply", "ref": 4, "result": null,
                   "error": "clipboard.write: no `text`"})
        );
    }

    #[gpui_kit::test]
    fn the_appearance_is_light_or_dark(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        assert_eq!(
            call(
                &h,
                &app,
                cx,
                &opened,
                json!({"call": "app.appearance", "ref": 9})
            ),
            json!({"type": "reply", "ref": 9, "result": "light"})
        );
    }

    #[gpui_kit::test]
    fn calls_that_are_not_valid_are_answered_when_they_can_be(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        assert_eq!(
            call(&h, &app, cx, &opened, json!({"call": "no.such", "ref": 5})),
            json!({"type": "reply", "ref": 5, "result": null,
                   "error": "no.such: no platform call `no.such`"})
        );
        // No `call`: answered, with its ref.
        let reply = call(&h, &app, cx, &opened, json!({"ref": 6}));
        assert_eq!(reply["ref"], 6);
        assert!(
            reply["error"]
                .as_str()
                .unwrap()
                .starts_with("invalid platform call")
        );
        // Not even a request: nothing to answer.
        cx.update(|cx| handle(b"junk", app.handle(), &|_, _, _| Ok(()), cx));
        assert!(h.events().is_empty());
        // Opening a URL needs one.
        assert_eq!(
            call(
                &h,
                &app,
                cx,
                &opened,
                json!({"call": "app.open_url", "ref": 7, "args": {}})
            )["error"],
            "app.open_url: no `url`"
        );
    }

    #[gpui_kit::test]
    fn windows_open_with_the_apps_title_and_size(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        let open = json!({"call": "window.open", "ref": 1,
            "args": {"window": 2, "title": "Jobs", "width": 320.0, "height": 240.0}});
        assert_eq!(
            call(&h, &app, cx, &opened, open),
            json!({"type": "reply", "ref": 1, "result": null})
        );
        // Unsized, it is 800x600.
        call(
            &h,
            &app,
            cx,
            &opened,
            json!({"call": "window.open", "ref": 2, "args": {"window": 3}}),
        );
        assert_eq!(
            *opened.borrow(),
            [
                (2, "Jobs".to_owned(), (320., 240.)),
                (3, String::new(), (800., 600.))
            ]
        );
        assert!(app.get_window("window-2").is_some());
        let bad = call(
            &h,
            &app,
            cx,
            &opened,
            json!({"call": "window.open", "ref": 3, "args": {"title": 1}}),
        );
        assert!(bad["error"].as_str().unwrap().starts_with("window.open: "));
    }

    #[gpui_kit::test]
    fn windows_are_minimized_maximized_and_kept_open_by_the_app(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        crate::windows::build(app.handle(), 6, "Six", (300., 200.)).unwrap();
        let mut n = 0;
        let mut reply = |cx: &mut _, name: &str, args: Value| {
            n += 1;
            call(
                &h,
                &app,
                cx,
                &opened,
                json!({"call": name, "ref": n, "args": args}),
            )
        };
        for name in [
            "window.minimize",
            "window.maximize",
            "window.unmaximize",
            "window.focus",
            "window.set_fullscreen",
            "window.set_always_on_top",
            "window.set_min_size",
        ] {
            let answer = reply(cx, name, json!({"window": 6, "on": true, "width": 100}));
            assert_eq!(answer["result"], Value::Null, "{name}");
            assert_eq!(answer.get("error"), None, "{name}: {answer}");
            let missing = reply(cx, name, json!({"window": 99}));
            assert_eq!(missing["error"], format!("{name}: no such window"));
        }
        reply(cx, "window.prevent_close", json!({"window": 6}));
        assert!(crate::lifecycle::is_prevented(6));
        // The app closing it itself is not stopped.
        reply(cx, "window.close", json!({"window": 6}));
        assert!(!crate::lifecycle::is_prevented(6));
    }

    #[gpui_kit::test]
    fn the_app_learns_its_paths_and_platform(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        let paths = call(
            &h,
            &app,
            cx,
            &opened,
            json!({"call": "app.paths", "ref": 1}),
        );
        for key in [
            "data",
            "config",
            "cache",
            "home",
            "temp",
            "documents",
            "resources",
        ] {
            assert!(paths["result"].get(key).is_some(), "{key}: {paths}");
        }
        assert!(paths["result"]["temp"].is_string());
        let info =
            call(&h, &app, cx, &opened, json!({"call": "app.info", "ref": 2}))["result"].clone();
        assert_eq!(info["os"], std::env::consts::OS);
        assert_eq!(info["arch"], std::env::consts::ARCH);
        assert!(
            info["name"].is_string() && info["version"].is_string(),
            "{info}"
        );
    }

    #[gpui_kit::test]
    fn windows_are_closed_titled_resized_and_described(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        crate::windows::build(app.handle(), 1, "First", (300., 200.)).unwrap();
        let mut n = 0;
        let mut reply = |cx: &mut _, call_name: &str, args: Value| {
            n += 1;
            call(
                &h,
                &app,
                cx,
                &opened,
                json!({"call": call_name, "ref": n, "args": args}),
            )
        };
        // The mock runtime keeps no title or bounds: its window is a fixed one.
        let info = reply(cx, "window.info", json!({"window": 1}));
        let mut keys: Vec<_> = info["result"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        assert_eq!(keys, ["height", "title", "width", "x", "y"]);
        // Not there: no info, and no title to set.
        assert_eq!(
            reply(cx, "window.info", json!({"window": 9}))["result"],
            Value::Null
        );
        assert_eq!(
            reply(cx, "window.set_title", json!({"window": 9, "title": "x"}))["error"],
            "window.set_title: no such window"
        );
        assert_eq!(
            reply(cx, "window.set_bounds", json!({"window": 9, "width": 5}))["error"],
            "window.set_bounds: no such window"
        );
        let titled = reply(
            cx,
            "window.set_title",
            json!({"window": 1, "title": "Second"}),
        );
        assert_eq!(titled["result"], Value::Null);
        let sized = reply(
            cx,
            "window.set_bounds",
            json!({"window": 1, "width": 500.0, "height": 400.0, "x": 10.0, "y": 20.0}),
        );
        assert_eq!(sized["result"], Value::Null, "{sized}");
        // Closing one that isn't there is not an error.
        assert_eq!(
            reply(cx, "window.close", json!({"window": 9}))["result"],
            Value::Null
        );
        let closed = reply(cx, "window.close", json!({"window": 1}));
        assert_eq!(closed["result"], Value::Null, "{closed}");
    }

    fn sum_cli() -> Value {
        json!({"description": "Sums", "subcommands": {"sum": {
            "args": [{"name": "a", "index": 1, "takesValue": true, "required": true},
                     {"name": "b", "index": 2, "takesValue": true, "required": true},
                     {"name": "json"}]}}})
    }

    #[cfg(desktop)]
    #[gpui_kit::test]
    fn cli_matches_is_what_the_plugin_parsed(cx: &mut gpui_kit::TestAppContext) {
        let h = harness();
        let app = fixture::cli_app(Some(sum_cli()));
        let opened = Opened::default();
        let ask = |cx: &mut _, argv: &[&str], n: u64| {
            fixture::set_args(argv.iter().map(|a| a.to_string()));
            call(
                &h,
                &app,
                cx,
                &opened,
                json!({"call": "cli.matches", "ref": n}),
            )
        };
        let reply = ask(cx, &["app", "sum", "2", "3", "--json"], 1);
        assert_eq!(reply["ref"], 1);
        let sub = &reply["result"]["subcommand"];
        assert_eq!(sub["name"], "sum");
        assert_eq!(
            sub["matches"]["args"]["a"],
            json!({"value": "2", "occurrences": 1})
        );
        assert_eq!(
            sub["matches"]["args"]["json"],
            json!({"value": true, "occurrences": 1})
        );
        // Without a subcommand: none.
        let reply = ask(cx, &["app"], 2);
        assert_eq!(reply["result"]["subcommand"], Value::Null);
        // A parse error is the call's error.
        let reply = ask(cx, &["app", "sum", "2"], 3);
        assert_eq!(reply["result"], Value::Null);
        assert!(
            reply["error"]
                .as_str()
                .unwrap()
                .starts_with("cli.matches: failed to parse arguments: "),
            "{reply}"
        );
        // `--help` is a match, carrying the text.
        let reply = ask(cx, &["app", "--help"], 4);
        assert!(
            reply["result"]["args"]["help"]["value"]
                .as_str()
                .unwrap()
                .contains("Sums")
        );
    }

    #[gpui_kit::test]
    fn cli_matches_without_a_declared_cli_is_an_error(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        assert_eq!(
            call(
                &h,
                &app,
                cx,
                &opened,
                json!({"call": "cli.matches", "ref": 1})
            ),
            json!({"type": "reply", "ref": 1, "result": null,
                   "error": "cli.matches: the app declares no cli"})
        );
    }

    /// Sends `request` to a mock app whose process exit is recorded in
    /// `exits`; returns the reply events and what the log held at exit.
    fn call_exiting(
        cx: &mut gpui_kit::TestAppContext,
        request: Value,
    ) -> (Vec<Value>, Vec<(i32, usize)>) {
        let (h, app, _) = setup();
        let json = serde_json::to_vec(&request).unwrap();
        let exits = RefCell::new(Vec::new());
        cx.update(|cx| {
            // The reply must already be sent when the process exits.
            handle_with(
                &json,
                app.handle(),
                &|_, _, _| Ok(()),
                &|code| exits.borrow_mut().push((code, h.events().len())),
                cx,
            )
        });
        (h.events(), exits.into_inner())
    }

    #[gpui_kit::test]
    fn app_exit_replies_then_exits_with_the_code(cx: &mut gpui_kit::TestAppContext) {
        // The exit sees the reply already sent (and drains it), so the
        // events after it are none.
        let (events, exits) = call_exiting(
            cx,
            json!({"call": "app.exit", "ref": 1, "args": {"code": 3}}),
        );
        assert_eq!(exits, [(3, 1)]);
        assert!(events.is_empty());
    }

    #[gpui_kit::test]
    fn app_exit_defaults_to_code_zero(cx: &mut gpui_kit::TestAppContext) {
        for request in [
            json!({"call": "app.exit", "ref": 1}),
            json!({"call": "app.exit", "ref": 1, "args": {}}),
            json!({"call": "app.exit", "ref": 1, "args": {"code": null}}),
        ] {
            let (_, exits) = call_exiting(cx, request);
            assert_eq!(exits, [(0, 1)]);
        }
    }

    #[gpui_kit::test]
    fn app_exit_with_a_bad_code_replies_an_error_and_stays(cx: &mut gpui_kit::TestAppContext) {
        let (events, exits) = call_exiting(
            cx,
            json!({"call": "app.exit", "ref": 4, "args": {"code": "one"}}),
        );
        assert_eq!(exits, []);
        assert_eq!(
            events,
            [json!({"type": "reply", "ref": 4, "result": null,
                    "error": "app.exit: invalid type: string \"one\", expected i32"})]
        );
    }

    // macOS builds menu items through muda, which refuses to make one off
    // the main thread; a test runs on a worker thread.
    #[cfg(all(desktop, not(target_os = "macos")))]
    #[gpui_kit::test]
    fn the_menu_bar_is_set_from_the_apps_menus(cx: &mut gpui_kit::TestAppContext) {
        let (h, app, opened) = setup();
        let menus = json!([{"title": "File", "items": [
            {"id": "new", "label": "New", "keys": "secondary-n"},
            {"separator": true},
            {"id": "quit", "label": "Quit"}]}]);
        let reply = call(
            &h,
            &app,
            cx,
            &opened,
            json!({"call": "menu.set", "ref": 1, "args": {"menus": menus}}),
        );
        assert_eq!(reply, json!({"type": "reply", "ref": 1, "result": null}));
        let bar = app.menu().expect("a menu bar");
        let items = bar.items().unwrap();
        assert_eq!(items.len(), 1);
        let bad = call(
            &h,
            &app,
            cx,
            &opened,
            json!({"call": "menu.set", "ref": 2, "args": {"menus": [{"title": 1}]}}),
        );
        assert!(bad["error"].as_str().unwrap().starts_with("menu.set: "));
    }
}

/// Builds `reply` events for `fixtures/events.json` through the request
/// parser and [`reply_for`].
#[cfg(test)]
pub(crate) mod fixture {
    // Also the tests of `fixtures/calls.json`, the requests.
    use super::*;

    pub(crate) fn event(name: &str, a: &Value) -> Option<Value> {
        Some(match name {
            // A request that ran: `ok` is its result, `err` its error.
            "reply_for" => {
                let request = Request {
                    call: a["call"].as_str().unwrap().into(),
                    reference: a["ref"].as_u64().unwrap(),
                    args: Value::Null,
                };
                let outcome = match a.get("err") {
                    Some(err) => Err(err.as_str().unwrap().to_owned()),
                    None => Ok(a["ok"].clone()),
                };
                reply_for(&request, outcome)
            }
            // Text that isn't a request, but has a `ref` to answer, as
            // `handle` answers it.
            "reply_invalid" => {
                let (error, reference) = parse(a["request"].as_str().unwrap().as_bytes())
                    .expect_err("an invalid request");
                crate::events::reply_error(
                    reference.expect("a ref").into(),
                    format!("invalid platform call: {error}"),
                )
            }
            // `cli.matches` for the process arguments `argv`, against the
            // app's `cli` (null: it declares none): the plugin's own matches.
            "reply_cli_matches" => {
                let app = cli_app(a.get("cli").filter(|cli| !cli.is_null()).cloned());
                let argv = a["argv"].as_array().unwrap();
                set_args(argv.iter().map(|arg| arg.as_str().unwrap().to_owned()));
                let request = Request {
                    call: "cli.matches".into(),
                    reference: a["ref"].as_u64().unwrap(),
                    args: Value::Null,
                };
                reply_for(&request, cli_matches(app.handle()))
            }
            _ => return None,
        })
    }

    /// A mock app whose `cli` is declared as `run` declares it, if it is.
    pub(crate) fn cli_app(cli: Option<Value>) -> tauri::App<tauri::test::MockRuntime> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        let mut builder = tauri::test::mock_builder();
        if let Some(cli) = cli {
            context.config_mut().plugins.0.insert("cli".into(), cli);
            builder = builder.plugin(tauri_plugin_cli::init());
        }
        builder.build(context).expect("a mock app")
    }

    /// The process arguments `cli.matches` parses, for this test.
    pub(crate) fn set_args(args: impl IntoIterator<Item = String>) {
        TEST_ARGS.with(|a| *a.borrow_mut() = args.into_iter().collect());
    }

    /// What `run` does with `request`'s arguments before it needs a window
    /// or the platform: the error it fails with, if any.
    fn args_error(request: &Request) -> Option<String> {
        let text = |key: &str| {
            request.args[key]
                .as_str()
                .map_or(Some(format!("no `{key}`")), |_| None)
        };
        let window = || {
            serde_json::from_value::<WindowArgs>(request.args.clone())
                .err()
                .map(|e| e.to_string())
        };
        match request.call.as_str() {
            "clipboard.read" | "app.appearance" | "cli.matches" | "app.paths" | "app.info" => None,
            "app.exit" => exit_code(&request.args).err(),
            "clipboard.write" => text("text"),
            "app.open_url" => text("url"),
            "menu.set" => serde_json::from_value::<Vec<MenuSpec>>(request.args["menus"].clone())
                .err()
                .map(|e| e.to_string()),
            "window.open"
            | "window.close"
            | "window.set_title"
            | "window.set_bounds"
            | "window.info"
            | "window.minimize"
            | "window.maximize"
            | "window.unmaximize"
            | "window.focus"
            | "window.set_fullscreen"
            | "window.set_always_on_top"
            | "window.set_min_size"
            | "window.prevent_close" => window(),
            call if crate::dialogs::handles(call) => crate::dialogs::args(request).err(),
            call if crate::device::handles(call) => crate::device::read(request).err(),
            "update.check" | "update.install" | "app.restart" => None,
            "notification.permission" | "notification.request_permission" | "tray.remove" => None,
            "notification.send"
            | "menu.popup"
            | "tray.set"
            | "shortcut.register"
            | "shortcut.unregister" => crate::services::args_error(&request.call, &request.args),
            other => Some(format!("no platform call `{other}`")),
        }
    }

    const CALLS: [&str; 52] = [
        "clipboard.read",
        "clipboard.write",
        "app.appearance",
        "app.open_url",
        "menu.set",
        "window.open",
        "window.close",
        "window.set_title",
        "window.set_bounds",
        "window.info",
        "cli.matches",
        "app.exit",
        "window.minimize",
        "window.maximize",
        "window.unmaximize",
        "window.focus",
        "window.set_fullscreen",
        "window.set_always_on_top",
        "window.set_min_size",
        "window.prevent_close",
        "app.paths",
        "app.info",
        "dialog.message",
        "dialog.confirm",
        "dialog.open",
        "dialog.save",
        "notification.send",
        "notification.permission",
        "notification.request_permission",
        "menu.popup",
        "tray.set",
        "tray.remove",
        "shortcut.register",
        "shortcut.unregister",
        "haptics.vibrate",
        "haptics.impact",
        "haptics.notification",
        "haptics.selection",
        "location.current",
        "location.permission",
        "location.request_permission",
        "share.open",
        "secret.get",
        "secret.set",
        "secret.delete",
        "back.intercept",
        "biometric.status",
        "biometric.authenticate",
        "device.load_plugins",
        "update.check",
        "update.install",
        "app.restart",
    ];

    fn calls_fixture() -> Vec<Value> {
        serde_json::from_str(include_str!("../../fixtures/calls.json")).unwrap()
    }

    #[test]
    fn every_call_fixture_request_parses() {
        let mut seen = std::collections::BTreeSet::new();
        for case in calls_fixture().iter().filter(|c| c.get("reply").is_none()) {
            let json = serde_json::to_vec(&case["json"]).unwrap();
            let request = parse(&json).unwrap_or_else(|(e, _)| panic!("{}: {e}", case["name"]));
            assert_eq!(request.call, case["json"]["call"], "{}", case["name"]);
            assert_eq!(request.reference, case["json"]["ref"], "{}", case["name"]);
            assert_eq!(request.args, case["json"]["args"], "{}", case["name"]);
            // Its arguments are ones the call accepts.
            assert_eq!(args_error(&request), None, "{}", case["name"]);
            seen.insert(request.call);
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), {
            let mut all = CALLS.map(String::from).to_vec();
            all.sort();
            all
        });
    }

    #[test]
    fn the_fixture_names_the_calls_run_handles() {
        // `run`'s match arms, read from the source.
        let source = include_str!("platform.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let handled: std::collections::BTreeSet<&str> = source
            .lines()
            .filter_map(|l| l.trim().strip_prefix('"')?.split_once("\" =>"))
            .map(|(name, _)| name)
            .filter(|n| n.contains('.'))
            // `dialogs.rs` runs these, as they reply later.
            .chain(crate::dialogs::CALLS)
            .chain(crate::device::CALLS)
            .chain(crate::extras::CALLS)
            .collect();
        assert_eq!(handled, CALLS.into_iter().collect());
    }

    #[test]
    fn invalid_call_fixture_requests_get_the_stated_reply() {
        let mut answered = 0;
        for case in calls_fixture().iter().filter(|c| c.get("reply").is_some()) {
            let name = &case["name"];
            let reply = match case["raw"].as_str() {
                // Text that isn't a request: `handle`'s answer, if it has a ref.
                Some(raw) => match parse(raw.as_bytes()) {
                    Ok(_) => panic!("{name}: parses"),
                    Err((error, reference)) => reference.map_or(Value::Null, |reference| {
                        crate::events::reply_error(
                            reference.into(),
                            format!("invalid platform call: {error}"),
                        )
                    }),
                },
                // A request `run` fails on, before it needs a window.
                None => {
                    let json = serde_json::to_vec(&case["json"]).unwrap();
                    let request = parse(&json).unwrap_or_else(|(e, _)| panic!("{name}: {e}"));
                    let error = args_error(&request).unwrap_or_else(|| panic!("{name}: no error"));
                    reply_for(&request, Err(error))
                }
            };
            assert_eq!(reply, case["reply"], "{name}");
            answered += usize::from(!reply.is_null());
        }
        assert!(answered > 0);
    }
}
