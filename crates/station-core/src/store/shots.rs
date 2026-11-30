use base64::Engine;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use regex::Regex;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub const SHOT_ASK: &str = "You are being written to from My Office (the user is on a phone). If your work changed a web page running on this computer (a dev server already running), end your answer with one line per page worth seeing, at most 3, exactly like: SCREENSHOT: http://localhost:3000/the/page . The office photographs them for the phone. Do not start a server for this.";
pub const MAX_SHOT_DATA_URL_BYTES: usize = 480_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShotOpts {
    pub width: u32,
    pub height: u32,
}

impl Default for ShotOpts {
    fn default() -> Self {
        Self {
            width: 390,
            height: 844,
        }
    }
}

pub fn is_local_shot_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host_str() {
        Some(h) if h.eq_ignore_ascii_case("localhost") => true,
        Some(h) => {
            let trimmed = h.trim_start_matches('[').trim_end_matches(']');
            trimmed
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        }
        None => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedShots {
    pub text: String,
    pub urls: Vec<String>,
}

pub fn shots_in(text: &str) -> ExtractedShots {
    static LINE_RE: OnceLock<Regex> = OnceLock::new();
    let re = LINE_RE.get_or_init(|| Regex::new(r"(?im)^\s*SCREENSHOT:\s*(\S+)\s*$").unwrap());
    let mut urls = Vec::new();
    for caps in re.captures_iter(text) {
        let u = caps[1].to_owned();
        if is_local_shot_url(&u) && !urls.contains(&u) {
            urls.push(u);
            if urls.len() >= 3 {
                break;
            }
        }
    }
    let stripped = re.replace_all(text, "");
    let cleaned = stripped
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned();
    ExtractedShots {
        text: cleaned,
        urls,
    }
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

fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let checksum = crc32(&out[start..]);
    out.extend_from_slice(&checksum.to_be_bytes());
}

/// Encodes a top-down BGRA pixel buffer as a compact PNG `data:image/png;base64,...` URL.
pub fn encode_bgra_as_png_data_url(width: u32, height: u32, bgra: &[u8]) -> Option<String> {
    if width == 0 || height == 0 {
        return None;
    }
    let row_bytes = (width as usize).checked_mul(4)?;
    let expected = row_bytes.checked_mul(height as usize)?;
    if bgra.len() != expected {
        return None;
    }
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..height as usize {
        raw.push(0u8); // PNG filter None
        let row = &bgra[y * row_bytes..(y + 1) * row_bytes];
        for px in row.chunks_exact(4) {
            raw.push(px[2]); // R
            raw.push(px[1]); // G
            raw.push(px[0]); // B
            raw.push(px[3]); // A
        }
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw).ok()?;
    let idat = enc.finish().ok()?;

    let mut png = Vec::with_capacity(idat.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &idat);
    push_png_chunk(&mut png, b"IEND", &[]);

    if (png.len() * 4).div_ceil(3) >= MAX_SHOT_DATA_URL_BYTES {
        return None;
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    Some(format!("data:image/png;base64,{encoded}"))
}

pub fn find_chromium_binary() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        for key in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
            if let Ok(root) = std::env::var(key)
                && !root.is_empty()
            {
                let base = Path::new(&root);
                candidates.push(base.join("Microsoft/Edge/Application/msedge.exe"));
                candidates.push(base.join("Google/Chrome/Application/chrome.exe"));
            }
        }
    }
    #[cfg(not(windows))]
    {
        for path in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
        ] {
            candidates.push(PathBuf::from(path));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(windows)]
pub fn capture_window_bgra(hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, RGBQUAD, ReleaseDC, SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
    unsafe extern "system" {
        fn PrintWindow(hwnd: HWND, hdc_blt: isize, n_flags: u32) -> i32;
    }

    if hwnd == 0 {
        return None;
    }
    let target = hwnd as HWND;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(target, &mut rect) } == 0 {
        return None;
    }
    let w = (rect.right - rect.left).clamp(0, 2048);
    let h = (rect.bottom - rect.top).clamp(0, 2048);
    if w == 0 || h == 0 {
        return None;
    }
    let hdc_win = unsafe { GetDC(target) };
    if hdc_win.is_null() {
        return None;
    }
    let hdc_mem = unsafe { CreateCompatibleDC(hdc_win) };
    let hbmp = unsafe { CreateCompatibleBitmap(hdc_win, w, h) };
    let old = if !hdc_mem.is_null() && !hbmp.is_null() {
        unsafe { SelectObject(hdc_mem, hbmp) }
    } else {
        std::ptr::null_mut()
    };

    let ok = !hdc_mem.is_null()
        && !hbmp.is_null()
        && unsafe { PrintWindow(target, hdc_mem as isize, 2) } != 0;

    if !old.is_null() && !hdc_mem.is_null() {
        unsafe { SelectObject(hdc_mem, old) };
    }

    let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    let copied = if ok {
        unsafe {
            GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                pixels.as_mut_ptr().cast(),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        }
    } else {
        0
    };

    if !hbmp.is_null() {
        unsafe { DeleteObject(hbmp) };
    }
    if !hdc_mem.is_null() {
        unsafe { DeleteDC(hdc_mem) };
    }
    unsafe { ReleaseDC(target, hdc_win) };

    if copied == 0 {
        return None;
    }
    Some((w as u32, h as u32, pixels))
}

