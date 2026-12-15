//! Tray commands bring the window back; exit is handled by the normal UI guard.
use tauri::{Emitter, Manager};

struct TrayMenu {
    show: tauri::menu::MenuItem<tauri::Wry>,
    quit: tauri::menu::MenuItem<tauri::Wry>,
}

fn labels(language: &str, name: &str) -> (String, &'static str) {
    let open = super::profile_commands::native_text(Some(language), false, "tray_open")
        .replace("{name}", name);
    let exit = super::profile_commands::native_text(Some(language), false, "exit");
    (open, exit)
}

pub fn set_language(app: &tauri::AppHandle, language: &str) -> tauri::Result<()> {
    if let Some(items) = app.try_state::<TrayMenu>() {
        let name = if super::app_edition() == "Free" {
            "VeqSQL Free"
        } else {
            "VeqSQL"
        };
        let (open, exit) = labels(language, name);
        items.show.set_text(open)?;
        items.quit.set_text(exit)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_labels_follow_locale_and_preserve_edition_name() {
        assert_eq!(
            labels("es", "VeqSQL Free"),
            ("Abrir VeqSQL Free".into(), "Salir")
        );
        assert_eq!(labels("ja", "VeqSQL"), ("VeqSQLを開く".into(), "終了"));
        assert_eq!(
            labels("unsupported", "VeqSQL"),
            ("VeqSQLを開く".into(), "終了")
        );
        for (language, json) in [
            ("ja", include_str!("../../ui/locales/ja.json")),
            ("en", include_str!("../../ui/locales/en.json")),
            ("zh-CN", include_str!("../../ui/locales/zh-CN.json")),
            ("ko", include_str!("../../ui/locales/ko.json")),
            ("es", include_str!("../../ui/locales/es.json")),
            ("de", include_str!("../../ui/locales/de.json")),
            ("fr", include_str!("../../ui/locales/fr.json")),
            ("ar", include_str!("../../ui/locales/ar.json")),
            ("pt-BR", include_str!("../../ui/locales/pt-BR.json")),
            ("hi", include_str!("../../ui/locales/hi.json")),
        ] {
            let catalog: serde_json::Value = serde_json::from_str(json).unwrap();
            let (open, exit) = labels(language, "VeqSQL Free");
            assert_eq!(
                open,
                catalog["tray_open"]
                    .as_str()
                    .unwrap()
                    .replace("{name}", "VeqSQL Free"),
                "{language}"
            );
            assert_eq!(exit, catalog["exit"].as_str().unwrap(), "{language}");
        }
    }
}

pub fn install(app: &tauri::AppHandle, language: &str) -> tauri::Result<()> {
    let name = if super::app_edition() == "Free" {
        "VeqSQL Free"
    } else {
        "VeqSQL"
    };
    let (open, exit) = labels(language, name);
    let show = tauri::menu::MenuItem::with_id(app, "veqsql-tray-show", open, true, None::<&str>)?;
    let quit = tauri::menu::MenuItem::with_id(app, "veqsql-tray-quit", exit, true, None::<&str>)?;
    let menu = tauri::menu::Menu::with_items(app, &[&show, &quit])?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or(tauri::Error::AssetNotFound("app icon".into()))?;
    tauri::tray::TrayIconBuilder::with_id("veqsql-main-tray")
        .icon(icon)
        .tooltip(name)
        .menu(&menu)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if id != "veqsql-tray-show" && id != "veqsql-tray-quit" {
                return;
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
                if id == "veqsql-tray-quit" {
                    let _ = window.emit("tray-exit-request", ());
                }
            }
        })
        .build(app)?;
    app.manage(TrayMenu { show, quit });
    Ok(())
}
