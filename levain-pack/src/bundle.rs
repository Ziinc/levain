//! Desktop bundles (deb, AppImage, dmg, msi, ...) with Tauri's bundler as a
//! library, around a host that is already built: nothing is compiled, and
//! no Rust toolchain is needed (the Tauri CLI runs `cargo metadata` and
//! `rustc -vV` even to bundle).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// What to bundle.
#[derive(Debug, Default)]
pub struct Bundle {
    /// The language host's Tauri project (its `tauri.conf.json`).
    pub project: PathBuf,
    /// The host executable to ship.
    pub host: PathBuf,
    /// The host binary's name in its project (`example_host`).
    pub host_name: String,
    pub name: String,
    pub version: String,
    pub identifier: String,
    /// `(source, destination)` pairs: files or directories (ending in `/`)
    /// the bundle carries in its resources.
    pub resources: Vec<(String, String)>,
    pub bundles: Vec<String>,
    /// Scratch space for the bundler; it finds the host in `release/`.
    pub target_dir: PathBuf,
    /// Where the bundles go, one directory per format.
    pub out: PathBuf,
    /// The app's own Tauri configuration, merged over this one.
    pub extra_config: Option<String>,
}

/// The configuration merged over the project's for this bundle.
pub fn config(b: &Bundle) -> Value {
    let resources: serde_json::Map<String, Value> = b
        .resources
        .iter()
        .map(|(from, to)| (from.clone(), Value::String(to.clone())))
        .collect();
    json!({
        "productName": b.name,
        "mainBinaryName": format!("{}_app", b.name),
        "version": b.version,
        "identifier": b.identifier,
        "bundle": {"active": true, "targets": b.bundles, "resources": resources},
    })
}

/// The target the bundles are for: levain-pack's own (see `build.rs`).
pub const TARGET: &str = env!("LEVAIN_PACK_TARGET");

/// `patch` merged over `base`, as a JSON merge patch: objects merge key by
/// key, anything else replaces.
fn merge(base: &mut Value, patch: Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                merge(base.entry(key).or_insert(Value::Null), value);
            }
        }
        (base, patch) => *base = patch,
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The project's Tauri configuration with this bundle's and the app's own
/// merged over it, in that order.
pub fn merged_config(b: &Bundle) -> Result<Value, String> {
    let project = b.project.join("tauri.conf.json");
    let mut conf = if project.is_file() {
        read_json(&project)?
    } else {
        json!({})
    };
    merge(&mut conf, config(b));
    if let Some(extra) = &b.extra_config {
        merge(&mut conf, read_json(Path::new(extra))?);
    }
    Ok(conf)
}