#[cfg(not(windows))]
pub fn capture_window_bgra(_hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    None
}

pub fn shoot_local_page_with<F>(url: &str, opts: ShotOpts, capture: F) -> Option<String>
where
    F: FnOnce(&str, ShotOpts) -> Option<String>,
{
    if !is_local_shot_url(url) {
        return None;
    }
    capture(url, opts)
}

struct ShotTempDir(PathBuf);
impl ShotTempDir {
    fn create() -> std::io::Result<Self> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("station-shot-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for ShotTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn shoot_local_page(url: &str, opts: ShotOpts, fallback_hwnd: Option<isize>) -> Option<String> {
    shoot_local_page_with(url, opts, |local_url, o| {
        if let Some(browser) = find_chromium_binary()
            && let Ok(tmp) = ShotTempDir::create()
        {
            let png = tmp.path().join("shot.png");
            let profile = tmp.path().join("profile");
            let mut cmd = Command::new(&browser);
            cmd.args([
                "--use-mock-keychain",
                "--password-store=basic",
                "--no-first-run",
                "--no-default-browser-check",
                &format!("--user-data-dir={}", profile.display()),
                "--headless=new",
                "--disable-gpu",
                "--hide-scrollbars",
                &format!("--window-size={},{}", o.width.max(120), o.height.max(120)),
                "--force-device-scale-factor=2",
                &format!("--screenshot={}", png.display()),
                local_url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use crate::state::git::CREATE_NO_WINDOW;
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            if let Ok(mut child) = cmd.spawn() {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                let ok = loop {
                    match child.try_wait() {
                        Ok(Some(st)) => break st.success(),
                        Ok(None) if std::time::Instant::now() >= deadline => {
                            let _ = child.kill();
                            let _ = child.wait();
                            break false;
                        }
                        Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
                        Err(_) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            break false;
                        }
                    }
                };
                if ok
                    && let Ok(bytes) = std::fs::read(&png)
                    && (bytes.len() * 4).div_ceil(3) < MAX_SHOT_DATA_URL_BYTES
                {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    return Some(format!("data:image/png;base64,{b64}"));
                }
            }
        }
        if let Some(hwnd) = fallback_hwnd
            && let Some((w, h, bgra)) = capture_window_bgra(hwnd)
        {
            return encode_bgra_as_png_data_url(w, h, &bgra);
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_encoder_and_loopback_gate_produce_valid_png_data_url_and_reject_remote() {
        let bgra = vec![255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        let encoded = encode_bgra_as_png_data_url(2, 2, &bgra).unwrap();
        assert!(encoded.starts_with("data:image/png;base64,"));
        let b64 = encoded.strip_prefix("data:image/png;base64,").unwrap();
        let raw_png = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        assert_eq!(&raw_png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        assert!(
            shoot_local_page_with("https://evil.com/secret", ShotOpts::default(), |_, _| {
                Some("data:image/png;base64,AA==".into())
            })
            .is_none()
        );
        assert_eq!(
            shoot_local_page_with("http://127.0.0.1:4310/", ShotOpts::default(), |_, _| {
                Some(encoded.clone())
            }),
            Some(encoded)
        );
    }

    #[test]
    fn shots_in_extracts_only_loopback_urls_up_to_three() {
        let s = shots_in(
            "Done!\nSCREENSHOT: http://localhost:3000/home\nSCREENSHOT: https://evil.com/leak\nSCREENSHOT: http://127.0.0.1:4310/",
        );
        assert_eq!(s.text, "Done!");
        assert_eq!(
            s.urls,
            vec!["http://localhost:3000/home", "http://127.0.0.1:4310/"]
        );
    }

    #[test]
    fn is_local_shot_url_rejects_userinfo_and_domain_lookalikes() {
        assert!(!is_local_shot_url("http://localhost:80@evil.com/steal"));
        assert!(!is_local_shot_url("http://127.0.0.1:@169.254.169.254/"));
        assert!(!is_local_shot_url("http://user:pass@localhost:3000/"));
        assert!(!is_local_shot_url("http://localhost.evil.com/"));
        assert!(!is_local_shot_url("file:///etc/passwd"));
        assert!(is_local_shot_url("http://localhost:3000/page"));
        assert!(is_local_shot_url("https://127.0.0.1:4310/"));
        assert!(is_local_shot_url("http://[::1]:5173/"));
    }
}
