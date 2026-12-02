//! Device calls: haptics, the share sheet, secrets, the back button and,
//! with their features, location and biometrics. They run off the UI thread
//! (a phone's plugins answer on it) and reply when done. Secrets work on
//! desktop too (the system keychain); the rest are phone-only.

use serde::Deserialize;
use serde_json::Value;

use crate::bridge;
use crate::platform::Request;

/// The device calls.
pub const CALLS: [&str; 15] = [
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
];

pub fn handles(call: &str) -> bool {
    CALLS.contains(&call)
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Impact {
    Light,
    Medium,
    Heavy,
    Soft,
    Rigid,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Feedback {
    Success,
    Warning,
    Error,
}

/// What a device call is asked to do, read from its arguments.
#[derive(Debug, PartialEq)]
pub enum Device {
    Vibrate(u32),
    Impact(Impact),
    Notification(Feedback),
    Selection,
    Location {
        high_accuracy: bool,
    },
    LocationPermission {
        request: bool,
    },
    Share {
        text: Option<String>,
        url: Option<String>,
        title: Option<String>,
    },
    SecretGet {
        service: Option<String>,
        key: String,
    },
    SecretSet {
        service: Option<String>,
        key: String,
        value: String,
    },
    SecretDelete {
        service: Option<String>,
        key: String,
    },
    InterceptBack(bool),
    BiometricStatus,
    Authenticate {
        reason: String,
        allow_passcode: bool,
    },
    LoadPlugins,
}

/// Reads `request`: an error for arguments it cannot take.
pub fn read(request: &Request) -> Result<Device, String> {
    let field = |key: &str| request.args.get(key).cloned().unwrap_or(Value::Null);
    let parse = |key: &str, default: &str| match field(key) {
        Value::Null => Value::from(default),
        value => value,
    };
    Ok(match request.call.as_str() {
        "haptics.vibrate" => Device::Vibrate(match field("duration") {
            Value::Null => 300,
            value => serde_json::from_value(value).map_err(|e| format!("`duration`: {e}"))?,
        }),
        "haptics.impact" => Device::Impact(
            serde_json::from_value(parse("style", "medium"))
                .map_err(|e| format!("`style`: {e}"))?,
        ),
        "haptics.notification" => Device::Notification(
            serde_json::from_value(parse("kind", "success")).map_err(|e| format!("`kind`: {e}"))?,
        ),
        "haptics.selection" => Device::Selection,
        "location.current" => Device::Location {
            high_accuracy: field("high_accuracy").as_bool().unwrap_or(false),
        },
        "location.permission" => Device::LocationPermission { request: false },
        "share.open" => {
            let text = |key: &str| field(key).as_str().map(str::to_owned);
            if text("text").is_none() && text("url").is_none() {
                return Err("no `text` or `url`".into());
            }
            Device::Share {
                text: text("text"),
                url: text("url"),
                title: text("title"),
            }
        }
        "secret.get" | "secret.set" | "secret.delete" => {
            let key = field("key").as_str().map(str::to_owned).ok_or("no `key`")?;
            if key.is_empty() {
                return Err("an empty `key`".into());
            }
            let service = field("service").as_str().map(str::to_owned);
            match request.call.as_str() {
                "secret.get" => Device::SecretGet { service, key },
                "secret.delete" => Device::SecretDelete { service, key },
                _ => Device::SecretSet {
                    service,
                    key,
                    value: field("value")
                        .as_str()
                        .map(str::to_owned)
                        .ok_or("no `value`")?,
                },
            }
        }
        "back.intercept" => Device::InterceptBack(field("on").as_bool().unwrap_or(true)),
        "biometric.status" => Device::BiometricStatus,
        "biometric.authenticate" => Device::Authenticate {
            reason: field("reason")
                .as_str()
                .map(str::to_owned)
                .ok_or("no `reason`")?,
            allow_passcode: field("allow_passcode").as_bool().unwrap_or(false),
        },
        "device.load_plugins" => Device::LoadPlugins,
        "location.request_permission" => Device::LocationPermission { request: true },
        other => return Err(format!("no platform call `{other}`")),
    })
}

/// Runs a device call on a thread of its own and sends its reply.
pub fn handle<R: tauri::Runtime>(request: Request, app: &tauri::AppHandle<R>) {
    let app = app.clone();
    let outcome = read(&request);
    let reply = move |outcome: Result<Value, String>| {
        bridge::emit(&crate::platform::reply_for(&request, outcome));
    };
    match outcome {
        Err(error) => reply(Err(error)),
        Ok(device) => {
            std::thread::spawn(move || reply(run(&app, device)));
        }
    }
}

#[cfg(mobile)]
fn run<R: tauri::Runtime>(app: &tauri::AppHandle<R>, device: Device) -> Result<Value, String> {
    use tauri::Manager;
    use tauri_plugin_haptics::{HapticsExt, ImpactFeedbackStyle, NotificationFeedbackType};
    let haptics = || {
        app.try_state::<tauri_plugin_haptics::Haptics<R>>()
            .map(|_| app.haptics())
            .ok_or_else(|| "no haptics plugin in this host".to_owned())
    };
    let done = |result: Result<(), tauri_plugin_haptics::Error>| {
        result.map(|()| Value::Null).map_err(|e| e.to_string())
    };
    match device {
        Device::Vibrate(ms) => done(haptics()?.vibrate(ms)),
        Device::Impact(style) => done(haptics()?.impact_feedback(match style {
            Impact::Light => ImpactFeedbackStyle::Light,
            Impact::Medium => ImpactFeedbackStyle::Medium,
            Impact::Heavy => ImpactFeedbackStyle::Heavy,
            Impact::Soft => ImpactFeedbackStyle::Soft,
            Impact::Rigid => ImpactFeedbackStyle::Rigid,
        })),
        Device::Notification(kind) => done(haptics()?.notification_feedback(match kind {
            Feedback::Success => NotificationFeedbackType::Success,
            Feedback::Warning => NotificationFeedbackType::Warning,
            Feedback::Error => NotificationFeedbackType::Error,
        })),
        Device::Selection => done(haptics()?.selection_feedback()),
        Device::Location { high_accuracy } => location(app, high_accuracy),
        Device::LocationPermission { request } => location_permission(app, request),
        Device::Share { text, url, title } => {
            own(app)?.share(text.as_deref(), url.as_deref(), title.as_deref())
        }
        Device::SecretGet { service, key } => own(app)?.secret_get(&service_of(app, service), &key),
        Device::SecretSet {
            service,
            key,
            value,
        } => own(app)?.secret_set(&service_of(app, service), &key, &value),
        Device::SecretDelete { service, key } => {
            own(app)?.secret_delete(&service_of(app, service), &key)
        }
        Device::InterceptBack(on) => {
            let device = own(app)?;
            listen_for_back(&device)?;
            device.intercept_back(on)
        }
        Device::BiometricStatus | Device::Authenticate { .. } => biometric(app, device),
        Device::LoadPlugins => own(app)?.load_plugins(),
    }
}

/// Sets every Tauri plugin up before one is used: they finish in their
/// webview hook, which a levain app never runs by itself.
pub(crate) fn ensure_plugins_loaded<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    #[cfg(mobile)]
    own(app)?;
    #[cfg(desktop)]
    let _ = app;
    Ok(())
}

/// levain's own phone plugin, with every plugin set up.
#[cfg(mobile)]
fn own<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<tauri::State<'_, levain_device::Device<R>>, String> {
    use tauri::Manager;
    let device = app
        .try_state::<levain_device::Device<R>>()
        .ok_or("no levain-device plugin in this host")?;
    device.load_plugins()?;
    Ok(device)
}

