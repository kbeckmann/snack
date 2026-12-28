// Compile SQLite (vendor/sqlite) for the history database on every platform.
// On macOS, also compile the Secure Enclave password helper
// (macos/sealed_password.swift) into a static library and link it with the
// Swift runtime.
use std::{env, path::PathBuf, process::Command};

fn main() {
    sqlite();
    println!("cargo:rerun-if-changed=macos/sealed_password.swift");
    // Mobile builds hand passwords to the host app instead.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") || env::var_os("CARGO_FEATURE_DESKTOP").is_none() { return; }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        other => panic!("unsupported macOS architecture: {other:?}"),
    };
    // CryptoKit's Secure Enclave keys need macOS 10.15; snack.app targets 11.
    let target = format!("{arch}-apple-macosx11.0");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let library = out.join("libsnack_sealed_password.a");

    let status = Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-emit-library", "-static", "-O",
            "-module-name", "SnackSealedPassword", "-target", &target, "-o"])
        .arg(&library)
        .arg("macos/sealed_password.swift")
        .status()
        .expect("running swiftc (install the Xcode command line tools)");
    assert!(status.success(), "swiftc failed to build macos/sealed_password.swift");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=snack_sealed_password");

    // The Swift runtime ships with macOS; link against the SDK and toolchain
    // stubs and load it from /usr/lib/swift at run time.
    let info = Command::new("xcrun").args(["swiftc", "-print-target-info", "-target", &target])
        .output().expect("querying swiftc target info");
    let info = String::from_utf8_lossy(&info.stdout);
    for path in json_strings(&info, "runtimeLibraryPaths") {
        println!("cargo:rustc-link-search=native={path}");
    }
    let sdk = Command::new("xcrun").args(["--show-sdk-path"]).output().expect("locating the macOS SDK");
    let sdk = String::from_utf8_lossy(&sdk.stdout).trim().to_string();
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    for framework in ["CryptoKit", "LocalAuthentication", "Security", "Foundation"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

// SQLite with the options rusqlite's bundled build used, so the database
// behaves as before (notably foreign keys on by default). Loadable extensions
// are left out; Snack never loads any.
fn sqlite() {
    println!("cargo:rerun-if-changed=vendor/sqlite/sqlite3.c");
    let mut build = cc::Build::new();
    build.file("vendor/sqlite/sqlite3.c").warnings(false);
    for (name, value) in [
        ("SQLITE_CORE", None), ("SQLITE_DEFAULT_FOREIGN_KEYS", Some("1")), ("SQLITE_ENABLE_API_ARMOR", None),
        ("SQLITE_ENABLE_COLUMN_METADATA", None), ("SQLITE_ENABLE_DBSTAT_VTAB", None), ("SQLITE_ENABLE_FTS3", None),
        ("SQLITE_ENABLE_FTS3_PARENTHESIS", None), ("SQLITE_ENABLE_FTS5", None), ("SQLITE_ENABLE_JSON1", None),
        ("SQLITE_ENABLE_RTREE", None), ("SQLITE_ENABLE_STAT4", None), ("SQLITE_SOUNDEX", None),
        ("SQLITE_THREADSAFE", Some("1")), ("SQLITE_USE_URI", None), ("SQLITE_OMIT_LOAD_EXTENSION", None),
        ("HAVE_USLEEP", Some("1")), ("HAVE_ISNAN", None),
    ] {
        build.define(name, value);
    }
    if env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("unix") { build.define("HAVE_LOCALTIME_R", None); }
    // Android apps have no /tmp, so temporary tables and sorting stay in memory.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") { build.define("SQLITE_TEMP_STORE", Some("3")); }
    build.compile("sqlite3");
}

// The string array under `key` in swiftc's JSON target info.
fn json_strings(json: &str, key: &str) -> Vec<String> {
    let Some(start) = json.find(&format!("\"{key}\"")) else { return Vec::new() };
    let Some(open) = json[start..].find('[') else { return Vec::new() };
    let Some(close) = json[start + open..].find(']') else { return Vec::new() };
    json[start + open + 1..start + open + close]
        .split(',')
        .map(|item| item.trim().trim_matches('"').to_string())
        .filter(|item| !item.is_empty())
        .collect()
}
