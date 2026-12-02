use std::{
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc},
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const CALLBACK: u32 = WM_APP + 1;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

pub struct Tray(usize, Option<thread::JoinHandle<()>>);

static APP: OnceLock<crate::store::App> = OnceLock::new();

pub fn start(app: crate::store::App) -> Option<Tray> {
    APP.set(app).ok()?;
    let (ready, receiver) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("discord-tray".into())
        .spawn(move || unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: w!("PandoraDiscordTray"),
                lpfnWndProc: Some(dispatch),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return;
            }
            let hwnd = CreateWindowExW(
                0,
                class.lpszClassName,
                w!("Baguette"),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return;
            }
            // The single 32px ICO resource follows the header and directory entry.
            let pixels = &include_bytes!("../assets/tray-head.ico")[22..];
            let icon =
                CreateIconFromResourceEx(pixels.as_ptr(), pixels.len() as u32, 1, 0x30000, 0, 0, 0);
            if icon.is_null() {
                DestroyWindow(hwnd);
                return;
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, icon as isize);
            TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
            register(hwnd);
            if ready.send(hwnd as usize).is_err() {
                DestroyWindow(hwnd);
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok()?;
    Some(Tray(receiver.recv().ok()?, Some(worker)))
}

fn notification(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn register(hwnd: HWND) {
    unsafe {
        let mut data = notification(hwnd);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HICON;
        for (slot, unit) in data
            .szTip
            .iter_mut()
            .zip("Baguette · Ouvrir la console".encode_utf16())
        {
            *slot = unit;
        }
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 || Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
            KillTimer(hwnd, 1);
        } else {
            SetTimer(hwnd, 1, 5000, None);
        }
    }
}

unsafe extern "system" fn dispatch(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            CALLBACK if wp == 1 && lp as u32 == WM_LBUTTONUP => {
                let url: Vec<u16> = format!("http://{}/", crate::host())
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                ShellExecuteW(
                    hwnd,
                    w!("open"),
                    url.as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
            }
            CALLBACK if wp == 1 && lp as u32 == WM_RBUTTONUP => {
                let menu=CreatePopupMenu();
                let mut point=Default::default();
                if !menu.is_null() {
                    AppendMenuW(menu,MF_STRING,1,w!("Ouvrir la console"));
                    AppendMenuW(menu,MF_STRING,2,w!("Redémarrer"));
                    AppendMenuW(menu,MF_SEPARATOR,0,null());
                    AppendMenuW(menu,MF_STRING,3,w!("Quitter"));
                    GetCursorPos(&mut point);
                    SetForegroundWindow(hwnd);
                    let command=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_RIGHTBUTTON,point.x,point.y,0,hwnd,null());
                    DestroyMenu(menu);
                    PostMessageW(hwnd,WM_NULL,0,0);
                    match command {
                        1 => {PostMessageW(hwnd,CALLBACK,1,WM_LBUTTONUP as isize);}
                        2 => {if let Some(app)=APP.get(){if crate::restart::request(app).is_err(){MessageBoxW(hwnd,w!("Le redémarrage a échoué."),w!("Baguette"),MB_ICONERROR);}}}
                        3 => {if let Some(app)=APP.get(){app.restart.send_replace(true);}}
                        _ => {}
                    }
                }
            }
            WM_TIMER if wp == 1 => register(hwnd),
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &notification(hwnd));
                let icon = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HICON;
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                PostQuitMessage(0);
            }
            n if n != 0 && Some(&n) == TASKBAR_CREATED.get() => register(hwnd),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.0 as HWND, WM_CLOSE, 0, 0);
        }
        if let Some(worker) = self.1.take() {
            let _ = worker.join();
        }
    }
}
