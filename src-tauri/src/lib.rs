mod persistence;
mod power;
mod shortcuts;
mod system;
mod timer;

use persistence::{PersistenceStore, Preferences};
use power::{PowerAction, PowerExecutor, WindowsPowerExecutor};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use system::{SystemInfo, UpdateInfo};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use timer::{TickEffect, TimerEngine, TimerSnapshot, TimerStatus};

const MINI_WINDOW_WIDTH: f64 = 300.0;
const MINI_WINDOW_HEIGHT: f64 = 84.0;

pub struct AppState {
    engine: Arc<Mutex<TimerEngine>>,
    executor: Arc<dyn PowerExecutor>,
    mini_op_lock: Arc<Mutex<()>>,
}

fn mini_background_color(theme: &str) -> Color {
    if theme == "light" {
        Color(0xF0, 0xF4, 0xF1, 0xFF) // Quiet Mint Light --bg
    } else {
        Color(0x10, 0x16, 0x14, 0xFF) // Quiet Mint Dark --bg
    }
}

fn format_hms(ms: u64) -> String {
    let total_sec = (ms + 999) / 1000;
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

fn broadcast_state(app: &AppHandle, snapshot: &TimerSnapshot) {
    let _ = app.emit("timer:state", snapshot);
    if let Some(tray) = app.tray_by_id("main-tray") {
        let tooltip = match snapshot.status {
            TimerStatus::Scheduled | TimerStatus::PreWarning => {
                format!(
                    "Countdown Timer — {} ({:?})",
                    format_hms(snapshot.remaining_ms),
                    snapshot.action
                )
            }
            TimerStatus::Executing => "Countdown Timer — Executing...".to_string(),
            _ => "Countdown Timer — Ready".to_string(),
        };
        let _ = tray.set_tooltip(Some(&tooltip));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiniCloseAction {
    ExitApp,
    HideToTray,
    RestoreMain,
}

fn decide_mini_close_action(is_active: bool, minimize_to_tray: bool) -> MiniCloseAction {
    if !is_active {
        MiniCloseAction::ExitApp
    } else if minimize_to_tray {
        MiniCloseAction::HideToTray
    } else {
        MiniCloseAction::RestoreMain
    }
}

fn decide_mini_close_for_status(status: TimerStatus, minimize_to_tray: bool) -> MiniCloseAction {
    if status == TimerStatus::Executing {
        // Never exit mid-OS-call; restore Main to show locked Executing state
        MiniCloseAction::RestoreMain
    } else {
        decide_mini_close_action(
            matches!(status, TimerStatus::Scheduled | TimerStatus::PreWarning),
            minimize_to_tray,
        )
    }
}

fn can_exit_safely(status: TimerStatus) -> bool {
    status != TimerStatus::Executing
}

fn can_apply_update(status: TimerStatus) -> bool {
    !TimerEngine::is_busy_status(status)
}

fn can_uninstall_safely(status: TimerStatus) -> bool {
    !TimerEngine::is_busy_status(status)
}

fn show_main_only(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

/// Enforces `mini XOR full`: showing Main always closes Mini first.
fn show_main(app: &AppHandle) {
    if let Some(mini) = app.get_webview_window("mini") {
        let _ = mini.destroy();
    }
    show_main_only(app);
}

/// Must ONLY be called off the main / WebView2 IPC thread (via `spawn_blocking`)
/// to prevent Windows WebView2 re-entrant creation deadlocks (wry#583).
/// Enforces `mini XOR full`: opening Mini hides Main; toggling off Mini restores Main.
fn toggle_mini_off_thread(app: &AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let _guard = state
        .mini_op_lock
        .lock()
        .map_err(|_| "Mini window lock poisoned".to_string())?;

    if let Some(win) = app.get_webview_window("mini") {
        let _ = win.destroy();
        show_main_only(app);
        Ok(false)
    } else {
        let theme = state
            .engine
            .lock()
            .map(|e| e.preferences().theme.clone())
            .unwrap_or_else(|_| "dark".to_string());
        let bg = mini_background_color(&theme);

        WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("index.html".into()))
            .title("Countdown Mini")
            .inner_size(MINI_WINDOW_WIDTH, MINI_WINDOW_HEIGHT)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(true)
            .focused(true)
            .background_color(bg)
            .build()
            .map_err(|e| format!("Failed to create mini window: {}", e))?;

        if let Some(main) = app.get_webview_window("main") {
            let _ = main.hide();
        }
        Ok(true)
    }
}

fn close_mini_off_thread(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guard = state
        .mini_op_lock
        .lock()
        .map_err(|_| "Mini window lock poisoned".to_string())?;

    let action = state
        .engine
        .lock()
        .map(|e| decide_mini_close_for_status(e.status(), e.preferences().minimize_to_tray))
        .unwrap_or(MiniCloseAction::ExitApp);

    match action {
        MiniCloseAction::ExitApp => {
            prepare_clean_shutdown(app, true);
            app.exit(0);
        }
        MiniCloseAction::HideToTray => {
            if let Some(win) = app.get_webview_window("mini") {
                let _ = win.destroy();
            }
        }
        MiniCloseAction::RestoreMain => {
            if let Some(win) = app.get_webview_window("mini") {
                let _ = win.destroy();
            }
            show_main_only(app);
        }
    }
    Ok(())
}

fn show_main_off_thread(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guard = state
        .mini_op_lock
        .lock()
        .map_err(|_| "Mini window lock poisoned".to_string())?;
    show_main(app);
    Ok(())
}

fn prepare_clean_shutdown(app: &AppHandle, destroy_mini: bool) {
    let state = app.state::<AppState>();
    let was_active = state
        .engine
        .lock()
        .map(|mut eng| {
            let active = eng.is_active();
            if active {
                let _ = eng.cancel();
            }
            active
        })
        .unwrap_or(false);
    if was_active {
        let _ = state.executor.cancel_os_shutdown();
    }
    if destroy_mini {
        if let Some(mini) = app.get_webview_window("mini") {
            let _ = mini.destroy();
        }
    }
    if let Some(tray) = app.remove_tray_by_id("main-tray") {
        drop(tray);
    }
}

fn clean_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    let safe = state
        .engine
        .lock()
        .map(|e| can_exit_safely(e.status()))
        .unwrap_or(true);
    if !safe {
        show_main(app);
        return;
    }
    prepare_clean_shutdown(app, true);
    app.exit(0);
}

#[tauri::command]
fn get_state(state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
    Ok(engine.snapshot())
}

#[tauri::command]
fn get_system_info(state: State<'_, AppState>) -> Result<SystemInfo, String> {
    let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
    Ok(SystemInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        is_portable: engine.is_portable(),
        data_dir: engine.data_dir().to_string_lossy().to_string(),
        startup_enabled: system::is_startup_enabled(),
    })
}

#[tauri::command]
fn set_startup(enabled: bool) -> Result<bool, String> {
    system::set_startup_enabled(enabled)
}

#[tauri::command]
fn check_for_update() -> Result<UpdateInfo, String> {
    system::check_github_update(env!("CARGO_PKG_VERSION"))
}

#[tauri::command]
fn apply_verified_update(
    app: AppHandle,
    state: State<'_, AppState>,
    download_url: String,
    checksums_url: String,
    signature_url: String,
    asset_name: String,
) -> Result<(), String> {
    {
        let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        if engine.is_busy() || !can_apply_update(engine.status()) {
            return Err("Cancel the active timer before applying an update".to_string());
        }
    }
    system::download_verify_and_stage_update(
        &download_url,
        &checksums_url,
        &signature_url,
        &asset_name,
    )?;
    clean_exit(&app);
    Ok(())
}

#[tauri::command]
fn uninstall_and_clean_exit(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        if engine.is_busy() || !can_uninstall_safely(engine.status()) {
            return Err(
                "Cancel the active or executing timer before clearing data and uninstalling"
                    .to_string(),
            );
        }
        engine.wipe_all_data()?;
    }
    let _ = system::set_startup_enabled(false);
    if let Some(mini) = app.get_webview_window("mini") {
        let _ = mini.destroy();
    }
    if let Some(tray) = app.remove_tray_by_id("main-tray") {
        drop(tray);
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn get_shortcuts_status(state: State<'_, AppState>) -> Result<shortcuts::ShortcutsStatus, String> {
    let dir = {
        let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.data_dir().to_path_buf()
    };
    shortcuts::get_shortcuts_status(&dir)
}

#[tauri::command]
fn apply_quick_shortcuts(
    state: State<'_, AppState>,
    selected_ids: Vec<String>,
) -> Result<shortcuts::ShortcutsStatus, String> {
    let dir = {
        let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.data_dir().to_path_buf()
    };
    shortcuts::apply_quick_shortcuts(&dir, &selected_ids)
}

#[tauri::command]
fn remove_single_shortcut(
    state: State<'_, AppState>,
    id: String,
) -> Result<shortcuts::ShortcutsStatus, String> {
    let dir = {
        let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.data_dir().to_path_buf()
    };
    shortcuts::remove_single_shortcut(&dir, &id)
}

#[tauri::command]
fn remove_quick_shortcuts(
    state: State<'_, AppState>,
) -> Result<shortcuts::ShortcutsStatus, String> {
    let dir = {
        let engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.data_dir().to_path_buf()
    };
    shortcuts::remove_quick_shortcuts(&dir)
}

#[tauri::command]
fn open_desktop_folder() -> Result<(), String> {
    shortcuts::open_desktop_folder()
}

#[tauri::command]
fn schedule_duration(
    app: AppHandle,
    state: State<'_, AppState>,
    action: PowerAction,
    duration_seconds: u64,
    force: Option<bool>,
) -> Result<TimerSnapshot, String> {
    let snap = {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.schedule_duration(action, duration_seconds, force)?
    };
    broadcast_state(&app, &snap);
    Ok(snap)
}

#[tauri::command]
fn schedule_exact_time(
    app: AppHandle,
    state: State<'_, AppState>,
    action: PowerAction,
    hour: u32,
    minute: u32,
    force: Option<bool>,
) -> Result<TimerSnapshot, String> {
    let snap = {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.schedule_exact_time(action, hour, minute, force)?
    };
    broadcast_state(&app, &snap);
    Ok(snap)
}

#[tauri::command]
fn add_time(
    app: AppHandle,
    state: State<'_, AppState>,
    extra_seconds: u64,
) -> Result<TimerSnapshot, String> {
    let snap = {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.add_time(extra_seconds)?
    };
    broadcast_state(&app, &snap);
    Ok(snap)
}

#[tauri::command]
fn cancel_timer(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let (was_active, snap) = {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        let was_active = engine.is_active();
        let snap = engine.cancel()?;
        (was_active, snap)
    };
    if was_active {
        let _ = state.executor.cancel_os_shutdown();
    }
    broadcast_state(&app, &snap);
    Ok(snap)
}

#[tauri::command]
fn update_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
    preferences: Preferences,
) -> Result<TimerSnapshot, String> {
    let snap = {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.update_preferences(preferences)?
    };
    broadcast_state(&app, &snap);
    Ok(snap)
}

#[tauri::command]
fn dismiss_notice(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let snap = {
        let mut engine = state.engine.lock().map_err(|_| "State lock poisoned")?;
        engine.dismiss_notice()
    };
    broadcast_state(&app, &snap);
    Ok(snap)
}

#[tauri::command]
async fn toggle_mini_window(app: AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || toggle_mini_off_thread(&app))
        .await
        .map_err(|e| format!("Mini toggle task failed: {}", e))?
}

