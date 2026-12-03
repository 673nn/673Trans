
#[cfg(target_os = "macos")]
use dirs::cache_dir;
#[cfg(target_os = "macos")]
use std::fs;
use crate::config::get;
use crate::config::set;
use crate::StringWrapper;
use crate::APP;
use log::{info, warn};
use tauri::Manager;
use tauri::Monitor;
use tauri::Window;
use tauri::WindowBuilder;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use window_shadows::set_shadow;

// Get daemon window instance
fn get_daemon_window() -> Window {
    let app_handle = APP.get().unwrap();
    match app_handle.get_window("daemon") {
        Some(v) => v,
        None => {
            warn!("Daemon window not found, create new daemon window!");
            WindowBuilder::new(
                app_handle,
                "daemon",
                tauri::WindowUrl::App("daemon.html".into()),
            )
            .title("Daemon")
            .additional_browser_args("--disable-web-security")
            .visible(false)
            .build()
            .unwrap()
        }
    }
}

// Get monitor where the mouse is currently located
fn get_current_monitor(x: i32, y: i32) -> Monitor {
    info!("Mouse position: {}, {}", x, y);
    let daemon_window = get_daemon_window();
    let monitors = daemon_window.available_monitors().unwrap();

    for m in monitors {
        let size = m.size();
        let position = m.position();

        if x >= position.x
            && x <= (position.x + size.width as i32)
            && y >= position.y
            && y <= (position.y + size.height as i32)
        {
            info!("Current Monitor: {:?}", m);
            return m;
        }
    }
    warn!("Current Monitor not found, using primary monitor");
    daemon_window.primary_monitor().unwrap().unwrap()
}

// Creating a window on the mouse monitor
fn build_window(label: &str, title: &str) -> (Window, bool) {
    use mouse_position::mouse_position::{Mouse, Position};

    let mouse_position = match Mouse::get_mouse_position() {
        Mouse::Position { x, y } => Position { x, y },
        Mouse::Error => {
            warn!("Mouse position not found, using (0, 0) as default");
            Position { x: 0, y: 0 }
        }
    };
    let current_monitor = get_current_monitor(mouse_position.x, mouse_position.y);
    let position = current_monitor.position();

    let app_handle = APP.get().unwrap();
    match app_handle.get_window(label) {
        Some(v) => {
            info!("Window existence: {}", label);
            v.set_focus().unwrap();
            (v, true)
        }
        None => {
            info!("Window not existence, Creating new window: {}", label);
            let mut builder = tauri::WindowBuilder::new(
                app_handle,
                label,
                tauri::WindowUrl::App("index.html".into()),
            )
            .position(position.x.into(), position.y.into())
            .additional_browser_args("--disable-web-security")
            .focused(true)
            .title(title)
            .visible(false);

            #[cfg(target_os = "macos")]
            {
                builder = builder
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true);
            }
            #[cfg(not(target_os = "macos"))]
            {
                builder = builder.transparent(true).decorations(false);
            }
            let window = builder.build().unwrap();

            if !label.starts_with("screenshot") {
                #[cfg(not(target_os = "linux"))]
                set_shadow(&window, true).unwrap_or_default();
            }
            let _ = window.current_monitor();
            (window, false)
        }
    }
}

static CONFIG_PATH: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Open the settings window on a page (e.g. "/aimodes" from the translate window).
#[tauri::command(async)]
pub fn open_config_page(path: String) {
    *CONFIG_PATH.lock().unwrap() = path.clone();
    config_window();
    if let Some(w) = APP.get().and_then(|a| a.get_window("config")) {
        let _ = w.emit("config_navigate", path);
    }
}

/// The page asked for by open_config_page, once (read by the settings window when it loads).
#[tauri::command]
pub fn take_config_path() -> String {
    std::mem::take(&mut *CONFIG_PATH.lock().unwrap())
}

pub fn config_window() {
    let (window, exists) = build_window("config", "Config");
    window
        .set_min_size(Some(tauri::LogicalSize::new(800, 400)))
        .unwrap();
    if !exists {
        // size the user last gave this window (logical px, saved by the frontend)
        let saved = |k: &str, d: f64, min: f64| {
            crate::config::get(k)
                .and_then(|v| v.as_f64())
                .unwrap_or(d)
                .max(min)
        };
        window
            .set_size(tauri::LogicalSize::new(
                saved("config_window_w", 1060.0, 800.0),
                saved("config_window_h", 760.0, 400.0),
            ))
            .unwrap();
        window.center().unwrap();
    }
}

