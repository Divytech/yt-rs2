use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=packaging/windows/yt-rs.ico");
    println!("cargo:rerun-if-env-changed=YT_BUILD_COMMIT");
    println!("cargo:rerun-if-env-changed=YT_RELEASE_CHANNEL");

    let commit = resolve_commit();
    let profile = env::var("PROFILE").unwrap_or_else(|_| "unknown".to_owned());
    let target = env::var("TARGET").unwrap_or_else(|_| "unknown".to_owned());
    let channel = resolve_channel();
    println!("cargo:rustc-env=YT_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=YT_BUILD_PROFILE={profile}");
    println!("cargo:rustc-env=YT_BUILD_TARGET={target}");
    println!("cargo:rustc-env=YT_RELEASE_CHANNEL={channel}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Ok(out_dir) = env::var("OUT_DIR") else {
        return;
    };
    let out = PathBuf::from(out_dir);
    let rc_path = out.join("yt-rs.rc");
    let res_path = out.join("yt-rs.res");

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_owned());
    let major: u16 = env::var("CARGO_PKG_VERSION_MAJOR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let minor: u16 = env::var("CARGO_PKG_VERSION_MINOR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let patch: u16 = env::var("CARGO_PKG_VERSION_PATCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let icon_line = env::var("CARGO_MANIFEST_DIR")
        .ok()
        .map(|d| {
            PathBuf::from(d)
                .join("packaging")
                .join("windows")
                .join("yt-rs.ico")
        })
        .filter(|p| p.is_file())
        .map(|p| {
            let escaped = p.to_string_lossy().replace('\\', "\\\\");
            format!("1 ICON \"{escaped}\"\n")
        })
        .unwrap_or_default();

    let rc = format!(
        "{icon_line}1 VERSIONINFO\n\
FILEVERSION {major},{minor},{patch},0\n\
PRODUCTVERSION {major},{minor},{patch},0\n\
FILEFLAGSMASK 0x3fL\n\
FILEFLAGS 0x0L\n\
FILEOS 0x40004L\n\
FILETYPE 0x1L\n\
FILESUBTYPE 0x0L\n\
BEGIN\n\
    BLOCK \"StringFileInfo\"\n\
    BEGIN\n\
        BLOCK \"040904b0\"\n\
        BEGIN\n\
            VALUE \"CompanyName\", \"yt-rs Contributors\\0\"\n\
            VALUE \"FileDescription\", \"yt-rs Native YouTube Desktop Client\\0\"\n\
            VALUE \"FileVersion\", \"{version}\\0\"\n\
            VALUE \"InternalName\", \"yt-rs\\0\"\n\
            VALUE \"LegalCopyright\", \"yt-rs Contributors\\0\"\n\
            VALUE \"OriginalFilename\", \"yt-rs.exe\\0\"\n\
            VALUE \"ProductName\", \"yt-rs\\0\"\n\
            VALUE \"ProductVersion\", \"{version} ({commit})\\0\"\n\
        END\n\
    END\n\
    BLOCK \"VarFileInfo\"\n\
    BEGIN\n\
        VALUE \"Translation\", 0x0409, 1200\n\
    END\n\
END\n"
    );

    if fs::write(&rc_path, rc).is_err() {
        return;
    }
    let Some(rc_exe) = find_rc_exe() else {
        return;
    };
    let ok = Command::new(rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .is_ok_and(|s| s.success());
    if ok && res_path.is_file() {
        println!("cargo:rustc-link-arg-bin=yt-rs={}", res_path.display());
    }
}

fn resolve_commit() -> String {
    if let Ok(c) = env::var("YT_BUILD_COMMIT") {
        let clean: String = c
            .trim()
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
            .take(16)
            .collect();
        if !clean.is_empty() {
            return clean;
        }
    }
    Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn resolve_channel() -> String {
    let raw = env::var("YT_RELEASE_CHANNEL").unwrap_or_else(|_| "alpha".to_owned());
    match raw.trim().to_ascii_lowercase().as_str() {
        "dev" | "alpha" | "beta" | "rc" | "stable" => raw.trim().to_ascii_lowercase(),
        _ => "alpha".to_owned(),
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(kits_root).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|d| d.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        let candidate = dir.join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