#[tauri::command]
async fn close_mini_window(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || close_mini_off_thread(&app))
        .await
        .map_err(|e| format!("Mini close task failed: {}", e))?
}

#[tauri::command]
async fn show_main_window(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || show_main_off_thread(&app))
        .await
        .map_err(|e| format!("Show main task failed: {}", e))?
}

fn spawn_authoritative_ticker(
    app: AppHandle,
    engine: Arc<Mutex<TimerEngine>>,
    executor: Arc<dyn PowerExecutor>,
) {
    std::thread::spawn(move || {
        // Keep Win32 PowerRegisterSuspendResumeNotification watcher alive for ticker lifetime
        let suspend_watcher = power::SuspendResumeWatcher::register().ok();
        let mut prev_mono = std::time::Instant::now();
        let mut prev_unbiased = power::query_unbiased_interrupt_ms();

        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now_mono = std::time::Instant::now();
            let now_unbiased = power::query_unbiased_interrupt_ms();
            let mono_delta_ms = now_mono.saturating_duration_since(prev_mono).as_millis() as i64;
            let unbiased_delta_ms = match (now_unbiased, prev_unbiased) {
                (Some(curr), Some(prev)) => Some(curr.saturating_sub(prev) as i64),
                _ => None,
            };
            prev_mono = now_mono;
            prev_unbiased = now_unbiased;

            let os_power_event = suspend_watcher
                .as_ref()
                .map(|w| w.take_resumed())
                .unwrap_or(false);
            let os_resumed = power::detect_ticker_resume_or_stall(
                os_power_event,
                mono_delta_ms,
                unbiased_delta_ms,
            );

            let (effect, snapshot) = {
                let Ok(mut guard) = engine.lock() else {
                    continue;
                };
                let eff = guard.tick_with_resume(os_resumed);
                let snap = if eff != TickEffect::None {
                    Some(guard.snapshot())
                } else {
                    None
                };
                (eff, snap)
            };

            if let Some(snap) = snapshot {
                broadcast_state(&app, &snap);
            }

            match effect {
                TickEffect::EnteredPreWarning => {
                    show_main(&app);
                }
                TickEffect::TriggerExecution {
                    generation,
                    action,
                    force,
                } => {
                    let exec_clone = Arc::clone(&executor);
                    let engine_clone = Arc::clone(&engine);
                    let app_clone = app.clone();
                    std::thread::spawn(move || {
                        let result = exec_clone.execute(action, force);
                        let final_snap = {
                            let Ok(mut guard) = engine_clone.lock() else {
                                return;
                            };
                            guard.complete_execution(generation, result)
                        };
                        if let Some(snap) = final_snap {
                            broadcast_state(&app_clone, &snap);
                            if snap.status == TimerStatus::Failed {
                                show_main(&app_clone);
                            }
                        }
                    });
                }
                _ => {}
            }
        }
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_i = MenuItem::with_id(app, "show", "Show Main Window", true, None::<&str>)?;
    let mini_i = MenuItem::with_id(app, "mini", "Toggle Mini Timer", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let add5_i = MenuItem::with_id(app, "add5", "Quick +5m", true, None::<&str>)?;
    let add15_i = MenuItem::with_id(app, "add15", "Quick +15m", true, None::<&str>)?;
    let cancel_i = MenuItem::with_id(app, "cancel", "Cancel Schedule", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_i = MenuItem::with_id(app, "quit", "Quit (Clean Exit)", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&show_i, &mini_i, &sep1, &add5_i, &add15_i, &cancel_i, &sep2, &quit_i],
    )?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Countdown Timer — Ready")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "mini" => {
                let app_clone = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = toggle_mini_off_thread(&app_clone);
                });
            }
            "add5" => {
                let state = app.state::<AppState>();
                if let Ok(mut eng) = state.engine.lock() {
                    if let Ok(snap) = eng.add_time(300) {
                        drop(eng);
                        broadcast_state(app, &snap);
                    }
                };
            }
            "add15" => {
                let state = app.state::<AppState>();
                if let Ok(mut eng) = state.engine.lock() {
                    if let Ok(snap) = eng.add_time(900) {
                        drop(eng);
                        broadcast_state(app, &snap);
                    }
                };
            }
            "cancel" => {
                let state = app.state::<AppState>();
                let outcome = state.engine.lock().ok().and_then(|mut eng| {
                    let was_active = eng.is_active();
                    eng.cancel().ok().map(|snap| (was_active, snap))
                });
                if let Some((was_active, snap)) = outcome {
                    if was_active {
                        let _ = state.executor.cancel_os_shutdown();
                    }
                    broadcast_state(app, &snap);
                }
            }
            "quit" => {
                clean_exit(app);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    system::cleanup_post_update_artifacts();
    let store = PersistenceStore::new_resolved();
    let engine = Arc::new(Mutex::new(TimerEngine::new(store)));
    let executor: Arc<dyn PowerExecutor> = Arc::new(WindowsPowerExecutor);

    let ticker_engine = Arc::clone(&engine);
    let ticker_exec = Arc::clone(&executor);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .manage(AppState {
            engine,
            executor,
            mini_op_lock: Arc::new(Mutex::new(())),
        })
        .setup(move |app| {
            setup_tray(app.handle())?;
            spawn_authoritative_ticker(app.handle().clone(), ticker_engine, ticker_exec);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let state = window.state::<AppState>();
                    let (is_executing, should_hide) = state
                        .engine
                        .lock()
                        .map(|e| {
                            (
                                !can_exit_safely(e.status()),
                                e.is_active() && e.preferences().minimize_to_tray,
                            )
                        })
                        .unwrap_or((false, false));
                    if is_executing {
                        // Never exit mid-OS-call while Executing
                        api.prevent_close();
                    } else if should_hide {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        // Do NOT call main.destroy() re-entrantly inside CloseRequested!
                        // Tear down mini + tray and allow the default window close to exit the event loop cleanly.
                        prepare_clean_shutdown(window.app_handle(), true);
                        window.app_handle().exit(0);
                    }
                } else if window.label() == "mini" {
                    let state = window.state::<AppState>();
                    let action = state
                        .engine
                        .lock()
                        .map(|e| {
                            decide_mini_close_for_status(e.status(), e.preferences().minimize_to_tray)
                        })
                        .unwrap_or(MiniCloseAction::ExitApp);
                    match action {
                        MiniCloseAction::ExitApp => {
                            // Do NOT call mini.destroy() re-entrantly inside mini's CloseRequested!
                            prepare_clean_shutdown(window.app_handle(), false);
                            window.app_handle().exit(0);
                        }
                        MiniCloseAction::HideToTray => {
                            // Let mini close naturally while timer keeps running in System Tray
                        }
                        MiniCloseAction::RestoreMain => {
                            show_main_only(window.app_handle());
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            get_system_info,
            set_startup,
            check_for_update,
            apply_verified_update,
            uninstall_and_clean_exit,
            get_shortcuts_status,
            apply_quick_shortcuts,
            remove_single_shortcut,
            remove_quick_shortcuts,
            open_desktop_folder,
            schedule_duration,
            schedule_exact_time,
            add_time,
            cancel_timer,
            update_preferences,
            dismiss_notice,
            toggle_mini_window,
            close_mini_window,
            show_main_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Countdown Timer");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t22_mini_window_config_and_theme_bg_invariants() {
        assert!(
            MINI_WINDOW_WIDTH >= 300.0,
            "Mini window width must accommodate 4 active controls without clipping"
        );
        assert_eq!(MINI_WINDOW_HEIGHT, 84.0);
        assert_eq!(mini_background_color("dark"), Color(0x10, 0x16, 0x14, 0xFF));
        assert_eq!(
            mini_background_color("light"),
            Color(0xF0, 0xF4, 0xF1, 0xFF)
        );
        assert_eq!(
            mini_background_color("unknown"),
            Color(0x10, 0x16, 0x14, 0xFF)
        );
    }

    #[test]
    fn t23_mini_close_action_truth_table() {
        assert_eq!(decide_mini_close_action(false, true), MiniCloseAction::ExitApp);
        assert_eq!(decide_mini_close_action(false, false), MiniCloseAction::ExitApp);
        assert_eq!(decide_mini_close_action(true, true), MiniCloseAction::HideToTray);
        assert_eq!(decide_mini_close_action(true, false), MiniCloseAction::RestoreMain);
        // Executing MUST NEVER ExitApp (restores Main regardless of tray setting)
        assert_eq!(
            decide_mini_close_for_status(TimerStatus::Executing, true),
            MiniCloseAction::RestoreMain
        );
        assert_eq!(
            decide_mini_close_for_status(TimerStatus::Executing, false),
            MiniCloseAction::RestoreMain
        );
    }

    #[test]
    fn t28_update_guard_rejects_active_or_executing_timer() {
        // H6 (RISK-12): apply_verified_update MUST reject Scheduled, PreWarning, and Executing
        assert!(can_apply_update(TimerStatus::Idle));
        assert!(can_apply_update(TimerStatus::Executed));
        assert!(can_apply_update(TimerStatus::Failed));
        assert!(!can_apply_update(TimerStatus::Scheduled));
        assert!(!can_apply_update(TimerStatus::PreWarning));
        assert!(!can_apply_update(TimerStatus::Executing));

        // H4/H6 (RISK-05d, RISK-12): update & uninstall guards block Scheduled, PreWarning, and Executing
        assert!(can_uninstall_safely(TimerStatus::Idle));
        assert!(can_uninstall_safely(TimerStatus::Executed));
        assert!(can_uninstall_safely(TimerStatus::Failed));
        assert!(!can_uninstall_safely(TimerStatus::Scheduled));
        assert!(!can_uninstall_safely(TimerStatus::PreWarning));
        assert!(!can_uninstall_safely(TimerStatus::Executing));

        // H4 (RISK-05d): window/app exit guard blocks Executing mid-OS-call
        assert!(!can_exit_safely(TimerStatus::Executing));
        assert!(can_exit_safely(TimerStatus::Idle));
        assert!(can_exit_safely(TimerStatus::Scheduled));
        assert!(can_exit_safely(TimerStatus::PreWarning));
        assert!(can_exit_safely(TimerStatus::Executed));
        assert!(can_exit_safely(TimerStatus::Failed));
    }
}
