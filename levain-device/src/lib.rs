//! levain's own phone plugin, which Tauri's official plugins don't cover:
//! the system share sheet, secrets kept by the Android Keystore or the iOS
//! Keychain, and Android's back button.
//!
//! The Kotlin half is `android/`, the Swift half `ios/`. On desktop the
//! plugin registers nothing and [`Device`] is absent.

use tauri::Runtime;
use tauri::plugin::{Builder, TauriPlugin};

/// The plugin. On phones its [`Device`] is managed state.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("levain-device")
        .setup(|_app, _api| {
            #[cfg(mobile)]
            {
                use tauri::Manager;
                _app.manage(mobile::init(_api)?);
            }
            Ok(())
        })
        .build()
}

#[cfg(mobile)]
pub use mobile::Device;

#[cfg(mobile)]
mod mobile {
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};
    use tauri::Runtime;
    use tauri::ipc::{Channel, InvokeResponseBody};
    use tauri::plugin::{PluginApi, PluginHandle};

    #[cfg(target_os = "ios")]
    tauri::ios_plugin_binding!(init_plugin_levain_device);

    pub fn init<R: Runtime, C: DeserializeOwned>(
        api: PluginApi<R, C>,
    ) -> Result<Device<R>, Box<dyn std::error::Error>> {
        #[cfg(target_os = "android")]
        let handle = api.register_android_plugin("app.levain.device", "DevicePlugin")?;
        #[cfg(target_os = "ios")]
        let handle = api.register_ios_plugin(init_plugin_levain_device)?;
        Ok(Device(handle))
    }

    /// The phone's share sheet, secrets and back button.
    pub struct Device<R: Runtime>(PluginHandle<R>);

    type Outcome = Result<Value, String>;

    impl<R: Runtime> Device<R> {
        fn run(&self, command: &str, args: Value) -> Outcome {
            self.0
                .run_mobile_plugin::<Value>(command, args)
                .map_err(|e| e.to_string())
        }

        /// Runs every plugin's webview setup, once: a levain app has no
        /// webview to set them up with (see the Kotlin and Swift halves).
        pub fn load_plugins(&self) -> Outcome {
            static LOADED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
            LOADED
                .get_or_init(|| self.run("loadPlugins", json!({})).map(drop))
                .clone()
                .map(|()| Value::Null)
        }

        /// Opens the share sheet with `text` and `url`.
        pub fn share(&self, text: Option<&str>, url: Option<&str>, title: Option<&str>) -> Outcome {
            self.run("share", json!({"text": text, "url": url, "title": title}))
                .map(|_| Value::Null)
        }

        /// The secret `key` of `service`, or `null`.
        pub fn secret_get(&self, service: &str, key: &str) -> Outcome {
            self.run("secretGet", json!({"service": service, "key": key}))
                .map(|reply| reply.get("value").cloned().unwrap_or(Value::Null))
        }

        pub fn secret_set(&self, service: &str, key: &str, value: &str) -> Outcome {
            self.run(
                "secretSet",
                json!({"service": service, "key": key, "value": value}),
            )
            .map(|_| Value::Null)
        }

        pub fn secret_delete(&self, service: &str, key: &str) -> Outcome {
            self.run("secretDelete", json!({"service": service, "key": key}))
                .map(|_| Value::Null)
        }

        /// While `on`, Android's back button calls `on_back` instead of
        /// leaving the app. iOS has no back button: a no-op there.
        pub fn intercept_back(&self, on: bool) -> Outcome {
            self.run("interceptBack", json!({"on": on}))
                .map(|_| Value::Null)
        }

        /// Calls `on_back` for each back press while intercepted.
        pub fn on_back(&self, on_back: impl Fn() + Send + Sync + 'static) -> Outcome {
            let channel: Channel = Channel::new(move |_: InvokeResponseBody| {
                on_back();
                Ok(())
            });
            self.run(
                "registerListener",
                json!({"event": "back", "handler": channel}),
            )
            .map(|_| Value::Null)
        }
    }
}
