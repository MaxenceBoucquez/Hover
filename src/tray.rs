use std::{
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows_sys::{
    Win32::{
        Foundation::*,
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        System::Registry::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const EVENT: u32 = WM_APP + 178;
const KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("Hover");
static RESTART: AtomicU32 = AtomicU32::new(0);

fn packaged() -> bool {
    let mut len = 0;
    unsafe { GetCurrentPackageFullName(&mut len, null_mut()) == ERROR_INSUFFICIENT_BUFFER }
}
fn startup(change: Option<bool>) -> Result<bool, ()> {
    if packaged() {
        let task = StartupTask::GetAsync(&windows::core::HSTRING::from("HoverStartup"))
            .map_err(|_| ())?
            .join()
            .map_err(|_| ())?;
        if let Some(enable) = change {
            if enable {
                task.RequestEnableAsync()
                    .map_err(|_| ())?
                    .join()
                    .map_err(|_| ())?;
            } else {
                task.Disable().map_err(|_| ())?;
            }
        }
        let state = task.State().map_err(|_| ())?;
        let enabled = matches!(
            state,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        );
        return if change.is_some_and(|wanted| wanted != enabled) {
            Err(())
        } else {
            Ok(enabled)
        };
    }
    let path = std::env::current_exe().map_err(|_| ())?;
    let cmd: Vec<u16> = std::iter::once(34)
        .chain(path.as_os_str().encode_wide())
        .chain([34, 0])
        .collect();
    unsafe {
        let mut buf = vec![0u16; 32768];
        let mut bytes = (buf.len() * 2) as u32;
        let result = RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        );
        if result != ERROR_FILE_NOT_FOUND && result != ERROR_SUCCESS {
            return Err(());
        }
        let enabled =
            result == ERROR_SUCCESS && buf.get(..bytes as usize / 2) == Some(cmd.as_slice());
        match change {
            None => Ok(enabled),
            Some(true)
                if cmd.len() <= 260
                    && RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        KEY,
                        NAME,
                        REG_SZ,
                        cmd.as_ptr().cast(),
                        (cmd.len() * 2) as u32,
                    ) == 0 =>
            {
                Ok(true)
            }
            Some(false) if enabled && RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) == 0 => {
                Ok(false)
            }
            _ => Err(()),
        }
    }
}

fn data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: EVENT,
        hIcon: icon,
        ..Default::default()
    };
    for (out, ch) in d.szTip.iter_mut().zip("Hover".encode_utf16()) {
        *out = ch;
    }
    d
}
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

thread_local! {
    static SHOW_REQUEST: std::cell::OnceCell<OwnedHandle> = const { std::cell::OnceCell::new() };
}

// An auto-reset event also retains a launch that arrives before the HWND exists.
pub fn claim_instance() -> std::io::Result<bool> {
    unsafe {
        let handle = CreateEventW(null(), 0, 0, w!("Local\\com.maxenceboucquez.Hover.Show"));
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let event = OwnedHandle::from_raw_handle(handle);
        if existing {
            if SetEvent(handle) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            return Ok(false);
        }
        SHOW_REQUEST.with(|slot| slot.set(event).unwrap());
        Ok(true)
    }
}

pub fn check_relaunch(hwnd: HWND) {
    SHOW_REQUEST.with(|slot| unsafe {
        if let Some(event) = slot.get()
            && WaitForSingleObject(event.as_raw_handle(), 0) == WAIT_OBJECT_0
        {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    });
}

fn toggle(hwnd: HWND) {
    unsafe {
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
        } else {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}
fn menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let enabled = startup(None);
        AppendMenuW(
            menu,
            MF_STRING,
            1,
            if IsWindowVisible(hwnd) != 0 {
                w!("Masquer le lecteur")
            } else {
                w!("Afficher le lecteur")
            },
        );
        let state = match enabled {
            Ok(true) => MF_CHECKED,
            Ok(false) => MF_UNCHECKED,
            Err(_) => MF_GRAYED,
        };
        AppendMenuW(menu, MF_STRING | state, 2, w!("Lancer au démarrage"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 3, w!("Quitter Hover"));
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        // A visible foreground owner lets Windows dismiss the popup on an outside click.
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            null(),
            WS_POPUP,
            cursor.x,
            cursor.y,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        let target = if owner.is_null() {
            hwnd
        } else {
            ShowWindow(owner, SW_SHOWNOACTIVATE);
            owner
        };
        SetForegroundWindow(target);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            cursor.x,
            cursor.y,
            0,
            target,
            null(),
        );
        DestroyMenu(menu);
        if !owner.is_null() {
            DestroyWindow(owner);
        }
        match id {
            1 => toggle(hwnd),
            2 => {
                if startup(Some(!enabled.unwrap_or(false))).is_err() {
                    MessageBoxW(
                        null_mut(),
                        w!("Vérifie les autorisations dans Paramètres > Applications > Démarrage."),
                        NAME,
                        MB_ICONWARNING,
                    );
                }
            }
            3 => {
                let _ = slint::quit_event_loop();
            }
            _ => {}
        }
    }
}
pub fn frameless(style: u32) -> u32 {
    (style | WS_POPUP)
        & !(WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    icon: usize,
) -> LRESULT {
    unsafe {
        // Preserve the borderless style if the toolkit reapplies its flags.
        if msg == WM_STYLECHANGING && wp as i32 == GWL_STYLE && lp != 0 {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            let styles = &mut *(lp as *mut STYLESTRUCT);
            styles.styleNew = frameless(styles.styleNew);
            return result;
        }
        if msg == WM_NCPAINT {
            return 0;
        }
        // Never let Windows paint an inactive native caption or border.
        if msg == WM_NCACTIVATE {
            return 1;
        }
        if msg == WM_NCCALCSIZE {
            return 0;
        }
        if msg == EVENT {
            match lp as u32 {
                WM_LBUTTONUP => toggle(hwnd),
                WM_RBUTTONUP => menu(hwnd),
                _ => {}
            }
            return 0;
        }
        if msg != 0 && msg == RESTART.load(Ordering::Relaxed) {
            Shell_NotifyIconW(NIM_ADD, &data(hwnd, icon as HICON));
        }
        if msg == WM_NCDESTROY {
            Shell_NotifyIconW(NIM_DELETE, &data(hwnd, icon as HICON));
            RemoveWindowSubclass(hwnd, Some(callback), id);
            DestroyIcon(icon as HICON);
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}
pub fn install(hwnd: HWND, smoke: bool) {
    let bytes = include_bytes!("../packaging/Assets/Icon32.png");
    unsafe {
        let icon = CreateIconFromResourceEx(
            bytes.as_ptr(),
            bytes.len() as u32,
            1,
            0x30000,
            32,
            32,
            LR_DEFAULTCOLOR,
        );
        if icon.is_null() || SetWindowSubclass(hwnd, Some(callback), 1, icon as usize) == 0 {
            if !icon.is_null() {
                DestroyIcon(icon);
            }
            if smoke {
                panic!("tray initialization failed")
            }
            return;
        }
        RESTART.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        let added = Shell_NotifyIconW(NIM_ADD, &data(hwnd, icon));
        if smoke {
            assert_ne!(added, 0);
            let visible = IsWindowVisible(hwnd);
            SendMessageW(hwnd, EVENT, 1, WM_LBUTTONUP as isize);
            assert_ne!(visible, IsWindowVisible(hwnd));
            SendMessageW(hwnd, EVENT, 1, WM_LBUTTONUP as isize);
            assert_eq!(visible, IsWindowVisible(hwnd));
            assert!(startup(None).is_ok());
        }
    }
}