// Where a translate window opens: "center" | "mouse" | "pre_state" (last position).
// Typed text and selected text / screenshots have their own setting; the old
// single `translate_window_position` is the fallback for selections.
fn translate_position_type(input: bool) -> String {
    let (key, default) = if input {
        ("translate_input_position", "center")
    } else {
        ("translate_select_position", "")
    };
    if let Some(v) = get(key) {
        if let Some(s) = v.as_str() {
            return s.to_string();
        }
    }
    if !input {
        if let Some(v) = get("translate_window_position") {
            if let Some(s) = v.as_str() {
                return s.to_string();
            }
        }
        return "mouse".to_string();
    }
    default.to_string()
}

fn translate_window(input: bool) -> Window {
    use mouse_position::mouse_position::{Mouse, Position};
    // Mouse physical position
    let mut mouse_position = match Mouse::get_mouse_position() {
        Mouse::Position { x, y } => Position { x, y },
        Mouse::Error => {
            warn!("Mouse position not found, using (0, 0) as default");
            Position { x: 0, y: 0 }
        }
    };
    let (window, exists) = build_window("translate", "Translate");
    if exists {
        return window;
    }
    window.set_skip_taskbar(true).unwrap();
    // Get Translate Window Size
    let width = match get("translate_window_width") {
        Some(v) => v.as_i64().unwrap(),
        None => {
            set("translate_window_width", 350);
            350
        }
    };
    let height = match get("translate_window_height") {
        Some(v) => v.as_i64().unwrap(),
        None => {
            set("translate_window_height", 420);
            420
        }
    };

    let monitor = window.current_monitor().unwrap().unwrap();
    let dpi = monitor.scale_factor();

    window
        .set_size(tauri::PhysicalSize::new(
            (width as f64) * dpi,
            (height as f64) * dpi,
        ))
        .unwrap();

    let position_type = translate_position_type(input);

    match position_type.as_str() {
        "center" => {
            window.center().unwrap();
        }
        "mouse" => {
            // Adjust window position
            let monitor_size = monitor.size();
            let monitor_size_width = monitor_size.width as f64;
            let monitor_size_height = monitor_size.height as f64;
            let monitor_position = monitor.position();
            let monitor_position_x = monitor_position.x as f64;
            let monitor_position_y = monitor_position.y as f64;

            if mouse_position.x as f64 + width as f64 * dpi
                > monitor_position_x + monitor_size_width
            {
                mouse_position.x -= (width as f64 * dpi) as i32;
                if (mouse_position.x as f64) < monitor_position_x {
                    mouse_position.x = monitor_position_x as i32;
                }
            }
            if mouse_position.y as f64 + height as f64 * dpi
                > monitor_position_y + monitor_size_height
            {
                mouse_position.y -= (height as f64 * dpi) as i32;
                if (mouse_position.y as f64) < monitor_position_y {
                    mouse_position.y = monitor_position_y as i32;
                }
            }

            window
                .set_position(tauri::PhysicalPosition::new(
                    mouse_position.x,
                    mouse_position.y,
                ))
                .unwrap();
        }
        _ => {
            let position_x = match get("translate_window_position_x") {
                Some(v) => v.as_i64().unwrap(),
                None => 0,
            };
            let position_y = match get("translate_window_position_y") {
                Some(v) => v.as_i64().unwrap(),
                None => 0,
            };
            window
                .set_position(tauri::PhysicalPosition::new(
                    (position_x as f64) * dpi,
                    (position_y as f64) * dpi,
                ))
                .unwrap();
        }
    }

    window
}

// AI button to turn on in the translate window for the next text (hotkey / selection toolbar)
static PENDING_MODE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_pending_mode(id: &str) {
    *PENDING_MODE.lock().unwrap() = id.to_string();
}

/// Read once by the translate window when it gets new text.
#[tauri::command]
pub fn take_translate_mode() -> String {
    std::mem::take(&mut *PENDING_MODE.lock().unwrap())
}

