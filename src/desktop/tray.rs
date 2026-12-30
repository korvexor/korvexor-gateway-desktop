use crate::ui::i18n::Locale;
use std::sync::mpsc;

pub const TRAY_TOOLTIP: &str = "Korvexor Gateway";
pub const MENU_ID_SHOW: &str = "tray.show";
pub const MENU_ID_REFRESH: &str = "tray.refresh";
pub const MENU_ID_CHECK_UPDATE: &str = "tray.check_update";
pub const MENU_ID_QUIT: &str = "tray.quit";

#[cfg(any(windows, target_os = "macos"))]
const TRAY_LOGO_PNG: &[u8] = include_bytes!("../../icons/gateway-logo.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    RefreshNow,
    CheckUpdate,
    Quit,
}

pub fn menu_action_from_id(id: &str) -> Option<TrayAction> {
    match id {
        MENU_ID_SHOW => Some(TrayAction::ShowWindow),
        MENU_ID_REFRESH => Some(TrayAction::RefreshNow),
        MENU_ID_CHECK_UPDATE => Some(TrayAction::CheckUpdate),
        MENU_ID_QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn decode_logo_rgba() -> Result<(Vec<u8>, u32, u32), String> {
    let rgba = image::load_from_memory_with_format(TRAY_LOGO_PNG, image::ImageFormat::Png)
        .map_err(|_| "无法解码托盘图标资源".to_string())?
        .to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("托盘图标尺寸无效".into());
    }
    Ok((rgba.into_raw(), width, height))
}

#[cfg(any(windows, target_os = "macos"))]
fn action_from_tray_event(event: &tray_icon::TrayIconEvent) -> Option<TrayAction> {
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
    match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
        | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => Some(TrayAction::ShowWindow),
        _ => None,
    }
}

#[cfg(windows)]
mod win32_wake {
    const SW_SHOW: i32 = 5;
    const SW_SHOWNA: i32 = 8;
    const SW_RESTORE: i32 = 9;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindow(hwnd: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
        fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }

