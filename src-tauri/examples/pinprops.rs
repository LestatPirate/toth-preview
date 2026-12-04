// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Diagnóstico (Windows): mostra a identidade que a janela do Toth dá à barra de tarefas e a dos atalhos (.lnk)
//! passados como argumentos. `cargo run --example pinprops -- "C:\caminho\Toth Preview.lnk"`

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand, PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreForWindow, SHGetPropertyStoreFromParsingName};
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::{HSTRING, w};

    let keys: [(&str, PROPERTYKEY); 4] = [
        ("ID", PKEY_AppUserModel_ID),
        ("RelaunchCommand", PKEY_AppUserModel_RelaunchCommand),
        ("RelaunchDisplayName", PKEY_AppUserModel_RelaunchDisplayNameResource),
        ("RelaunchIcon", PKEY_AppUserModel_RelaunchIconResource),
    ];
    let dump = |store: &IPropertyStore| {
        for (name, key) in &keys {
            match unsafe { store.GetValue(key) } {
                Ok(v) => println!("  {name} = {v}"),
                Err(e) => println!("  {name}: erro {e}"),
            }
        }
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        match FindWindowW(None, w!("Toth Preview")) {
            Ok(hwnd) => {
                println!("janela {:?}", hwnd.0);
                match SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) {
                    Ok(store) => dump(&store),
                    Err(e) => println!("  sem propriedades: {e}"),
                }
            }
            Err(e) => println!("janela não encontrada: {e}"),
        }
        for path in std::env::args().skip(1) {
            println!("{path}");
            match SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(path.as_str()), None::<&windows::Win32::System::Com::IBindCtx>, GPS_DEFAULT) {
                Ok(store) => dump(&store),
                Err(e) => println!("  erro {e}"),
            }
        }
    }
}