/// Translate the selection with an AI button on (its hotkey, action "popup").
pub fn selection_translate_mode(id: String) {
    set_pending_mode(&id);
    selection_translate();
}

pub fn selection_translate() {
    use selection::get_text;
    // Get Selected Text
    let text = get_text();
    if !text.trim().is_empty() {
        let app_handle = APP.get().unwrap();
        // Write into State
        let state: tauri::State<StringWrapper> = app_handle.state();
        state.0.lock().unwrap().replace_range(.., &text);
    }

    let window = translate_window(false);
    window.emit("new_text", text).unwrap();
}

pub fn input_translate() {
    let app_handle = APP.get().unwrap();
    // Clear State
    let state: tauri::State<StringWrapper> = app_handle.state();
    state
        .0
        .lock()
        .unwrap()
        .replace_range(.., "[INPUT_TRANSLATE]");
    let window = translate_window(true);
    // An already open window is moved too (a fresh one was placed by translate_window)
    if translate_position_type(true) == "center" {
        window.center().unwrap();
    }

    window.emit("new_text", "[INPUT_TRANSLATE]").unwrap();
}

pub fn text_translate(text: String) {
    let app_handle = APP.get().unwrap();
    // Clear State
    let state: tauri::State<StringWrapper> = app_handle.state();
    state.0.lock().unwrap().replace_range(.., &text);
    let window = translate_window(false);
    window.emit("new_text", text).unwrap();
}

pub fn image_translate() {
    let app_handle = APP.get().unwrap();
    let state: tauri::State<StringWrapper> = app_handle.state();
    state
        .0
        .lock()
        .unwrap()
        .replace_range(.., "[IMAGE_TRANSLATE]");
    let window = translate_window(false);
    window.emit("new_text", "[IMAGE_TRANSLATE]").unwrap();
}

pub fn recognize_window() {
    let (window, exists) = build_window("recognize", "Recognize");
    if exists {
        window.emit("new_image", "").unwrap();
        return;
    }
    let width = match get("recognize_window_width") {
        Some(v) => v.as_i64().unwrap(),
        None => {
            set("recognize_window_width", 800);
            800
        }
    };
    let height = match get("recognize_window_height") {
        Some(v) => v.as_i64().unwrap(),
        None => {
            set("recognize_window_height", 400);
            400
        }
    };
    let monitor = window.current_monitor().unwrap().unwrap();
    let dpi = monitor.scale_factor();
    window
        .set_size(tauri::PhysicalSize::new(
            (width as f64) * dpi,
            (height as f64) * dpi,
        ))
        .unwrap();
    window.center().unwrap();
    window.emit("new_image", "").unwrap();
}

// The screen is captured here, before the screenshot window exists: creating / focusing a
// window closes open menus and dropdowns, so they would be missing from the capture.
static PRECAPTURED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// true when the screens were already captured: the screenshot windows (one per monitor) then
/// skip their own capture.
#[tauri::command]
pub fn take_precapture() -> bool {
    PRECAPTURED.load(std::sync::atomic::Ordering::SeqCst)
}

// What to run after a region was picked ("success" from whichever screenshot window was used).
type ShotDone = Box<dyn FnOnce() + Send>;
static SHOT_DONE: std::sync::Mutex<Option<ShotDone>> = std::sync::Mutex::new(None);
static SHOT_LISTENER: std::sync::Once = std::sync::Once::new();

#[cfg(not(target_os = "macos"))]
fn on_shot_success(f: ShotDone) {
    *SHOT_DONE.lock().unwrap() = Some(f);
    SHOT_LISTENER.call_once(|| {
        APP.get().unwrap().listen_global("success", |_| {
            let f = SHOT_DONE.lock().unwrap().take();
            if let Some(f) = f {
                f();
            }
        });
    });
}

/// An extra full-screen screenshot window on another monitor ("screenshot_1", ...).
#[cfg(not(target_os = "macos"))]
fn extra_screenshot_window(label: &str, monitor: &Monitor) {
    let app_handle = APP.get().unwrap();
    if let Some(w) = app_handle.get_window(label) {
        let _ = w.close();
    }
    let Ok(window) = tauri::WindowBuilder::new(app_handle, label, tauri::WindowUrl::App("index.html".into()))
        .additional_browser_args("--disable-web-security")
        .title("Screenshot")
        .transparent(true)
        .decorations(false)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()
    else {
        return;
    };
    let _ = window.set_position(*monitor.position());
    let _ = window.set_fullscreen(true);
    let _ = window.set_always_on_top(true);
}

