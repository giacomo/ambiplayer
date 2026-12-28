//! Eintrag im Rechtsklick-Menü des Symbols in der Taskleiste (Windows: „Sprungliste“).
//! Windows startet dafür die EXE mit einem Argument; die laufende Instanz erfährt davon
//! über `platform::signal_focus`.

use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
use windows::core::{HSTRING, Interface, Result};

/// Setzt den einzigen Eintrag des Menüs: `title` startet dieses Programm mit `argument`.
pub fn set_task(title: &str, argument: &str) {
    if let Err(e) = write_list(title, argument) {
        eprintln!("taskbar menu not set: {e}");
    }
}

fn write_list(title: &str, argument: &str) -> Result<()> {
    let Ok(exe) = std::env::current_exe() else { return Ok(()) };
    let exe = HSTRING::from(exe.as_os_str());
    // SAFETY: gewöhnliche COM-Aufrufe auf dem Fensterthread; alle Zeiger leben lange genug.
    unsafe {
        // Meist hat winit COM schon eingerichtet, dann ändert sich nichts.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut slots = 0;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;

        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&exe)?;
        link.SetArguments(&HSTRING::from(argument))?;
        link.SetIconLocation(&exe, 0)?;
        let properties: IPropertyStore = link.cast()?;
        properties.SetValue(&PKEY_Title, &PROPVARIANT::from(title))?;
        properties.Commit()?;

        let tasks: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        tasks.AddObject(&link)?;
        list.AddUserTasks(&tasks)?;
        list.CommitList()
    }
}
