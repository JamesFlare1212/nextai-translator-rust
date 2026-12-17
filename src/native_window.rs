use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED, WM_NCDESTROY, WM_SIZE,
        },
    },
};

pub fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn install_restore_fix(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        // Installed on the window's UI thread. The subclass data is a per-window flag.
        if unsafe { SetWindowSubclass(hwnd, Some(restore_proc), 0, 0) } == 0 {
            tracing::warn!("Could not install the GPUI window restore workaround");
        }
    }
}

// gpui_platform_windows 0.3.0's handle_size_msg restores the frame callback
// but skips resizing the D3D11 swap chain on the first WM_SIZE after minimize.
// Remove this workaround when GPUI handles that resize itself.
unsafe extern "system" fn restore_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    minimized: usize,
) -> LRESULT {
    // SAFETY: comctl32 invokes this on the owning thread for this HWND and subclass ID.
    unsafe {
        match (msg, wparam as u32) {
            (WM_NCDESTROY, _) => {
                RemoveWindowSubclass(hwnd, Some(restore_proc), id);
            }
            (WM_SIZE, SIZE_MINIMIZED) => {
                // A second minimize would overwrite GPUI's saved frame callback with None.
                if minimized != 0 {
                    return 0;
                }
                SetWindowSubclass(hwnd, Some(restore_proc), id, 1);
            }
            (WM_SIZE, SIZE_RESTORED | SIZE_MAXIMIZED) if minimized != 0 => {
                SetWindowSubclass(hwnd, Some(restore_proc), id, 0);
                // Forward once to resume frames, then again below to apply the actual
                // client size. Posting a delayed WM_SIZE could replay stale dimensions.
                DefSubclassProc(hwnd, msg, wparam, lparam);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, ptr};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, SendMessageW,
    };

    thread_local! {
        static SIZES: RefCell<Vec<(u32, LPARAM)>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "system" fn record_size(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if msg == WM_SIZE {
            SIZES.with_borrow_mut(|sizes| sizes.push((wparam as u32, lparam)));
            return 0;
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    #[test]
    fn forwards_only_the_first_size_after_minimize_twice() {
        let initial = (SIZE_RESTORED, 810 | (1050 << 16));
        let minimized = (SIZE_MINIMIZED, 0);
        let wider = (SIZE_RESTORED, 1027 | (1050 << 16));
        let maximized = (SIZE_MAXIMIZED, 3840 | (2088 << 16));
        // A message-only HWND exercises the real subclass chain without a desktop or GPU.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            assert!(!hwnd.is_null());
            assert_ne!(SetWindowSubclass(hwnd, Some(record_size), 0, 0), 0);
            assert_ne!(SetWindowSubclass(hwnd, Some(restore_proc), 0, 0), 0);
            for (kind, size) in [
                initial, minimized, minimized, wider, initial, minimized, maximized,
            ] {
                SendMessageW(hwnd, WM_SIZE, kind as WPARAM, size);
            }
            DestroyWindow(hwnd);
        }
        assert_eq!(
            SIZES.take(),
            [
                initial, minimized, wider, wider, initial, minimized, maximized, maximized
            ]
        );
    }
}