#[cfg(not(target_os = "macos"))]
fn screenshot_window() -> Window {
    let main_pos;
    {
        use mouse_position::mouse_position::{Mouse, Position};
        let pos = match Mouse::get_mouse_position() {
            Mouse::Position { x, y } => Position { x, y },
            Mouse::Error => Position { x: 0, y: 0 },
        };
        let monitor = get_current_monitor(pos.x, pos.y);
        crate::screenshot::capture_all();
        PRECAPTURED.store(true, std::sync::atomic::Ordering::SeqCst);
        // one window per monitor, so any screen can be captured without moving the mouse there
        main_pos = *monitor.position();
        if let Ok(monitors) = get_daemon_window().available_monitors() {
            let mut i = 0;
            for m in monitors.iter().filter(|m| *m.position() != main_pos) {
                i += 1;
                extra_screenshot_window(&format!("screenshot_{i}"), m);
            }
        }
    }
    let (window, _exists) = build_window("screenshot", "Screenshot");

    window.set_skip_taskbar(true).unwrap();
    #[cfg(target_os = "macos")]
    {
        let monitor = window.current_monitor().unwrap().unwrap();
        let size = monitor.size();
        window.set_decorations(false).unwrap();
        window.set_size(*size).unwrap();
    }

    #[cfg(not(target_os = "macos"))]
    {
        // physical position: the builder's logical one lands on the wrong screen with mixed DPI
        let _ = window.set_position(main_pos);
        window.set_fullscreen(true).unwrap();
    }

    window.set_always_on_top(true).unwrap();
    window
}

// What the screenshot window was opened for: "capture" (plain screenshot with the editor),
// "recognize", "translate", "ocr_copy", "ocr_translate_copy".
static SHOT_MODE: once_cell::sync::Lazy<std::sync::Mutex<String>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(String::from("recognize")));

fn set_shot_mode(mode: &str) {
    *SHOT_MODE.lock().unwrap() = mode.to_string();
}

#[tauri::command]
pub fn get_screenshot_mode() -> String {
    SHOT_MODE.lock().unwrap().clone()
}

/// Plain screenshot: select a region, then annotate / copy / save / OCR / translate it
/// in the screenshot window itself.
pub fn screen_capture() {
    #[cfg(not(target_os = "macos"))]
    {
        set_shot_mode("capture");
        let _ = screenshot_window();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/sbin/screencapture")
            .arg("-i")
            .arg("-c")
            .spawn();
    }
}

/// Called by the screenshot editor after it wrote pot_screenshot_cut.png.
#[tauri::command(async)]
pub fn screenshot_action(action: String) {
    match action.as_str() {
        "recognize" => recognize_window(),
        "translate" => image_translate(),
        "ocr_copy" | "ocr_translate_copy" => crate::sel_toolbar::hotkey_action(action),
        _ => {}
    }
}

