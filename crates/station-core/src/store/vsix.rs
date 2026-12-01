use anyhow::Result;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VsixInfo {
    pub publisher: String,
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
}

pub fn find_installed_claude_vsix(home: &Path) -> Vec<VsixInfo> {
    let editors = [
        ".vscode",
        ".vscode-insiders",
        ".cursor",
        ".windsurf",
        ".antigravity",
        ".antigravity-ide",
    ];
    let mut out = Vec::new();
    for ed in editors {
        let ext_root = home.join(ed).join("extensions");
        let Ok(entries) = std::fs::read_dir(ext_root) else {
            continue;
        };
        for e in entries.flatten() {
            let fname = e.file_name().to_string_lossy().into_owned();
            if let Some(rest) = fname.strip_prefix("anthropic.claude-code-") {
                let ver = rest.split('-').next().unwrap_or("").to_owned();
                out.push(VsixInfo {
                    publisher: "anthropic".to_owned(),
                    name: "claude-code".to_owned(),
                    version: ver,
                    dir: e.path(),
                });
            }
        }
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn zip_entries_deflated(entries: &[(&str, Vec<u8>)]) -> std::io::Result<Vec<u8>> {
    struct CentralDirEntry {
        name: String,
        crc: u32,
        comp_len: u32,
        uncomp_len: u32,
        local_offset: u32,
    }
    let mut out = Cursor::new(Vec::<u8>::new());
    let mut central = Vec::with_capacity(entries.len());

    for (name, data) in entries {
        let offset = out.position() as u32;
        let crc = crc32(data);
        let uncomp_len = data.len() as u32;
        let mut deflater = DeflateEncoder::new(Vec::new(), Compression::default());
        deflater.write_all(data)?;
        let comp = deflater.finish()?;
        let comp_len = comp.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local file header (PK\x03\x04)
        out.write_all(&0x0403_4b50u32.to_le_bytes())?;
        out.write_all(&20u16.to_le_bytes())?; // version needed
        out.write_all(&0u16.to_le_bytes())?; // flags
        out.write_all(&8u16.to_le_bytes())?; // method = Deflate
        out.write_all(&0u16.to_le_bytes())?; // mtime
        out.write_all(&0u16.to_le_bytes())?; // mdate
        out.write_all(&crc.to_le_bytes())?;
        out.write_all(&comp_len.to_le_bytes())?;
        out.write_all(&uncomp_len.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?; // extra len
        out.write_all(name_bytes)?;
        out.write_all(&comp)?;

        central.push(CentralDirEntry {
            name: (*name).to_owned(),
            crc,
            comp_len,
            uncomp_len,
            local_offset: offset,
        });
    }

    let cd_offset = out.position() as u32;
    for entry in &central {
        let name_bytes = entry.name.as_bytes();
        let name_len = name_bytes.len() as u16;
        // Central directory header (PK\x01\x02)
        out.write_all(&0x0201_4b50u32.to_le_bytes())?;
        out.write_all(&20u16.to_le_bytes())?; // made by
        out.write_all(&20u16.to_le_bytes())?; // needed
        out.write_all(&0u16.to_le_bytes())?; // flags
        out.write_all(&8u16.to_le_bytes())?; // method = Deflate
        out.write_all(&0u16.to_le_bytes())?; // mtime
        out.write_all(&0u16.to_le_bytes())?; // mdate
        out.write_all(&entry.crc.to_le_bytes())?;
        out.write_all(&entry.comp_len.to_le_bytes())?;
        out.write_all(&entry.uncomp_len.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?; // extra
        out.write_all(&0u16.to_le_bytes())?; // comment
        out.write_all(&0u16.to_le_bytes())?; // disk start
        out.write_all(&0u16.to_le_bytes())?; // internal attrs
        out.write_all(&0u32.to_le_bytes())?; // external attrs
        out.write_all(&entry.local_offset.to_le_bytes())?;
        out.write_all(name_bytes)?;
    }
    let cd_size = (out.position() as u32).saturating_sub(cd_offset);
    let count = central.len() as u16;

    // End of central directory (PK\x05\x06)
    out.write_all(&0x0605_4b50u32.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&cd_size.to_le_bytes())?;
    out.write_all(&cd_offset.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;

    Ok(out.into_inner())
}

fn extension_package_json() -> String {
    r#"{
  "name": "agents-station-panel",
  "displayName": "Agents Station",
  "description": "Live AI office panel inside VS Code / Cursor / Windsurf / Antigravity",
  "version": "0.1.0",
  "publisher": "agents-station",
  "engines": { "vscode": "^1.80.0" },
  "categories": ["Other"],
  "activationEvents": ["onStartupFinished"],
  "main": "./extension.js",
  "contributes": {
    "viewsContainers": {
      "activitybar": [{
        "id": "agents-station",
        "title": "Agents Station",
        "icon": "$(vm-active)"
      }]
    },
    "views": {
      "agents-station": [{
        "type": "webview",
        "id": "agents-station.panel",
        "name": "Agents Station"
      }]
    }
  }
}"#
    .to_owned()
}

fn extension_js_source(port: u16) -> String {
    format!(
        r#"const vscode = require('vscode');
function activate(context) {{
  const provider = {{
    resolveWebviewView(webviewView) {{
      webviewView.webview.options = {{ enableScripts: true }};
      webviewView.webview.html = '<!doctype html><html><body style="margin:0;padding:0;height:100vh;overflow:hidden;"><iframe src="http://127.0.0.1:{port}/panel?embed=ide" style="border:0;width:100%;height:100%;"></iframe></body></html>';
    }}
  }};
  context.subscriptions.push(vscode.window.registerWebviewViewProvider('agents-station.panel', provider));
}}
function deactivate() {{}}
module.exports = {{ activate, deactivate }};
"#
    )
}

fn content_types_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension=".json" ContentType="application/json" />
  <Default Extension=".js" ContentType="application/javascript" />
  <Default Extension=".vsixmanifest" ContentType="text/xml" />
</Types>
"#
}

fn vsix_manifest_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="agents-station-panel" Version="0.1.0" Publisher="agents-station" />
    <DisplayName>Agents Station</DisplayName>
    <Description xml:space="preserve">Agents Station embedded IDE panel</Description>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code" Version="[1.80.0,)" />
  </Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
  </Assets>
</PackageManifest>
"#
}

pub fn build_vsix_archive(port: u16) -> std::io::Result<Vec<u8>> {
    let entries = vec![
        ("[Content_Types].xml", content_types_xml().as_bytes().to_vec()),
        ("extension.vsixmanifest", vsix_manifest_xml().as_bytes().to_vec()),
        ("extension/package.json", extension_package_json().into_bytes()),
        ("extension/extension.js", extension_js_source(port).into_bytes()),
    ];
    zip_entries_deflated(&entries)
}

pub fn install_vsix_to_ide(ide_home: &Path, port: u16) -> Result<PathBuf> {
    let ext_dir = ide_home
        .join("extensions")
        .join("agents-station.agents-station-panel-0.1.0");
    std::fs::create_dir_all(&ext_dir)?;
    crate::atomic::write_bytes_atomic(
        &ext_dir.join("package.json"),
        extension_package_json().as_bytes(),
    )?;
    crate::atomic::write_bytes_atomic(
        &ext_dir.join("extension.js"),
        extension_js_source(port).as_bytes(),
    )?;
    Ok(ext_dir)
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create_isolated_vsix_dir_in(base: &Path) -> Result<TempDirGuard> {
    let dir_name = format!(
        "agents-station-vsix-{}-{:016x}",
        std::process::id(),
        rand::random::<u64>()
    );
    let tmp_dir = base.join(dir_name);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut db = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        db.mode(0o700);
    }
    db.create(&tmp_dir)?;
    Ok(TempDirGuard(tmp_dir))
}

/// Installs the Agents Station panel extension via `<cli> --install-extension <vsix>` when an IDE CLI
/// is available, falling back to direct unpacked installation into `<ide_home>/extensions`.
pub fn install_vsix_via_cli(cli_bin: Option<&str>, ide_home: &Path, port: u16) -> Result<PathBuf> {
    if let Some(bin) = cli_bin
        && let Ok(guard) = create_isolated_vsix_dir_in(&std::env::temp_dir())
    {
        let vsix_path = guard.0.join("agents-station-panel.vsix");
        if let Ok(bytes) = build_vsix_archive(port)
            && crate::atomic::write_bytes_atomic(&vsix_path, &bytes).is_ok()
        {
            let mut cmd = std::process::Command::new(bin);
            cmd.arg("--install-extension")
                .arg(&vsix_path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if cmd.status().is_ok_and(|s| s.success()) {
                return Ok(ide_home
                    .join("extensions")
                    .join("agents-station.agents-station-panel-0.1.0"));
            }
        }
    }
    install_vsix_to_ide(ide_home, port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vsix_builder_produces_valid_zip_with_manifest_and_extension_js() {
        let bytes = build_vsix_archive(4310).unwrap();
        assert!(bytes.len() > 4);
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        assert!(bytes.windows(22).any(|w| w == b"extension/extension.js"));
        assert!(bytes.windows(19).any(|w| w == b"[Content_Types].xml"));
        assert!(bytes.windows(22).any(|w| w == b"extension.vsixmanifest"));
        assert!(bytes.windows(22).any(|w| w == b"extension/package.json"));
    }

    #[test]
    fn installs_unpacked_extension_directory_into_ide_extensions() {
        let tmp = tempfile::tempdir().unwrap();
        let installed = install_vsix_to_ide(tmp.path(), 4310).unwrap();
        assert!(installed.join("package.json").is_file());
        let js = std::fs::read_to_string(installed.join("extension.js")).unwrap();
        assert!(js.contains("http://127.0.0.1:4310/panel?embed=ide"));
    }

    #[test]
    fn isolated_vsix_temp_dir_is_unique_and_cleaned_up_on_drop() {
        let base = tempfile::tempdir().unwrap();
        let path_a;
        let path_b;
        {
            let guard_a = create_isolated_vsix_dir_in(base.path()).unwrap();
            let guard_b = create_isolated_vsix_dir_in(base.path()).unwrap();
            path_a = guard_a.0.clone();
            path_b = guard_b.0.clone();
            assert_ne!(path_a, path_b);
            assert!(path_a.is_dir());
            assert!(path_b.is_dir());
            std::fs::write(path_a.join("agents-station-panel.vsix"), b"zip").unwrap();
        }
        assert!(!path_a.exists(), "temp vsix dir must be removed on drop");
        assert!(!path_b.exists(), "temp vsix dir must be removed on drop");
    }
}