    fn is_current_process_window(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            let mut pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, &mut pid);
            pid == std::process::id()
        }
    }

    pub fn reveal_and_focus(hwnd: isize) {
        if !is_current_process_window(hwnd) {
            return;
        }
        // SAFETY: `hwnd` was just verified via `IsWindow` and `GetWindowThreadProcessId`
        // to belong to the current process.
        unsafe {
            if IsIconic(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    pub fn wake_hidden_for_update(hwnd: isize) {
        if !is_current_process_window(hwnd) {
            return;
        }
        // SAFETY: On Windows, `RedrawWindow` / `WM_PAINT` is suppressed while a window is
        // hidden (`SW_HIDE`). Briefly showing without activating guarantees `eframe::App::update`
        // runs immediately to process `Quit` / `RefreshNow` actions.
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                let _ = ShowWindow(hwnd, SW_SHOWNA);
            }
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod platform {
    use super::*;
    use std::sync::{Arc, Mutex, OnceLock};
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

    struct TraySink {
        tx: mpsc::Sender<TrayAction>,
        ctx: egui::Context,
        #[cfg(windows)]
        hwnd: Option<isize>,
    }

    static TRAY_SINK: OnceLock<Mutex<Option<TraySink>>> = OnceLock::new();
    static HANDLERS_INSTALLED: OnceLock<()> = OnceLock::new();

    fn sink_slot() -> &'static Mutex<Option<TraySink>> {
        TRAY_SINK.get_or_init(|| Mutex::new(None))
    }

    fn dispatch_action(action: TrayAction) {
        let Ok(guard) = sink_slot().lock() else {
            return;
        };
        let Some(sink) = guard.as_ref() else {
            return;
        };
        let _ = sink.tx.send(action);
        #[cfg(windows)]
        if let Some(hwnd) = sink.hwnd {
            match action {
                TrayAction::ShowWindow | TrayAction::CheckUpdate => {
                    win32_wake::reveal_and_focus(hwnd);
                }
                TrayAction::Quit => {
                    win32_wake::wake_hidden_for_update(hwnd);
                }
                TrayAction::RefreshNow => {
                    // Refresh stays non-intrusive; wake repaint if visible.
                }
            }
        }
        sink.ctx.request_repaint();
    }

    fn install_global_handlers() {
        HANDLERS_INSTALLED.get_or_init(|| {
            TrayIconEvent::set_event_handler(Some(|event| {
                if let Some(action) = action_from_tray_event(&event) {
                    dispatch_action(action);
                }
            }));
            MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
                if let Some(action) = menu_action_from_id(event.id.as_ref()) {
                    dispatch_action(action);
                }
            })));
        });
    }

    fn tray_labels(locale: Locale) -> (&'static str, &'static str, &'static str, &'static str) {
        (
            locale.t("显示主窗口", "Show Window"),
            locale.t("立即检测状态", "Refresh Status"),
            locale.t("检查更新", "Check for Updates"),
            locale.t("退出", "Quit"),
        )
    }

    pub struct SystemTray {
        _tray: TrayIcon,
        _menu: Menu,
        item_show: MenuItem,
        item_refresh: MenuItem,
        item_update: MenuItem,
        item_quit: MenuItem,
        rx: mpsc::Receiver<TrayAction>,
    }

    impl SystemTray {
        pub fn new(
            ctx: egui::Context,
            win32_hwnd: Option<isize>,
            locale: Locale,
        ) -> Result<Self, String> {
            #[cfg(not(windows))]
            let _ = win32_hwnd;

            let (rgba, width, height) = decode_logo_rgba()?;
            let icon = Icon::from_rgba(rgba, width, height)
                .map_err(|_| "无法初始化系统托盘图标".to_string())?;

            let (label_show, label_refresh, label_update, label_quit) = tray_labels(locale);
            let menu = Menu::new();
            let item_show = MenuItem::with_id(MenuId::new(MENU_ID_SHOW), label_show, true, None);
            let item_refresh =
                MenuItem::with_id(MenuId::new(MENU_ID_REFRESH), label_refresh, true, None);
            let item_update =
                MenuItem::with_id(MenuId::new(MENU_ID_CHECK_UPDATE), label_update, true, None);
            let separator = PredefinedMenuItem::separator();
            let item_quit = MenuItem::with_id(MenuId::new(MENU_ID_QUIT), label_quit, true, None);

            menu.append_items(&[&item_show, &item_refresh, &item_update, &separator, &item_quit])
                .map_err(|_| "无法构建系统托盘菜单".to_string())?;

            let (tx, rx) = mpsc::channel();
            install_global_handlers();
            if let Ok(mut slot) = sink_slot().lock() {
                *slot = Some(TraySink {
                    tx,
                    ctx,
                    #[cfg(windows)]
                    hwnd: win32_hwnd,
                });
            }

            let tray = TrayIconBuilder::new()
                .with_tooltip(TRAY_TOOLTIP)
                .with_menu(Box::new(menu.clone()))
                .with_icon(icon)
                .with_menu_on_left_click(false)
                .build()
                .map_err(|_| {
                    if let Ok(mut slot) = sink_slot().lock() {
                        *slot = None;
                    }
                    "无法创建系统托盘图标".to_string()
                })?;

            Ok(Self {
                _tray: tray,
                _menu: menu,
                item_show,
                item_refresh,
                item_update,
                item_quit,
                rx,
            })
        }

        pub fn set_locale(&mut self, locale: Locale) {
            let (label_show, label_refresh, label_update, label_quit) = tray_labels(locale);
            self.item_show.set_text(label_show);
            self.item_refresh.set_text(label_refresh);
            self.item_update.set_text(label_update);
            self.item_quit.set_text(label_quit);
        }

        pub fn poll_actions(&self) -> Vec<TrayAction> {
            let mut actions = Vec::new();
            while let Ok(action) = self.rx.try_recv() {
                actions.push(action);
            }
            actions
        }
    }

    impl Drop for SystemTray {
        fn drop(&mut self) {
            if let Ok(mut slot) = sink_slot().lock() {
                *slot = None;
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;

    pub struct SystemTray {
        _rx: mpsc::Receiver<TrayAction>,
    }

    impl SystemTray {
        pub fn new(
            _ctx: egui::Context,
            _win32_hwnd: Option<isize>,
            _locale: Locale,
        ) -> Result<Self, String> {
            Err("当前平台暂未启用系统托盘".into())
        }

        pub fn set_locale(&mut self, _locale: Locale) {}

        pub fn poll_actions(&self) -> Vec<TrayAction> {
            Vec::new()
        }
    }
}

pub use platform::SystemTray;

/// Brings the desktop window back to the foreground on Windows (e.g. after browser OAuth callback).
pub fn focus_window(hwnd: Option<isize>) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd {
        win32_wake::reveal_and_focus(hwnd);
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Extracts the Win32 `HWND` from an `eframe::CreationContext` when running on Windows.
pub fn extract_win32_hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    #[cfg(windows)]
    {
        use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cc;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_action_mapping_covers_all_tray_items() {
        assert_eq!(menu_action_from_id(MENU_ID_SHOW), Some(TrayAction::ShowWindow));
        assert_eq!(
            menu_action_from_id(MENU_ID_REFRESH),
            Some(TrayAction::RefreshNow)
        );
        assert_eq!(
            menu_action_from_id(MENU_ID_CHECK_UPDATE),
            Some(TrayAction::CheckUpdate)
        );
        assert_eq!(menu_action_from_id(MENU_ID_QUIT), Some(TrayAction::Quit));
        assert_eq!(menu_action_from_id("tray.unknown"), None);
        assert_eq!(menu_action_from_id(""), None);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn embedded_tray_icon_decodes_to_valid_rgba() {
        let (rgba, width, height) = decode_logo_rgba().expect("embedded logo must decode");
        assert!(width > 0 && height > 0);
        assert_eq!(rgba.len(), (width * height * 4) as usize);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn tray_click_mapping_only_triggers_on_left_up_or_left_double_click() {
        use tray_icon::{MouseButton, MouseButtonState, Rect, TrayIconEvent, TrayIconId, dpi};

        let left_up = TrayIconEvent::Click {
            id: TrayIconId::new("test"),
            position: dpi::PhysicalPosition::default(),
            rect: Rect::default(),
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            activation_token: None,
        };
        assert_eq!(action_from_tray_event(&left_up), Some(TrayAction::ShowWindow));

        let left_down = TrayIconEvent::Click {
            id: TrayIconId::new("test"),
            position: dpi::PhysicalPosition::default(),
            rect: Rect::default(),
            button: MouseButton::Left,
            button_state: MouseButtonState::Down,
            activation_token: None,
        };
        assert_eq!(action_from_tray_event(&left_down), None);

        let right_up = TrayIconEvent::Click {
            id: TrayIconId::new("test"),
            position: dpi::PhysicalPosition::default(),
            rect: Rect::default(),
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            activation_token: None,
        };
        assert_eq!(action_from_tray_event(&right_up), None);

        let double_click = TrayIconEvent::DoubleClick {
            id: TrayIconId::new("test"),
            position: dpi::PhysicalPosition::default(),
            rect: Rect::default(),
            button: MouseButton::Left,
        };
        assert_eq!(
            action_from_tray_event(&double_click),
            Some(TrayAction::ShowWindow)
        );
    }
}