pub fn ocr_recognize() {
    set_shot_mode("recognize");
    #[cfg(target_os = "macos")]
    {
        let app_handle = APP.get().unwrap();
        let mut app_cache_dir_path = cache_dir().expect("Get Cache Dir Failed");
        app_cache_dir_path.push(&app_handle.config().tauri.bundle.identifier);
        if !app_cache_dir_path.exists() {
            // 创建目录
            fs::create_dir_all(&app_cache_dir_path).expect("Create Cache Dir Failed");
        }
        app_cache_dir_path.push("pot_screenshot_cut.png");

        let path = app_cache_dir_path.to_string_lossy().replace("\\\\?\\", "");
        println!("Screenshot path: {}", path);
        if let Ok(_output) = std::process::Command::new("/usr/sbin/screencapture")
            .arg("-i")
            .arg("-r")
            .arg(path)
            .output()
        {
            recognize_window();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = screenshot_window();
        on_shot_success(Box::new(|| recognize_window()));
    }
}
pub fn ocr_translate() {
    set_shot_mode("translate");
    #[cfg(target_os = "macos")]
    {
        let app_handle = APP.get().unwrap();
        let mut app_cache_dir_path = cache_dir().expect("Get Cache Dir Failed");
        app_cache_dir_path.push(&app_handle.config().tauri.bundle.identifier);
        if !app_cache_dir_path.exists() {
            // 创建目录
            fs::create_dir_all(&app_cache_dir_path).expect("Create Cache Dir Failed");
        }
        app_cache_dir_path.push("pot_screenshot_cut.png");

        let path = app_cache_dir_path.to_string_lossy().replace("\\\\?\\", "");
        println!("Screenshot path: {}", path);
        if let Ok(_output) = std::process::Command::new("/usr/sbin/screencapture")
            .arg("-i")
            .arg("-r")
            .arg(path)
            .output()
        {
            image_translate();
            ();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = screenshot_window();
        on_shot_success(Box::new(|| image_translate()));
    }
}

/// Screenshot, then hand the image to the hidden toolbar webview, which runs OCR
/// (and translation) and puts the result on the clipboard, without any window.
pub fn ocr_to_clipboard(action: &'static str) {
    set_shot_mode(action);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = screenshot_window();
        on_shot_success(Box::new(move || crate::sel_toolbar::hotkey_action(action.to_string())));
    }
    #[cfg(target_os = "macos")]
    let _ = action;
}

#[tauri::command(async)]
pub fn updater_window() {
    let (window, _exists) = build_window("updater", "Updater");
    window
        .set_min_size(Some(tauri::LogicalSize::new(600, 400)))
        .unwrap();
    window.set_size(tauri::LogicalSize::new(600, 400)).unwrap();
    window.center().unwrap();
}

// ---------------------------------------------------------------------------
// Dictionary popup (look up the selected word, see src/window/Dict)
// ---------------------------------------------------------------------------
static DICT_TEXT: once_cell::sync::Lazy<std::sync::Mutex<String>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(String::new()));

#[tauri::command]
pub fn get_dict_text() -> String {
    DICT_TEXT.lock().unwrap().clone()
}

/// Open the dictionary popup next to the mouse for `text`.
pub fn dict_window(text: String) {
    use mouse_position::mouse_position::{Mouse, Position};
    *DICT_TEXT.lock().unwrap() = text.clone();
    let mouse = match Mouse::get_mouse_position() {
        Mouse::Position { x, y } => Position { x, y },
        Mouse::Error => Position { x: 0, y: 0 },
    };
    let (window, exists) = build_window("dict", "Dict");
    // The popup is hidden (not closed) when dismissed, so the dictionary stays loaded
    // in its page and the next lookup is instant: move it, then let the page show it.
    if !exists {
        window.set_skip_taskbar(true).unwrap();
    }
    let monitor = window.current_monitor().unwrap().unwrap();
    let dpi = monitor.scale_factor();
    // size the user last gave the popup (logical px, saved by the frontend)
    let saved = |k: &str, d: f64, min: f64| {
        crate::config::get(k)
            .and_then(|v| v.as_f64())
            .unwrap_or(d)
            .max(min)
    };
    let (w, h) = (
        saved("dict_window_w", 400.0, 300.0) * dpi,
        saved("dict_window_h", 440.0, 200.0) * dpi,
    );
    window.set_size(tauri::PhysicalSize::new(w, h)).unwrap();
    let mp = monitor.position();
    let ms = monitor.size();
    let mut x = mouse.x as f64 + 6.0 * dpi;
    let mut y = mouse.y as f64 + 18.0 * dpi;
    if x + w > mp.x as f64 + ms.width as f64 {
        x = mp.x as f64 + ms.width as f64 - w;
    }
    if y + h > mp.y as f64 + ms.height as f64 {
        // no room below: show above the cursor
        y = (mouse.y as f64 - h - 18.0 * dpi).max(mp.y as f64);
    }
    window
        .set_position(tauri::PhysicalPosition::new(x.max(mp.x as f64), y))
        .unwrap();
    if exists {
        window.emit("dict_text", text).unwrap();
    }
}

/// Hotkey / toolbar icon: open the dictionary popup with an empty search box to type a word.
pub fn dict_input() {
    dict_window(String::new());
}

/// Hotkey: look up the selected text in the dictionary.
pub fn selection_dictionary() {
    let text = selection::get_text();
    if !text.trim().is_empty() {
        dict_window(text);
    }
}