#[cfg(mobile)]
fn service_of<R: tauri::Runtime>(app: &tauri::AppHandle<R>, service: Option<String>) -> String {
    service.unwrap_or_else(|| app.config().identifier.clone())
}

/// Back presses become `back` events, once listened for.
#[cfg(mobile)]
fn listen_for_back<R: tauri::Runtime>(device: &levain_device::Device<R>) -> Result<(), String> {
    static LISTENING: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    LISTENING
        .get_or_init(|| {
            device
                .on_back(|| bridge::emit(&crate::events::back()))
                .map(drop)
        })
        .clone()
}

#[cfg(all(mobile, feature = "biometric"))]
fn biometric<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    device: Device,
) -> Result<Value, String> {
    use tauri_plugin_biometric::{AuthOptions, BiometricExt};
    own(app)?;
    let biometric = app.biometric();
    match device {
        Device::Authenticate {
            reason,
            allow_passcode,
        } => {
            let options = AuthOptions {
                allow_device_credential: allow_passcode,
                ..Default::default()
            };
            // A cancel or a failed match is an answer, not an error.
            Ok(Value::from(biometric.authenticate(reason, options).is_ok()))
        }
        _ => {
            let status = biometric.status().map_err(|e| e.to_string())?;
            let kind = match status.biometry_type as u8 {
                1 => "fingerprint",
                2 => "face",
                _ => "none",
            };
            Ok(
                serde_json::json!({"available": status.is_available, "kind": kind, "error": status.error}),
            )
        }
    }
}