/// The bundler's settings, from the merged configuration. Paths in it are
/// the project's, as the Tauri CLI resolves them.
pub fn settings(b: &Bundle) -> Result<tauri_bundler::Settings, String> {
    use tauri_bundler::{
        BundleBinary, BundleSettings, PackageSettings, PackageType, SettingsBuilder,
    };
    let conf = merged_config(b)?;
    let text = |v: &Value| v.as_str().map(String::from);
    let bundle = &conf["bundle"];
    let path = |p: &str| b.project.join(p).display().to_string();
    let package_types = b
        .bundles
        .iter()
        .map(|name| {
            PackageType::from_short_name(name).ok_or_else(|| format!("unknown bundle `{name}`"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let resources_map = bundle["resources"].as_object().map(|map| {
        map.iter()
            .map(|(from, to)| (path(from), to.as_str().unwrap_or_default().to_owned()))
            .collect()
    });
    let icon = bundle["icon"]
        .as_array()
        .map(|icons| icons.iter().filter_map(|i| i.as_str()).map(path).collect());
    let package = PackageSettings {
        product_name: text(&conf["productName"]).unwrap_or_else(|| b.name.clone()),
        version: text(&conf["version"]).unwrap_or_else(|| b.version.clone()),
        description: text(&bundle["shortDescription"]).unwrap_or_default(),
        homepage: text(&bundle["homepage"]),
        authors: None,
        default_run: None,
    };
    let bundle_settings = BundleSettings {
        identifier: text(&conf["identifier"]),
        publisher: text(&bundle["publisher"]),
        homepage: text(&bundle["homepage"]),
        icon,
        resources_map,
        copyright: text(&bundle["copyright"]),
        short_description: text(&bundle["shortDescription"]),
        long_description: text(&bundle["longDescription"]),
        ..Default::default()
    };
    let main = text(&conf["mainBinaryName"]).unwrap_or_else(|| format!("{}_app", b.name));
    SettingsBuilder::new()
        .project_out_directory(b.target_dir.join("release"))
        .package_types(package_types)
        .package_settings(package)
        .bundle_settings(bundle_settings)
        .binaries(vec![BundleBinary::new(main, true)])
        .target(TARGET.into())
        .build()
        .map_err(|e| e.to_string())
}

/// The host under the names the bundler looks for: its project's binary and
/// the bundle's main binary.
pub fn stage_host(b: &Bundle) -> Result<(), String> {
    let release = b.target_dir.join("release");
    std::fs::create_dir_all(&release).map_err(|e| e.to_string())?;
    for name in [b.host_name.clone(), format!("{}_app", b.name)] {
        let to = release.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(&b.host, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

/// Copies each bundle the bundler made (a file, or a directory such as an
/// `.app`) to `out/<format>/`.
fn copy_out(out: &Path, bundles: &[tauri_bundler::Bundle]) -> Result<Vec<PathBuf>, String> {
    let mut copied = Vec::new();
    for bundle in bundles {
        let dir = out.join(bundle.package_type.short_name());
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for from in &bundle.bundle_paths {
            let to = dir.join(from.file_name().ok_or("a bundle without a name")?);
            crate::mobile::copy_all(from, &to)?;
            copied.push(to);
        }
    }
    Ok(copied)
}

pub fn run(b: &Bundle) -> Result<(), String> {
    std::fs::create_dir_all(&b.target_dir).map_err(|e| e.to_string())?;
    stage_host(b)?;
    eprintln!("* bundling {}", b.bundles.join(", "));
    let bundles = tauri_bundler::bundle_project(&settings(b)?).map_err(|e| e.to_string())?;
    for path in copy_out(&b.out, &bundles)? {
        eprintln!("* bundled {}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle(tmp: &Path) -> Bundle {
        Bundle {
            project: tmp.join("project"),
            host: tmp.join("host"),
            host_name: "example_host".into(),
            name: "counter".into(),
            version: "0.1.0".into(),
            identifier: "dev.example.counter".into(),
            resources: vec![("/rel/lib/".into(), "release/lib/".into())],
            bundles: vec!["deb".into(), "appimage".into()],
            target_dir: tmp.join("target"),
            out: tmp.join("out"),
            extra_config: None,
        }
    }

    #[test]
    fn config_names_the_app_and_its_resources() {
        let b = bundle(Path::new("/t"));
        assert_eq!(
            config(&b),
            json!({
                "productName": "counter",
                "mainBinaryName": "counter_app",
                "version": "0.1.0",
                "identifier": "dev.example.counter",
                "bundle": {
                    "active": true,
                    "targets": ["deb", "appimage"],
                    "resources": {"/rel/lib/": "release/lib/"},
                },
            })
        );
    }

    #[test]
    fn the_apps_own_config_comes_last() {
        let tmp = tempfile::tempdir().unwrap();
        let mut b = bundle(tmp.path());
        std::fs::create_dir_all(&b.project).unwrap();
        std::fs::write(
            b.project.join("tauri.conf.json"),
            r#"{"productName": "host", "bundle": {"icon": ["icons/32x32.png"], "publisher": "Ziinc"}}"#,
        )
        .unwrap();
        let extra = tmp.path().join("app.json");
        std::fs::write(&extra, r#"{"bundle": {"publisher": "Someone"}}"#).unwrap();
        b.extra_config = Some(extra.display().to_string());
        let conf = merged_config(&b).unwrap();
        // The bundle's names win over the project's; the app's over both.
        assert_eq!(conf["productName"], "counter");
        assert_eq!(conf["bundle"]["publisher"], "Someone");
        assert_eq!(conf["bundle"]["icon"], json!(["icons/32x32.png"]));
    }

    #[test]
    fn the_bundlers_settings_need_no_rust() {
        let tmp = tempfile::tempdir().unwrap();
        let b = bundle(tmp.path());
        std::fs::create_dir_all(&b.project).unwrap();
        std::fs::write(
            b.project.join("tauri.conf.json"),
            r#"{"bundle": {"icon": ["icons/32x32.png"]}}"#,
        )
        .unwrap();
        let s = settings(&b).unwrap();
        assert_eq!(s.product_name(), "counter");
        assert_eq!(s.version_string(), "0.1.0");
        assert_eq!(s.bundle_identifier(), "dev.example.counter");
        assert_eq!(s.main_binary_name().unwrap(), "counter_app");
        // Given, so the bundler does not run `rustc --print cfg` for it.
        assert_eq!(s.target(), TARGET);
        assert_eq!(
            s.icons().unwrap(),
            &[b.project.join("icons/32x32.png").display().to_string()]
        );
        assert_eq!(s.project_out_directory(), b.target_dir.join("release"));
        let unknown = Bundle {
            bundles: vec!["zip".into()],
            ..bundle(tmp.path())
        };
        assert!(settings(&unknown).err().unwrap().contains("zip"));
    }

    #[test]
    fn stages_the_host() {
        let tmp = tempfile::tempdir().unwrap();
        let b = bundle(tmp.path());
        std::fs::write(&b.host, "exe").unwrap();
        stage_host(&b).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        for name in ["example_host", "counter_app"] {
            let staged = b.target_dir.join(format!("release/{name}{exe}"));
            assert_eq!(std::fs::read(staged).unwrap(), b"exe");
        }
    }
}
