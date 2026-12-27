//! Windows only: Snack's app identity, toasts and opening links, through
//! Microsoft's `windows` crate. No helper programs are started.
//!
//! A desktop app's toasts carry the name and icon of the Start menu shortcut
//! with the app's ID; installers (Squirrel for Slack and Discord) create one.
//! Snack has no installer, so it keeps its own shortcut current at startup.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use windows::core::{HSTRING, Interface, Result};
#[cfg(not(test))]
use windows::Data::Xml::Dom::XmlDocument;
#[cfg(not(test))]
use windows::Foundation::TypedEventHandler;
use windows::Foundation::Uri;
use windows::System::Launcher;
#[cfg(not(test))]
use windows::UI::Notifications::ToastNotificationManager;
use windows::UI::Notifications::ToastNotification;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SHStrDupW,
    SetCurrentProcessExplicitAppUserModelID, ShellLink,
};

/// Snack's AppUserModelID: groups its taskbar button and names its toasts.
const APP_ID: &str = "org.snack.snack";
const SHORTCUT_NAME: &str = "Snack.lnk";
/// Toasts kept alive so a click on one still reports to Snack.
#[cfg(not(test))]
const KEPT_TOASTS: usize = 32;

/// Takes on Snack's app ID and, off the UI thread, keeps the Start menu
/// shortcut that carries it pointing at this executable. Call before any
/// window opens.
pub fn start()
{
    if let Err(error) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) } {
        log::warn!("Could not set the app ID: {error}");
    }
    let spawned = std::thread::Builder::new().name("snack-shortcut".into()).spawn(|| {
        let _com = Com::init();
        match update_shortcut() {
            Ok(true) => log::info!("Updated the Start menu shortcut that names Snack's notifications"),
            Ok(false) => log::debug!("Start menu shortcut is current"),
            Err(error) => log::warn!("Could not update the Start menu shortcut; notifications may not show: {error}"),
        }
    });
    if let Err(error) = spawned { log::warn!("Could not start the shortcut thread: {error}"); }
}

/// Opens a console window for the terminal interface. Snack is built as a
/// windowed program, which starts without one, and the shell that started it
/// does not wait for it, so the two cannot share a console.
pub fn open_console() -> std::result::Result<(), String>
{
    unsafe { windows::Win32::System::Console::AllocConsole() }.map_err(|error| format!("Could not open a console window: {error}"))
}

/// COM for the calling thread, released when dropped.
struct Com(bool);

impl Com
{
    fn init() -> Self { Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok()) }
}

impl Drop for Com
{
    fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } }
}

/// Writes the shortcut unless it already points here with Snack's app ID.
/// Returns whether it was written.
fn update_shortcut() -> std::result::Result<bool, String>
{
    let exe = std::env::current_exe().map_err(|error| format!("locating Snack: {error}"))?;
    let path = programs_folder().map_err(|error| format!("locating the Start menu: {error}"))?.join(SHORTCUT_NAME);
    if shortcut_is_current(&path, &exe) { return Ok(false); }
    write_shortcut(&path, &exe).map_err(|error| format!("writing {}: {error}", path.display()))?;
    Ok(true)
}

/// The user's Start menu Programs folder.
fn programs_folder() -> Result<PathBuf>
{
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
        let path = String::from_utf16_lossy(folder.as_wide());
        CoTaskMemFree(Some(folder.0 as *const _));
        Ok(PathBuf::from(path))
    }
}

fn shortcut_is_current(path: &Path, exe: &Path) -> bool
{
    if !path.exists() { return false; }
    let check = || -> Result<bool> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&HSTRING::from(path), STGM_READ)?;
            let mut target = vec![0u16; 32768];
            link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
            let end = target.iter().position(|&unit| unit == 0).unwrap_or(target.len());
            let target = String::from_utf16_lossy(&target[..end]);
            // Windows paths are case-insensitive.
            if target.to_lowercase() != exe.to_string_lossy().to_lowercase() { return Ok(false); }
            let mut value = link.cast::<IPropertyStore>()?.GetValue(&PKEY_AppUserModel_ID)?;
            let id = PropVariantToStringAlloc(&value);
            let _ = PropVariantClear(&mut value);
            let id = id?;
            let matches = String::from_utf16_lossy(id.as_wide()) == APP_ID;
            CoTaskMemFree(Some(id.0 as *const _));
            Ok(matches)
        }
    };
    check().unwrap_or(false)
}

fn write_shortcut(path: &Path, exe: &Path) -> Result<()>
{
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        link.SetDescription(&HSTRING::from("Snack"))?;
        let store = link.cast::<IPropertyStore>()?;
        let mut value = PROPVARIANT::default();
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = SHStrDupW(&HSTRING::from(APP_ID))?;
        let set = store.SetValue(&PKEY_AppUserModel_ID, &value);
        let _ = PropVariantClear(&mut value);
        set?;
        store.Commit()?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(path), true)
    }
}

thread_local! {
    // Toasts are shown from one worker thread; COM stays initialized on it.
    static TOASTS: RefCell<(Option<Com>, VecDeque<ToastNotification>)> = const { RefCell::new((None, VecDeque::new())) };
}

/// Shows a toast with a title and plain-text body. Clicking it brings
/// Snack's window forward.
#[cfg(not(test))]
pub fn toast(title: &str, body: &str) -> std::result::Result<(), String>
{
    TOASTS.with_borrow_mut(|(com, kept)| {
        com.get_or_insert_with(Com::init);
        let toast = build_toast(title, body).map_err(|error| error.to_string())?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
            .and_then(|notifier| notifier.Show(&toast)).map_err(|error| error.to_string())?;
        // A toast that is released no longer reports clicks.
        if kept.len() == KEPT_TOASTS { kept.pop_front(); }
        kept.push_back(toast);
        Ok(())
    })
}

#[cfg(not(test))]
fn build_toast(title: &str, body: &str) -> Result<ToastNotification>
{
    // Text goes in as text nodes, never parsed as XML.
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from("<toast><visual><binding template=\"ToastGeneric\"><text/><text/></binding></visual></toast>"))?;
    let texts = xml.GetElementsByTagName(&HSTRING::from("text"))?;
    texts.Item(0)?.AppendChild(&xml.CreateTextNode(&HSTRING::from(title))?)?;
    texts.Item(1)?.AppendChild(&xml.CreateTextNode(&HSTRING::from(body))?)?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&TypedEventHandler::new(|_, _| {
        log::debug!("Desktop alert clicked; activating the window");
        crate::instance::request_activation();
        Ok(())
    }))?;
    Ok(toast)
}

/// Opens a web link in the default browser through the system launcher,
/// which only hands URIs to their registered app and refuses local files.
pub fn open_url(url: &str) -> std::result::Result<(), String>
{
    let url = url.to_string();
    // Launching waits for the handler; keep that off the UI thread.
    std::thread::Builder::new().name("snack-open".into()).spawn(move || {
        let _com = Com::init();
        let launched = Uri::CreateUri(&HSTRING::from(&url)).and_then(|uri| Launcher::LaunchUriAsync(&uri)?.join());
        match launched {
            Ok(true) => {}
            Ok(false) => log::warn!("No app opened {url}"),
            Err(error) => log::warn!("Failed to open {url}: {error}"),
        }
    }).map(|_| ()).map_err(|error| error.to_string())
}