#[cfg(all(mobile, not(feature = "biometric")))]
fn biometric<R: tauri::Runtime>(_: &tauri::AppHandle<R>, _: Device) -> Result<Value, String> {
    Err("this host was built without the `biometric` feature".into())
}

#[cfg(desktop)]
fn run<R: tauri::Runtime>(app: &tauri::AppHandle<R>, device: Device) -> Result<Value, String> {
    let service = |s: Option<String>| s.unwrap_or_else(|| app.config().identifier.clone());
    let entry =
        |service: String, key: &str| keyring::Entry::new(&service, key).map_err(|e| e.to_string());
    match device {
        Device::SecretGet { service: s, key } => match entry(service(s), &key)?.get_password() {
            Ok(value) => Ok(Value::from(value)),
            Err(keyring::Error::NoEntry) => Ok(Value::Null),
            Err(e) => Err(e.to_string()),
        },
        Device::SecretSet {
            service: s,
            key,
            value,
        } => entry(service(s), &key)?
            .set_password(&value)
            .map(|()| Value::Null)
            .map_err(|e| e.to_string()),
        Device::SecretDelete { service: s, key } => {
            match entry(service(s), &key)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(Value::Null),
                Err(e) => Err(e.to_string()),
            }
        }
        // No back button, and nothing to set up.
        Device::InterceptBack(_) | Device::LoadPlugins => Ok(Value::Null),
        Device::Vibrate(_) | Device::Impact(_) | Device::Notification(_) | Device::Selection => {
            Err("no haptics on desktop".into())
        }
        _ => Err("not available on desktop".into()),
    }
}

#[cfg(all(mobile, feature = "geolocation"))]
fn location<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    high_accuracy: bool,
) -> Result<Value, String> {
    use tauri_plugin_geolocation::{GeolocationExt, PositionOptions};
    ensure_plugins_loaded(app)?;
    let position = app
        .geolocation()
        .get_current_position(Some(PositionOptions {
            enable_high_accuracy: high_accuracy,
            timeout: 10_000,
            maximum_age: 0,
        }))
        .map_err(|e| e.to_string())?;
    Ok(position_json(&position))
}

#[cfg(all(mobile, feature = "geolocation"))]
fn position_json(position: &tauri_plugin_geolocation::Position) -> Value {
    let c = &position.coords;
    serde_json::json!({
        "latitude": c.latitude,
        "longitude": c.longitude,
        "accuracy": c.accuracy,
        "altitude": c.altitude,
        "speed": c.speed,
        "heading": c.heading,
        "timestamp": position.timestamp,
    })
}

#[cfg(all(mobile, feature = "geolocation"))]
fn location_permission<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    request: bool,
) -> Result<Value, String> {
    use tauri_plugin_geolocation::GeolocationExt;
    ensure_plugins_loaded(app)?;
    let geolocation = app.geolocation();
    let status = if request {
        geolocation.request_permissions(None)
    } else {
        geolocation.check_permissions()
    }
    .map_err(|e| e.to_string())?;
    serde_json::to_value(status.location).map_err(|e| e.to_string())
}

#[cfg(all(mobile, not(feature = "geolocation")))]
fn location<R: tauri::Runtime>(_: &tauri::AppHandle<R>, _: bool) -> Result<Value, String> {
    Err(NO_GEOLOCATION.into())
}

#[cfg(all(mobile, not(feature = "geolocation")))]
fn location_permission<R: tauri::Runtime>(
    _: &tauri::AppHandle<R>,
    _: bool,
) -> Result<Value, String> {
    Err(NO_GEOLOCATION.into())
}

#[cfg(all(mobile, not(feature = "geolocation")))]
const NO_GEOLOCATION: &str = "this host was built without the `geolocation` feature";

