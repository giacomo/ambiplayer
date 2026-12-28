//! Symbol neben der Uhr: Ein Klick schaltet den Fokus-Modus, ein Rechtsklick zeigt ein Menü.

use std::cell::RefCell;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetSystemMetrics, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_CHECKED,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SM_CYSMICON, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

/// Nachricht, mit der Windows Klicks auf das Symbol meldet.
const CLICKED: u32 = WM_APP + 1;

#[derive(Clone, Copy)]
pub enum TrayEvent {
    ToggleFocus,
    Show,
    Quit,
}

#[derive(Clone, Copy)]
pub struct Labels {
    /// Erscheint, wenn die Maus über dem Symbol steht.
    pub tip: &'static str,
    pub focus: &'static str,
    pub show: &'static str,
    pub quit: &'static str,
}

struct State {
    handler: Box<dyn Fn(TrayEvent)>,
    labels: Labels,
    focus_on: bool,
    /// Während etwas läuft, gibt es den Fokus-Modus nicht.
    available: bool,
    /// Nach einem Doppelklick schaltet das zweite Loslassen nicht noch einmal.
    skip_release: bool,
    icon: HICON,
    /// Kommt, wenn der Explorer neu startet; dann muss das Symbol neu angelegt werden.
    taskbar_created: u32,
}

thread_local! {
    // Alles läuft auf dem Fensterthread, und es gibt nur ein Symbol.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub struct Tray {
    window: HWND,
}

impl Tray {
    pub fn new(labels: Labels, handler: impl Fn(TrayEvent) + 'static) -> Option<Self> {
        let class = wide("AmbiPlayer.Tray");
        // SAFETY: gewöhnliche Fensteraufrufe; alle Zeiger leben bis zum Ende des Aufrufs.
        let window = unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let mut definition: WNDCLASSW = std::mem::zeroed();
            definition.lpfnWndProc = Some(procedure);
            definition.hInstance = instance;
            definition.lpszClassName = class.as_ptr();
            RegisterClassW(&definition);
            // Nie sichtbar. Kein reines Nachrichtenfenster, sonst fehlt „TaskbarCreated“.
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                return None;
            }
            // Das Icon der EXE (Nummer 1, siehe build.rs) in der kleinen Größe.
            let icon = LoadImageW(
                instance,
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            );
            STATE.set(Some(State {
                handler: Box::new(handler),
                labels,
                focus_on: false,
                available: true,
                skip_release: false,
                icon,
                taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            }));
            window
        };
        if !notify(window, NIM_ADD) {
            eprintln!("tray icon not added");
        }
        Some(Self { window })
    }

    pub fn set_focus(&self, on: bool) {
        STATE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.focus_on = on;
            }
        });
    }

    pub fn set_available(&self, available: bool) {
        STATE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.available = available;
            }
        });
    }

    pub fn set_labels(&self, labels: Labels) {
        STATE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.labels = labels;
            }
        });
        notify(self.window, NIM_MODIFY);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        notify(self.window, NIM_DELETE);
        // SAFETY: das Fenster gehört diesem Thread.
        unsafe { DestroyWindow(self.window) };
        STATE.set(None);
    }
}

fn notify(window: HWND, message: u32) -> bool {
    STATE.with_borrow(|s| {
        let Some(s) = s else { return false };
        // SAFETY: eine genullte Struktur ist gültig, danach werden die Felder gesetzt.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = CLICKED;
        data.hIcon = s.icon;
        let tip = wide(s.labels.tip);
        let len = tip.len().min(data.szTip.len() - 1);
        data.szTip[..len].copy_from_slice(&tip[..len]);
        // SAFETY: `data` ist vollständig gefüllt.
        unsafe { Shell_NotifyIconW(message, &data) != 0 }
    })
}

fn emit(event: TrayEvent) {
    STATE.with_borrow(|s| {
        if let Some(s) = s {
            (s.handler)(event);
        }
    });
}

/// Zeigt das Menü am Mauszeiger und wartet auf die Wahl.
fn menu(window: HWND) {
    // Nichts geliehen halten: Während das Menü offen ist, kommen weitere Nachrichten an.
    let state = STATE.with_borrow(|s| s.as_ref().map(|s| (s.labels, s.focus_on, s.available)));
    let Some((labels, on, available)) = state else { return };
    // SAFETY: das Menü wird hier angelegt und wieder zerstört.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        let checked = if on { MF_CHECKED } else { 0 };
        let grayed = if available || on { 0 } else { MF_GRAYED };
        AppendMenuW(menu, MF_STRING | checked | grayed, 1, wide(labels.focus).as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, 2, wide(labels.show).as_ptr());
        AppendMenuW(menu, MF_STRING, 3, wide(labels.quit).as_ptr());
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Ohne Vordergrund schließt sich das Menü nicht beim Klick daneben.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, std::ptr::null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    match chosen {
        1 => emit(TrayEvent::ToggleFocus),
        2 => emit(TrayEvent::Show),
        3 => emit(TrayEvent::Quit),
        _ => {}
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == CLICKED {
        match lparam as u32 {
            WM_LBUTTONDBLCLK => STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.skip_release = true;
                }
            }),
            WM_LBUTTONUP => {
                let skip = STATE.with_borrow_mut(|s| {
                    s.as_mut().is_some_and(|s| std::mem::take(&mut s.skip_release))
                });
                if !skip {
                    emit(TrayEvent::ToggleFocus);
                }
            }
            WM_RBUTTONUP => menu(window),
            _ => {}
        }
        return 0;
    }
    let restarted = STATE
        .try_with(|s| s.borrow().as_ref().is_some_and(|s| s.taskbar_created == message))
        .unwrap_or(false);
    if restarted {
        notify(window, NIM_ADD);
    }
    // SAFETY: die Argumente kommen unverändert von Windows.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
