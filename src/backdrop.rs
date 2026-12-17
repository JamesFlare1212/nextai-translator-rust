use crate::native_window::hwnd;
use gpui_kit::{Window, WindowBackgroundAppearance};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
    },
};

pub const GPUI_COMPOSITED_BACKGROUND: WindowBackgroundAppearance =
    WindowBackgroundAppearance::MicaBackdrop;

fn set_attribute(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: i32) -> bool {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            (&raw const value).cast(),
            size_of_val(&value) as u32,
        ) >= 0
    }
}

pub fn enable_acrylic(window: &mut Window) -> bool {
    if let Some(hwnd) = hwnd(window) {
        if set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW) {
            return true;
        }
        set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
    }
    window.set_background_appearance(WindowBackgroundAppearance::Opaque);
    false
}

pub fn set_dark_mode(window: &Window, dark: bool) {
    if let Some(hwnd) = hwnd(window) {
        set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
    }
}