/// The plugins the device calls need, registered on phones.
pub fn plugins<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_haptics::init());
    #[cfg(all(mobile, feature = "geolocation"))]
    let builder = builder.plugin(tauri_plugin_geolocation::init());
    #[cfg(all(mobile, feature = "biometric"))]
    let builder = builder.plugin(tauri_plugin_biometric::init());
    builder.plugin(levain_device::init())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(call: &str, args: Value) -> Request {
        Request {
            call: call.into(),
            reference: 1,
            args,
        }
    }

    #[test]
    fn device_calls_read_their_arguments_with_defaults() {
        assert_eq!(
            read(&request("haptics.vibrate", json!({}))),
            Ok(Device::Vibrate(300))
        );
        assert_eq!(
            read(&request("haptics.vibrate", json!({"duration": 50}))),
            Ok(Device::Vibrate(50))
        );
        assert_eq!(
            read(&request("haptics.impact", json!({"style": "heavy"}))),
            Ok(Device::Impact(Impact::Heavy))
        );
        assert_eq!(
            read(&request("haptics.notification", Value::Null)),
            Ok(Device::Notification(Feedback::Success))
        );
        assert_eq!(
            read(&request("location.current", json!({"high_accuracy": true}))),
            Ok(Device::Location {
                high_accuracy: true
            })
        );
        assert!(
            read(&request("haptics.impact", json!({"style": "loud"})))
                .unwrap_err()
                .starts_with("`style`: unknown variant `loud`")
        );
        assert!(read(&request("haptics.vibrate", json!({"duration": -1}))).is_err());
    }

    #[test]
    fn share_secret_back_and_biometric_calls_read_their_arguments() {
        assert_eq!(
            read(&request(
                "share.open",
                json!({"url": "https://example.com", "title": "Look"})
            )),
            Ok(Device::Share {
                text: None,
                url: Some("https://example.com".into()),
                title: Some("Look".into())
            })
        );
        assert_eq!(
            read(&request("share.open", json!({}))),
            Err("no `text` or `url`".into())
        );
        assert_eq!(
            read(&request(
                "secret.set",
                json!({"key": "token", "value": "s3cret"})
            )),
            Ok(Device::SecretSet {
                service: None,
                key: "token".into(),
                value: "s3cret".into()
            })
        );
        assert_eq!(
            read(&request("secret.set", json!({"key": "token"}))),
            Err("no `value`".into())
        );
        assert_eq!(
            read(&request("secret.get", json!({}))),
            Err("no `key`".into())
        );
        assert_eq!(
            read(&request("secret.delete", json!({"key": ""}))),
            Err("an empty `key`".into())
        );
        assert_eq!(
            read(&request(
                "secret.get",
                json!({"service": "com.example.mail", "key": "a"})
            )),
            Ok(Device::SecretGet {
                service: Some("com.example.mail".into()),
                key: "a".into()
            })
        );
        assert_eq!(
            read(&request("back.intercept", json!({}))),
            Ok(Device::InterceptBack(true))
        );
        assert_eq!(
            read(&request("back.intercept", json!({"on": false}))),
            Ok(Device::InterceptBack(false))
        );
        assert_eq!(
            read(&request(
                "biometric.authenticate",
                json!({"reason": "Unlock"})
            )),
            Ok(Device::Authenticate {
                reason: "Unlock".into(),
                allow_passcode: false
            })
        );
        assert_eq!(
            read(&request("biometric.authenticate", json!({}))),
            Err("no `reason`".into())
        );
    }

    fn replies(h: &crate::bridge::testing::Harness, n: usize) -> Vec<Value> {
        let mut events = Vec::new();
        for _ in 0..200 {
            events.extend(h.events());
            if events.len() >= n {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        events
    }

    #[test]
    fn on_desktop_back_is_a_no_op_and_sharing_is_not_available() {
        let h = crate::bridge::testing::harness();
        let app = tauri::test::mock_app();
        handle(request("back.intercept", json!({"on": true})), app.handle());
        assert_eq!(
            replies(&h, 1),
            [json!({"type": "reply", "ref": 1, "result": null})]
        );
        handle(request("share.open", json!({"text": "hi"})), app.handle());
        assert_eq!(
            replies(&h, 1)[0]["error"],
            "share.open: not available on desktop"
        );
    }

    #[test]
    fn on_desktop_they_say_they_are_not_available() {
        let h = crate::bridge::testing::harness();
        let app = tauri::test::mock_app();
        handle(request("haptics.selection", json!({})), app.handle());
        handle(request("location.current", json!({})), app.handle());
        let mut events = Vec::new();
        for _ in 0..100 {
            events.extend(h.events());
            if events.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut errors: Vec<_> = events.iter().map(|e| e["error"].clone()).collect();
        errors.sort_by_key(|e| e.to_string());
        assert_eq!(
            errors,
            [
                json!("haptics.selection: no haptics on desktop"),
                json!("location.current: not available on desktop")
            ]
        );
    }
}
