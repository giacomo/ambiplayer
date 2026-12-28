//! Kleine Windows-Helfer.

use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_RAW_DPI};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, HWND_TOPMOST, MB_ICONERROR, MB_OK, MessageBoxW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub fn vlc_install_dir() -> Option<PathBuf> {
    let key = wide("SOFTWARE\\VideoLAN\\VLC");
    let value = wide("InstallDir");
    let mut buf = [0u16; 512];
    let mut size = size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

/// Hardware-Kennung des Bildschirms an einem Anschluss wie `\\.\DISPLAY1`.
pub fn monitor_id(device_name: &str) -> Option<String> {
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    let name = wide(device_name);
    let mut device: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
    device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
    let ok = unsafe {
        EnumDisplayDevicesW(name.as_ptr(), 0, &mut device, EDD_GET_DEVICE_INTERFACE_NAME)
    };
    let len = device.DeviceID.iter().position(|&c| c == 0).unwrap_or(0);
    (ok != 0 && len > 0).then(|| String::from_utf16_lossy(&device.DeviceID[..len]))
}

/// Sichtbare Fläche in Millimetern, wie der Bildschirm sie selbst angibt.
pub fn monitor_size_mm(hmonitor: isize, width_px: f32, height_px: f32) -> Option<(f32, f32)> {
    let (mut x, mut y) = (0u32, 0u32);
    let status = unsafe {
        GetDpiForMonitor(hmonitor as *mut std::ffi::c_void, MDT_RAW_DPI, &mut x, &mut y)
    };
    (status == 0 && x > 0 && y > 0)
        .then(|| (width_px / x as f32 * 25.4, height_px / y as f32 * 25.4))
}

/// Verhindert während der Wiedergabe Bildschirmschoner und Standby.
pub fn keep_awake(on: bool) {
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe { SetThreadExecutionState(flags) };
}

pub fn error_box(message: &str) {
    let text = wide(message);
    let title = wide("AmbiPlayer");
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR)
    };
}

/// Name des Ereignisses, mit dem ein zweiter Start den Fokus-Modus der laufenden Instanz schaltet.
const FOCUS_EVENT: &str = "Local\\AmbiPlayer.ToggleFocus";

/// Bittet eine laufende Instanz, den Fokus-Modus zu schalten. `false`, wenn keine läuft.
pub fn signal_focus() -> bool {
    let name = wide(FOCUS_EVENT);
    // SAFETY: `name` ist nullterminiert, der Griff wird nur hier benutzt und geschlossen.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if event.is_null() {
            return false;
        }
        let sent = SetEvent(event) != 0;
        CloseHandle(event);
        sent
    }
}

/// Ruft `toggle` auf, sobald ein weiterer Start darum bittet.
pub fn on_focus_request(toggle: impl Fn() + Send + 'static) {
    let name = wide(FOCUS_EVENT);
    // SAFETY: `name` ist nullterminiert; das Ereignis bleibt bis zum Programmende offen.
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if event.is_null() {
        return;
    }
    let event = event as usize;
    std::thread::spawn(move || {
        // SAFETY: der Griff wird nie geschlossen.
        while unsafe { WaitForSingleObject(event as _, INFINITE) } == WAIT_OBJECT_0 {
            toggle();
        }
    });
}

/// Holt ein Fenster wieder über die Taskleiste, ohne ihm die Tastatur zu geben.
pub fn keep_on_top(hwnd: isize) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: Windows prüft den Fenstergriff selbst.
    unsafe { SetWindowPos(hwnd as _, HWND_TOPMOST, 0, 0, 0, 0, flags) };
}

/// Das Fenster, das gerade die Tastatur hat, auch ein fremdes.
pub fn foreground_window() -> isize {
    // SAFETY: liefert nur einen Griff, auch null.
    unsafe { GetForegroundWindow() as isize }
}

/// Gibt `hwnd` die Tastatur zurück. Windows erlaubt das nur, solange wir sie gerade selbst haben.
pub fn give_focus(hwnd: isize) {
    if hwnd != 0 && hwnd != foreground_window() {
        // SAFETY: Windows prüft den Fenstergriff selbst.
        unsafe { SetForegroundWindow(hwnd as _) };
    }
}

/// Gibt Warnungen der Grafikbibliotheken auf stderr aus (z. B. `ambiplayer.exe 2> log.txt`).
pub struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }
    fn flush(&self) {}
}

/// Abstand der Ortszeit zu UTC in Sekunden, mit Sommerzeit.
pub fn utc_offset() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut zone: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `zone` ist ein gültiger Speicherplatz für die Antwort.
    let season = unsafe { GetTimeZoneInformation(&mut zone) };
    let extra = match season {
        2 => zone.DaylightBias,
        1 => zone.StandardBias,
        _ => 0,
    };
    -i64::from(zone.Bias + extra) * 60
}
