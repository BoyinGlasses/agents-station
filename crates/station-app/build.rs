use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Wraps a PNG payload into a single-entry PNG-compressed `.ico` (256x256 header).
pub fn build_ico_bytes(png: &[u8]) -> Result<Vec<u8>, &'static str> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if png.is_empty() || !png.starts_with(PNG_SIG) {
        return Err("expected valid PNG payload");
    }
    let size = u32::try_from(png.len()).map_err(|_| "PNG exceeds 4 GiB")?;

    let mut out = Vec::with_capacity(22 + png.len());
    // ICONDIR: reserved=0, type=1 (icon), count=1
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    // ICONDIRENTRY: width=0 (256), height=0 (256), colors=0, reserved=0
    out.extend_from_slice(&[0, 0, 0, 0]);
    // planes=1 (LE), bpp=32 (LE)
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    // bytes_in_res (LE), image_offset=22 (LE)
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(png);
    Ok(out)
}

/// Generates a Windows `.rc` script embedding the icon resource and `VERSIONINFO`.
pub fn build_rc_script(ico_filename: &str) -> String {
    format!(
        "#pragma code_page(65001)\n\
1 ICON \"{ico_filename}\"\n\
1 VERSIONINFO\n\
FILEVERSION 0,1,0,0\n\
PRODUCTVERSION 0,1,0,0\n\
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
      VALUE \"ProductName\", \"Agents Station\"\n\
      VALUE \"FileDescription\", \"Agents Station — Native Multi-Agent Office\"\n\
      VALUE \"FileVersion\", \"0.1.0\"\n\
      VALUE \"ProductVersion\", \"0.1.0\"\n\
      VALUE \"LegalCopyright\", \"MIT\"\n\
    END\n\
  END\n\
  BLOCK \"VarFileInfo\"\n\
  BEGIN\n\
    VALUE \"Translation\", 0x0409, 1200\n\
  END\n\
END\n"
    )
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let kits_roots = [
        env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        Some(PathBuf::from(r"C:\Program Files (x86)")),
    ];
    for root in kits_roots.into_iter().flatten() {
        let bin_dir = root.join("Windows Kits").join("10").join("bin");
        let Ok(entries) = fs::read_dir(&bin_dir) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for ver_dir in versions {
            let candidate = ver_dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon-512.png");
    println!("cargo:rerun-if-changed=Cargo.toml");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    let icon_path = Path::new("../../assets/icon-512.png");
    if !icon_path.is_file() {
        return;
    }

    let Some(out_dir_os) = env::var_os("OUT_DIR") else {
        return;
    };
    let out_dir = PathBuf::from(out_dir_os);

    let png_bytes = match fs::read(icon_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            println!("cargo:warning=failed to read {}: {err}", icon_path.display());
            return;
        }
    };
    let ico_bytes = match build_ico_bytes(&png_bytes) {
        Ok(bytes) => bytes,
        Err(err) => {
            println!("cargo:warning=invalid icon PNG {}: {err}", icon_path.display());
            return;
        }
    };

    if let Err(err) = fs::write(out_dir.join("app.ico"), ico_bytes) {
        println!("cargo:warning=failed to write OUT_DIR/app.ico: {err}");
        return;
    }
    if let Err(err) = fs::write(out_dir.join("app.rc"), build_rc_script("app.ico")) {
        println!("cargo:warning=failed to write OUT_DIR/app.rc: {err}");
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping Windows icon/VERSIONINFO embed");
        return;
    };

    match Command::new(&rc_exe)
        .args(["/nologo", "/fo", "app.res", "app.rc"])
        .current_dir(&out_dir)
        .output()
    {
        Ok(output) if output.status.success() => {
            let res_path = out_dir.join("app.res");
            if res_path.is_file() {
                println!(
                    "cargo:rustc-link-arg-bin=agents-station={}",
                    res_path.display()
                );
            } else {
                println!(
                    "cargo:warning=rc.exe succeeded but app.res missing; skipping Windows icon/VERSIONINFO embed"
                );
            }
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            println!(
                "cargo:warning=rc.exe failed ({:?}): {} {}",
                output.status.code(),
                stdout.trim(),
                stderr.trim()
            );
        }
        Err(err) => {
            println!("cargo:warning=failed to spawn rc.exe: {err}");
        }
    }
}
