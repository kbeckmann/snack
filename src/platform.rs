//! Small operating-system helpers: per-user directories and opening links.

use std::path::PathBuf;
#[cfg(all(feature = "desktop", not(windows)))]
use std::process::{ Command, Stdio };

/// Snack's per-user directories, at the same places as before:
/// macOS `~/Library/{Application Support,Caches}/org.snack.snack`, the XDG
/// base directories on Linux and other Unix systems, and
/// `%APPDATA%`/`%LOCALAPPDATA%` `\snack\snack\{config,data,cache}` on Windows.
/// Phone apps say where they are.
#[cfg_attr(test, allow(dead_code))]
pub struct Dirs { pub config: PathBuf, pub data: PathBuf, pub cache: PathBuf }

#[cfg(feature = "mobile")]
pub fn dirs() -> Option<Dirs> { crate::mobile::host::dirs() }

#[cfg(feature = "desktop")]
pub fn dirs() -> Option<Dirs> {
    #[cfg(target_os = "macos")]
    {
        let home = home()?;
        let support = home.join("Library/Application Support/org.snack.snack");
        return Some(Dirs { config: support.clone(), data: support, cache: home.join("Library/Caches/org.snack.snack") });
    }
    #[cfg(windows)]
    {
        let roaming = env_dir("APPDATA")?.join("snack").join("snack");
        let local = env_dir("LOCALAPPDATA")?.join("snack").join("snack");
        return Some(Dirs { config: roaming.join("config"), data: roaming.join("data"), cache: local.join("cache") });
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let home = home()?;
        let base = |variable: &str, fallback: &str| env_dir(variable).unwrap_or_else(|| home.join(fallback)).join("snack");
        return Some(Dirs { config: base("XDG_CONFIG_HOME", ".config"), data: base("XDG_DATA_HOME", ".local/share"),
            cache: base("XDG_CACHE_HOME", ".cache") });
    }
}

/// An absolute directory from an environment variable; relative or empty
/// values are ignored, as the XDG specification requires.
#[allow(dead_code)]
fn env_dir(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable).map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(all(feature = "desktop", unix))]
fn home() -> Option<PathBuf> {
    env_dir("HOME")
}

/// The command that opens a link in the default browser, with its arguments.
#[cfg(all(feature = "desktop", not(windows)))]
fn opener(url: &str) -> Vec<String> {
    #[cfg(target_os = "macos")]
    { vec!["open".into(), url.into()] }
    #[cfg(not(target_os = "macos"))]
    { vec!["xdg-open".into(), url.into()] }
}

/// Whether `url` is a web link, the only kind Snack opens. Anything else
/// could name a local file or program to the opener.
fn is_web_link(url: &str) -> bool {
    url.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || url.get(..8).is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

/// Opens a web link without waiting for the browser.
pub fn open_url(url: &str) -> Result<(), String> {
    if !is_web_link(url) { return Err("not a web link".into()); }
    #[cfg(feature = "mobile")]
    { crate::mobile::host::open_url(url) }
    #[cfg(all(feature = "desktop", windows))]
    { crate::windows_shell::open_url(url) }
    #[cfg(all(feature = "desktop", not(windows)))]
    {
        let command = opener(url);
        let mut child = Command::new(&command[0]).args(&command[1..])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().map_err(|error| format!("{}: {error}", command[0]))?;
        // Reap it in the background so it does not linger as a zombie.
        std::thread::Builder::new().name("snack-open".into()).spawn(move || { let _ = child.wait(); })
            .map(|_| ()).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::is_web_link;

    #[test]
    fn only_web_links_are_opened() {
        assert!(is_web_link("https://example.org/a?b=c") && is_web_link("HTTP://example.org"));
        for url in ["-a", "file:///C:/Windows/System32/calc.exe", "C:\\x.exe", "javascript:alert(1)", "http:/x", "", "ms-settings:"] {
            assert!(!is_web_link(url), "{url}");
        }
    }
}
