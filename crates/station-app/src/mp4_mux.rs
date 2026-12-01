//! Native Win32 Media Foundation H.264 + AAC MP4 muxer (`IMFSinkWriter`) with zero external binaries.

use anyhow::{Result, bail};

pub fn validate_stereo_pcm(stereo_samples: &[i16]) -> Result<()> {
    if !stereo_samples.len().is_multiple_of(2) {
        bail!(
            "stereo PCM slice must contain an even number of samples, got {}",
            stereo_samples.len()
        );
    }
    Ok(())
}

/// Converts `width * height * 4` RGBA8 pixels to NV12 using BT.709 limited-range matrices.
pub fn rgba_to_nv12_bt709(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || w % 2 != 0 || h % 2 != 0 {
        bail!("NV12 requires non-zero even dimensions, got {width}x{height}");
    }
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| anyhow::anyhow!("NV12 frame dimensions overflow: {width}x{height}"))?;
    if rgba.len() < expected {
        bail!(
            "RGBA buffer too small: got {}, expected {expected}",
            rgba.len()
        );
    }

    let y_len = w * h;
    let uv_len = y_len / 2;
    let total = y_len
        .checked_add(uv_len)
        .ok_or_else(|| anyhow::anyhow!("NV12 buffer size overflow: {width}x{height}"))?;
    let mut out = vec![0u8; total];
    let (y_plane, uv_plane) = out.split_at_mut(y_len);

    for row in 0..h {
        let row_rgba = &rgba[row * w * 4..(row + 1) * w * 4];
        let row_y = &mut y_plane[row * w..(row + 1) * w];
        for col in 0..w {
            let p = &row_rgba[col * 4..col * 4 + 3];
            let r = p[0] as f32;
            let g = p[1] as f32;
            let b = p[2] as f32;
            // BT.709 limited range Y in [16, 235]
            let y = 16.0 + (0.182586 * r + 0.614231 * g + 0.062007 * b);
            row_y[col] = y.round().clamp(16.0, 235.0) as u8;
        }
    }

    for row_pair in 0..(h / 2) {
        let r0 = row_pair * 2;
        let r1 = r0 + 1;
        for col_pair in 0..(w / 2) {
            let c0 = col_pair * 2;
            let c1 = c0 + 1;
            let mut sum_r = 0.0_f32;
            let mut sum_g = 0.0_f32;
            let mut sum_b = 0.0_f32;
            for &(rr, cc) in &[(r0, c0), (r0, c1), (r1, c0), (r1, c1)] {
                let off = (rr * w + cc) * 4;
                sum_r += rgba[off] as f32;
                sum_g += rgba[off + 1] as f32;
                sum_b += rgba[off + 2] as f32;
            }
            let r = sum_r * 0.25;
            let g = sum_g * 0.25;
            let b = sum_b * 0.25;
            // BT.709 limited range Cb/Cr centered at 128 in [16, 240]
            let u = 128.0 + (-0.100644 * r - 0.338572 * g + 0.439216 * b);
            let v = 128.0 + (0.439216 * r - 0.398942 * g - 0.040274 * b);
            let uv_idx = row_pair * w + col_pair * 2;
            uv_plane[uv_idx] = u.round().clamp(16.0, 240.0) as u8;
            uv_plane[uv_idx + 1] = v.round().clamp(16.0, 240.0) as u8;
        }
    }

    Ok(out)
}

#[cfg(windows)]
#[allow(non_upper_case_globals)]
mod imp {
    use super::rgba_to_nv12_bt709;
    use anyhow::{Result, bail};
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    const MF_VERSION: u32 = 0x0002_0070;
    const MFSTARTUP_NOSOCKET: u32 = 1;
    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
        Guid {
            data1: d1,
            data2: d2,
            data3: d3,
            data4: d4,
        }
    }

    const MF_MT_MAJOR_TYPE: Guid = guid(0x48eba18e, 0xf8c9, 0x4687, [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f]);
    const MF_MT_SUBTYPE: Guid = guid(0xf7e34c9a, 0x42e8, 0x4714, [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5]);
    const MF_MT_AVG_BITRATE: Guid = guid(0x20332624, 0xfb0d, 0x4d9e, [0xbd, 0x0d, 0xcb, 0xf6, 0x78, 0x6c, 0x10, 0x2e]);
    const MF_MT_INTERLACE_MODE: Guid = guid(0xe2724bb8, 0xe676, 0x4806, [0xb4, 0xb2, 0xa8, 0xd6, 0xef, 0xb4, 0x4c, 0xcd]);
    const MF_MT_FRAME_SIZE: Guid = guid(0x1652c33d, 0xd6b2, 0x4012, [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d]);
    const MF_MT_FRAME_RATE: Guid = guid(0xc459a2e8, 0x3d2c, 0x4e44, [0xb1, 0x32, 0xfe, 0xe5, 0x15, 0x6c, 0x7b, 0xb0]);
    const MF_MT_PIXEL_ASPECT_RATIO: Guid = guid(0xc6376a1e, 0x8d0a, 0x4027, [0xbe, 0x45, 0x6d, 0x9a, 0x0a, 0xd3, 0x9b, 0xb6]);

    const MFMediaType_Video: Guid = guid(0x73646976, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    const MFMediaType_Audio: Guid = guid(0x73647561, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    const MFVideoFormat_H264: Guid = guid(0x34363248, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    const MFVideoFormat_NV12: Guid = guid(0x3231564E, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    const MFAudioFormat_AAC: Guid = guid(0x00001610, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    const MFAudioFormat_PCM: Guid = guid(0x00000001, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);

    const MF_MT_AUDIO_NUM_CHANNELS: Guid = guid(0x37e48bf5, 0x645e, 0x4c5b, [0x89, 0xde, 0xad, 0xa9, 0xe2, 0x9b, 0x69, 0x6a]);
    const MF_MT_AUDIO_SAMPLES_PER_SECOND: Guid = guid(0x5faeeae7, 0x0290, 0x4c31, [0x9e, 0x8a, 0xc5, 0x34, 0xf6, 0x8d, 0x9d, 0xba]);
    const MF_MT_AUDIO_BITS_PER_SAMPLE: Guid = guid(0xf2deb57f, 0x40fa, 0x4764, [0xaa, 0x33, 0xed, 0x4f, 0x2d, 0x1f, 0xf6, 0x69]);
    const MF_MT_AUDIO_AVG_BYTES_PER_SECOND: Guid = guid(0x1aab75c8, 0xcfef, 0x451c, [0xab, 0x95, 0xac, 0x03, 0x4b, 0x8e, 0x17, 0x31]);
    const MF_MT_AAC_PAYLOAD_TYPE: Guid = guid(0xbfbabe79, 0x7434, 0x4d1c, [0x94, 0xf0, 0x72, 0xa3, 0xb9, 0xe1, 0x71, 0x88]);
    const MF_MT_AUDIO_BLOCK_ALIGNMENT: Guid = guid(0x322de230, 0x9eeb, 0x43bd, [0xab, 0x7a, 0xff, 0x41, 0x22, 0x51, 0x54, 0x1d]);
    const MF_MT_ALL_SAMPLES_INDEPENDENT: Guid = guid(0xc9173739, 0x5e56, 0x461c, [0xb7, 0x13, 0x46, 0xfb, 0x99, 0x5c, 0xb9, 0x5f]);
    const MF_MT_FIXED_SIZE_SAMPLES: Guid = guid(0xb8ebefaf, 0xb718, 0x4e04, [0xb0, 0xa9, 0x11, 0x67, 0x75, 0xe3, 0x32, 0x1b]);
    const MF_SINK_WRITER_DISABLE_THROTTLING: Guid = guid(0x08b845d8, 0x2b74, 0x4afe, [0x9d, 0x53, 0xbe, 0x16, 0xd2, 0xd5, 0xae, 0x4f]);
    const MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS: Guid = guid(0xa634a91c, 0x822b, 0x41b9, [0xa4, 0x94, 0x4d, 0xe4, 0x64, 0x36, 0x12, 0xb0]);

    type FnMFStartup = unsafe extern "system" fn(u32, u32) -> i32;
    type FnMFShutdown = unsafe extern "system" fn() -> i32;
    type FnMFCreateMediaType = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    type FnMFCreateSample = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    type FnMFCreateMemoryBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
    type FnMFCreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> i32;
    type FnMFCreateSinkWriterFromURL =
        unsafe extern "system" fn(*const u16, *mut c_void, *mut c_void, *mut *mut c_void) -> i32;

    const MF_UNAVAILABLE_ERR: &str =
        "Media Foundation unavailable (mfplat.dll/mfreadwrite.dll missing)";

    pub(super) struct MfApi {
        mf_startup: FnMFStartup,
        mf_shutdown: FnMFShutdown,
        mf_create_media_type: FnMFCreateMediaType,
        mf_create_sample: FnMFCreateSample,
        mf_create_memory_buffer: FnMFCreateMemoryBuffer,
        mf_create_attributes: FnMFCreateAttributes,
        mf_create_sink_writer_from_url: FnMFCreateSinkWriterFromURL,
        _mfplat_mod: usize,
        _mfreadwrite_mod: usize,
    }

    unsafe fn load_sys_dll(name: &str) -> std::result::Result<HMODULE, String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let h =
            unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if h.is_null() {
            Err(MF_UNAVAILABLE_ERR.to_owned())
        } else {
            Ok(h)
        }
    }

    unsafe fn load_sym<T: Copy>(hmod: HMODULE, sym: &[u8]) -> std::result::Result<T, String> {
        debug_assert!(sym.ends_with(b"\0"));
        let Some(proc_fn) = (unsafe { GetProcAddress(hmod, sym.as_ptr()) }) else {
            return Err(MF_UNAVAILABLE_ERR.to_owned());
        };
        const {
            assert!(
                std::mem::size_of::<unsafe extern "system" fn() -> isize>()
                    == std::mem::size_of::<T>()
            );
        }
        Ok(unsafe { std::mem::transmute_copy(&proc_fn) })
    }

    static MF_API: OnceLock<std::result::Result<MfApi, String>> = OnceLock::new();

    pub(super) fn mf_api() -> std::result::Result<&'static MfApi, &'static str> {
        MF_API
            .get_or_init(|| unsafe {
                let mfplat = load_sys_dll("mfplat.dll")?;
                let mfreadwrite = match load_sys_dll("mfreadwrite.dll") {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = FreeLibrary(mfplat);
                        return Err(e);
                    }
                };
                let init = (|| -> std::result::Result<MfApi, String> {
                    Ok(MfApi {
                        mf_startup: load_sym(mfplat, b"MFStartup\0")?,
                        mf_shutdown: load_sym(mfplat, b"MFShutdown\0")?,
                        mf_create_media_type: load_sym(mfplat, b"MFCreateMediaType\0")?,
                        mf_create_sample: load_sym(mfplat, b"MFCreateSample\0")?,
                        mf_create_memory_buffer: load_sym(mfplat, b"MFCreateMemoryBuffer\0")?,
                        mf_create_attributes: load_sym(mfplat, b"MFCreateAttributes\0")?,
                        mf_create_sink_writer_from_url: load_sym(
                            mfreadwrite,
                            b"MFCreateSinkWriterFromURL\0",
                        )?,
                        _mfplat_mod: mfplat as usize,
                        _mfreadwrite_mod: mfreadwrite as usize,
                    })
                })();
                if init.is_err() {
                    let _ = FreeLibrary(mfreadwrite);
                    let _ = FreeLibrary(mfplat);
                }
                init
            })
            .as_ref()
            .map_err(String::as_str)
    }

    #[inline]
    fn check_hr(hr: i32, ctx: &str) -> Result<()> {
        if hr < 0 {
            bail!("{ctx} failed with HRESULT 0x{:08X}", hr as u32);
        }
        Ok(())
    }

    #[inline]
    unsafe fn vtbl_fn<T: Copy>(obj: *mut c_void, slot: usize) -> T {
        let vtbl = unsafe { *(obj as *const *const usize) };
        let fn_ptr = unsafe { *vtbl.add(slot) };
        unsafe { std::mem::transmute_copy(&fn_ptr) }
    }

    struct ComPtr(*mut c_void);

    impl ComPtr {
        fn null() -> Self {
            Self(null_mut())
        }
        fn as_ptr(&self) -> *mut c_void {
            self.0
        }
        fn out_ptr(&mut self) -> *mut *mut c_void {
            &mut self.0
        }
    }

    impl Drop for ComPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let release: unsafe extern "system" fn(*mut c_void) -> u32 = vtbl_fn(self.0, 2);
                    release(self.0);
                }
                self.0 = null_mut();
            }
        }
    }

    #[inline]
    unsafe fn attr_set_u32(obj: *mut c_void, key: &Guid, val: u32, ctx: &str) -> Result<()> {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, u32) -> i32 = unsafe { vtbl_fn(obj, 21) };
        check_hr(unsafe { f(obj, key as *const Guid, val) }, ctx)
    }

    #[inline]
    unsafe fn attr_set_u64(obj: *mut c_void, key: &Guid, val: u64, ctx: &str) -> Result<()> {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, u64) -> i32 = unsafe { vtbl_fn(obj, 22) };
        check_hr(unsafe { f(obj, key as *const Guid, val) }, ctx)
    }

    #[inline]
    unsafe fn attr_set_guid(obj: *mut c_void, key: &Guid, val: &Guid, ctx: &str) -> Result<()> {
        let f: unsafe extern "system" fn(*mut c_void, *const Guid, *const Guid) -> i32 = unsafe { vtbl_fn(obj, 24) };
        check_hr(unsafe { f(obj, key as *const Guid, val as *const Guid) }, ctx)
    }

    #[inline]
    const fn pack_two_u32(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    pub struct MfMp4Encoder {
        mf: &'static MfApi,
        writer: Option<ComPtr>,
        video_stream_idx: u32,
        audio_stream_idx: u32,
        width: u32,
        height: u32,
        fps: u32,
        sample_rate: u32,
        mf_started: bool,
        co_owned: bool,
    }

    impl MfMp4Encoder {
        pub fn create(
            path: &Path,
            width: u32,
            height: u32,
            fps: u32,
            sample_rate: u32,
        ) -> Result<Self> {
            if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
                bail!("MP4 dimensions must be positive even integers, got {width}x{height}");
            }
            if fps == 0 || sample_rate == 0 {
                bail!("Invalid fps={fps} or sample_rate={sample_rate}");
            }
            let mf = mf_api().map_err(|e| anyhow::anyhow!("{e}"))?;
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }

            let co_hr = unsafe {
                windows_sys::Win32::System::Com::CoInitializeEx(
                    null_mut(),
                    windows_sys::Win32::System::Com::COINIT_MULTITHREADED as u32,
                )
            };
            let co_owned = match co_hr {
                S_OK | S_FALSE => true,
                RPC_E_CHANGED_MODE => false,
                hr => {
                    check_hr(hr, "CoInitializeEx")?;
                    false
                }
            };

            let mut guard = Self {
                mf,
                writer: None,
                video_stream_idx: 0,
                audio_stream_idx: 0,
                width,
                height,
                fps,
                sample_rate,
                mf_started: false,
                co_owned,
            };

            check_hr(unsafe { (mf.mf_startup)(MF_VERSION, MFSTARTUP_NOSOCKET) }, "MFStartup")?;
            guard.mf_started = true;

            let mut attrs = ComPtr::null();
            check_hr(unsafe { (mf.mf_create_attributes)(attrs.out_ptr(), 2) }, "MFCreateAttributes")?;
            unsafe {
                attr_set_u32(
                    attrs.as_ptr(),
                    &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                    1,
                    "MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS",
                )?;
                attr_set_u32(
                    attrs.as_ptr(),
                    &MF_SINK_WRITER_DISABLE_THROTTLING,
                    1,
                    "MF_SINK_WRITER_DISABLE_THROTTLING",
                )?;
            }

            let wide_path: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            let mut writer = ComPtr::null();
            check_hr(
                unsafe {
                    (mf.mf_create_sink_writer_from_url)(
                        wide_path.as_ptr(),
                        null_mut(),
                        attrs.as_ptr(),
                        writer.out_ptr(),
                    )
                },
                "MFCreateSinkWriterFromURL",
            )?;

            let add_stream: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u32) -> i32 =
                unsafe { vtbl_fn(writer.as_ptr(), 3) };
            let set_input: unsafe extern "system" fn(
                *mut c_void,
                u32,
                *mut c_void,
                *mut c_void,
            ) -> i32 = unsafe { vtbl_fn(writer.as_ptr(), 4) };
            let begin_writing: unsafe extern "system" fn(*mut c_void) -> i32 =
                unsafe { vtbl_fn(writer.as_ptr(), 5) };

            // Video output (H.264)
            let mut vid_out = ComPtr::null();
            check_hr(unsafe { (mf.mf_create_media_type)(vid_out.out_ptr()) }, "MFCreateMediaType(vid_out)")?;
            unsafe {
                attr_set_guid(vid_out.as_ptr(), &MF_MT_MAJOR_TYPE, &MFMediaType_Video, "vid_out major")?;
                attr_set_guid(vid_out.as_ptr(), &MF_MT_SUBTYPE, &MFVideoFormat_H264, "vid_out h264")?;
                attr_set_u32(vid_out.as_ptr(), &MF_MT_AVG_BITRATE, 6_000_000, "vid_out bitrate")?;
                attr_set_u32(vid_out.as_ptr(), &MF_MT_INTERLACE_MODE, 2, "vid_out interlace")?;
                attr_set_u64(
                    vid_out.as_ptr(),
                    &MF_MT_FRAME_SIZE,
                    pack_two_u32(width, height),
                    "vid_out frame size",
                )?;
                attr_set_u64(
                    vid_out.as_ptr(),
                    &MF_MT_FRAME_RATE,
                    pack_two_u32(fps, 1),
                    "vid_out frame rate",
                )?;
                attr_set_u64(
                    vid_out.as_ptr(),
                    &MF_MT_PIXEL_ASPECT_RATIO,
                    pack_two_u32(1, 1),
                    "vid_out aspect",
                )?;
            }
            let mut v_idx = 0u32;
            check_hr(
                unsafe { add_stream(writer.as_ptr(), vid_out.as_ptr(), &mut v_idx) },
                "AddStream(video)",
            )?;

            // Video input (NV12)
            let mut vid_in = ComPtr::null();
            check_hr(unsafe { (mf.mf_create_media_type)(vid_in.out_ptr()) }, "MFCreateMediaType(vid_in)")?;
            unsafe {
                attr_set_guid(vid_in.as_ptr(), &MF_MT_MAJOR_TYPE, &MFMediaType_Video, "vid_in major")?;
                attr_set_guid(vid_in.as_ptr(), &MF_MT_SUBTYPE, &MFVideoFormat_NV12, "vid_in nv12")?;
                attr_set_u32(vid_in.as_ptr(), &MF_MT_INTERLACE_MODE, 2, "vid_in interlace")?;
                attr_set_u64(
                    vid_in.as_ptr(),
                    &MF_MT_FRAME_SIZE,
                    pack_two_u32(width, height),
                    "vid_in frame size",
                )?;
                attr_set_u64(
                    vid_in.as_ptr(),
                    &MF_MT_FRAME_RATE,
                    pack_two_u32(fps, 1),
                    "vid_in frame rate",
                )?;
                attr_set_u64(
                    vid_in.as_ptr(),
                    &MF_MT_PIXEL_ASPECT_RATIO,
                    pack_two_u32(1, 1),
                    "vid_in aspect",
                )?;
            }
            check_hr(
                unsafe { set_input(writer.as_ptr(), v_idx, vid_in.as_ptr(), null_mut()) },
                "SetInputMediaType(video)",
            )?;

            // Audio output (AAC 192 kbps stereo)
            let mut aud_out = ComPtr::null();
            check_hr(unsafe { (mf.mf_create_media_type)(aud_out.out_ptr()) }, "MFCreateMediaType(aud_out)")?;
            unsafe {
                attr_set_guid(aud_out.as_ptr(), &MF_MT_MAJOR_TYPE, &MFMediaType_Audio, "aud_out major")?;
                attr_set_guid(aud_out.as_ptr(), &MF_MT_SUBTYPE, &MFAudioFormat_AAC, "aud_out aac")?;
                attr_set_u32(aud_out.as_ptr(), &MF_MT_AUDIO_BITS_PER_SAMPLE, 16, "aud_out bits")?;
                attr_set_u32(
                    aud_out.as_ptr(),
                    &MF_MT_AUDIO_SAMPLES_PER_SECOND,
                    sample_rate,
                    "aud_out sr",
                )?;
                attr_set_u32(aud_out.as_ptr(), &MF_MT_AUDIO_NUM_CHANNELS, 2, "aud_out ch")?;
                attr_set_u32(
                    aud_out.as_ptr(),
                    &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                    24_000,
                    "aud_out avg bytes",
                )?;
                attr_set_u32(aud_out.as_ptr(), &MF_MT_AAC_PAYLOAD_TYPE, 0, "aud_out payload")?;
            }
            let mut a_idx = 0u32;
            check_hr(
                unsafe { add_stream(writer.as_ptr(), aud_out.as_ptr(), &mut a_idx) },
                "AddStream(audio)",
            )?;

            // Audio input (16-bit PCM stereo)
            let mut aud_in = ComPtr::null();
            check_hr(unsafe { (mf.mf_create_media_type)(aud_in.out_ptr()) }, "MFCreateMediaType(aud_in)")?;
            unsafe {
                attr_set_guid(aud_in.as_ptr(), &MF_MT_MAJOR_TYPE, &MFMediaType_Audio, "aud_in major")?;
                attr_set_guid(aud_in.as_ptr(), &MF_MT_SUBTYPE, &MFAudioFormat_PCM, "aud_in pcm")?;
                attr_set_u32(aud_in.as_ptr(), &MF_MT_AUDIO_BITS_PER_SAMPLE, 16, "aud_in bits")?;
                attr_set_u32(
                    aud_in.as_ptr(),
                    &MF_MT_AUDIO_SAMPLES_PER_SECOND,
                    sample_rate,
                    "aud_in sr",
                )?;
                attr_set_u32(aud_in.as_ptr(), &MF_MT_AUDIO_NUM_CHANNELS, 2, "aud_in ch")?;
                attr_set_u32(aud_in.as_ptr(), &MF_MT_AUDIO_BLOCK_ALIGNMENT, 4, "aud_in align")?;
                let avg_bytes_per_sec = sample_rate
                    .checked_mul(4)
                    .ok_or_else(|| anyhow::anyhow!("audio sample_rate overflow: {sample_rate}"))?;
                attr_set_u32(
                    aud_in.as_ptr(),
                    &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                    avg_bytes_per_sec,
                    "aud_in avg bytes",
                )?;
                attr_set_u32(aud_in.as_ptr(), &MF_MT_ALL_SAMPLES_INDEPENDENT, 1, "aud_in indep")?;
                attr_set_u32(aud_in.as_ptr(), &MF_MT_FIXED_SIZE_SAMPLES, 1, "aud_in fixed")?;
            }
            check_hr(
                unsafe { set_input(writer.as_ptr(), a_idx, aud_in.as_ptr(), null_mut()) },
                "SetInputMediaType(audio)",
            )?;

            check_hr(unsafe { begin_writing(writer.as_ptr()) }, "BeginWriting")?;

            guard.writer = Some(writer);
            guard.video_stream_idx = v_idx;
            guard.audio_stream_idx = a_idx;
            Ok(guard)
        }

        fn write_sample_bytes(&self, stream_idx: u32, payload: &[u8], pts_hns: i64, dur_hns: i64) -> Result<()> {
            let Some(ref writer) = self.writer else {
                bail!("IMFSinkWriter already finalized");
            };
            let len = u32::try_from(payload.len())
                .map_err(|_| anyhow::anyhow!("media sample payload exceeds u32::MAX"))?;
            let mut buf = ComPtr::null();
            check_hr(
                unsafe { (self.mf.mf_create_memory_buffer)(len, buf.out_ptr()) },
                "MFCreateMemoryBuffer",
            )?;

            unsafe {
                let lock: unsafe extern "system" fn(
                    *mut c_void,
                    *mut *mut u8,
                    *mut u32,
                    *mut u32,
                ) -> i32 = vtbl_fn(buf.as_ptr(), 3);
                let unlock: unsafe extern "system" fn(*mut c_void) -> i32 = vtbl_fn(buf.as_ptr(), 4);
                let set_len: unsafe extern "system" fn(*mut c_void, u32) -> i32 =
                    vtbl_fn(buf.as_ptr(), 6);

                let mut data_ptr: *mut u8 = null_mut();
                check_hr(
                    lock(buf.as_ptr(), &mut data_ptr, null_mut(), null_mut()),
                    "IMFMediaBuffer::Lock",
                )?;
                if !payload.is_empty() {
                    if data_ptr.is_null() {
                        let _ = unlock(buf.as_ptr());
                        bail!("IMFMediaBuffer::Lock returned null pointer");
                    }
                    std::ptr::copy_nonoverlapping(payload.as_ptr(), data_ptr, payload.len());
                }
                check_hr(unlock(buf.as_ptr()), "IMFMediaBuffer::Unlock")?;
                check_hr(set_len(buf.as_ptr(), len), "IMFMediaBuffer::SetCurrentLength")?;
            }

            let mut sample = ComPtr::null();
            check_hr(unsafe { (self.mf.mf_create_sample)(sample.out_ptr()) }, "MFCreateSample")?;
            unsafe {
                let set_time: unsafe extern "system" fn(*mut c_void, i64) -> i32 =
                    vtbl_fn(sample.as_ptr(), 36);
                let set_dur: unsafe extern "system" fn(*mut c_void, i64) -> i32 =
                    vtbl_fn(sample.as_ptr(), 38);
                let add_buf: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
                    vtbl_fn(sample.as_ptr(), 42);
                let write_sample: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> i32 =
                    vtbl_fn(writer.as_ptr(), 6);

                check_hr(add_buf(sample.as_ptr(), buf.as_ptr()), "IMFSample::AddBuffer")?;
                check_hr(set_time(sample.as_ptr(), pts_hns), "IMFSample::SetSampleTime")?;
                check_hr(set_dur(sample.as_ptr(), dur_hns), "IMFSample::SetSampleDuration")?;
                check_hr(
                    write_sample(writer.as_ptr(), stream_idx, sample.as_ptr()),
                    "IMFSinkWriter::WriteSample",
                )?;
            }
            Ok(())
        }

        pub fn write_rgba_frame(&mut self, rgba: &[u8], frame_index: u64) -> Result<()> {
            let nv12 = rgba_to_nv12_bt709(rgba, self.width, self.height)?;
            let dur_hns = (10_000_000_u64 / self.fps as u64) as i64;
            let pts_hns = ((frame_index * 10_000_000_u64) / self.fps as u64) as i64;
            self.write_sample_bytes(self.video_stream_idx, &nv12, pts_hns, dur_hns)
        }

        pub fn write_audio_pcm_i16(
            &mut self,
            stereo_samples: &[i16],
            sample_offset: u64,
        ) -> Result<()> {
            super::validate_stereo_pcm(stereo_samples)?;
            if stereo_samples.is_empty() {
                return Ok(());
            }
            // Write in ~0.1s stereo chunks (4800 stereo frames = 9600 i16 samples)
            let chunk_elems = (self.sample_rate as usize / 10).max(480) * 2;
            let mut cur_frame = sample_offset;
            for chunk in stereo_samples.chunks(chunk_elems) {
                let frame_count = (chunk.len() / 2) as u64;
                let mut bytes = Vec::with_capacity(chunk.len() * 2);
                for &s in chunk {
                    bytes.extend_from_slice(&s.to_le_bytes());
                }
                let pts_hns = ((cur_frame * 10_000_000_u64) / self.sample_rate as u64) as i64;
                let dur_hns = ((frame_count * 10_000_000_u64) / self.sample_rate as u64) as i64;
                self.write_sample_bytes(self.audio_stream_idx, &bytes, pts_hns, dur_hns)?;
                cur_frame += frame_count;
            }
            Ok(())
        }

        pub fn finish(mut self) -> Result<()> {
            if let Some(writer) = self.writer.take() {
                let finalize: unsafe extern "system" fn(*mut c_void) -> i32 =
                    unsafe { vtbl_fn(writer.as_ptr(), 11) };
                check_hr(unsafe { finalize(writer.as_ptr()) }, "IMFSinkWriter::Finalize")?;
                drop(writer);
            }
            Ok(())
        }
    }

    impl Drop for MfMp4Encoder {
        fn drop(&mut self) {
            drop(self.writer.take());
            if self.mf_started {
                unsafe {
                    let _ = (self.mf.mf_shutdown)();
                }
                self.mf_started = false;
            }
            if self.co_owned {
                unsafe {
                    windows_sys::Win32::System::Com::CoUninitialize();
                }
                self.co_owned = false;
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use anyhow::{Result, bail};
    use std::path::Path;

    pub struct MfMp4Encoder;

    impl MfMp4Encoder {
        pub fn create(
            _path: &Path,
            _width: u32,
            _height: u32,
            _fps: u32,
            _sample_rate: u32,
        ) -> Result<Self> {
            bail!("Windows Media Foundation MP4 encoder is only available on Windows")
        }

        pub fn write_rgba_frame(&mut self, _rgba: &[u8], _frame_index: u64) -> Result<()> {
            bail!("Windows Media Foundation MP4 encoder is only available on Windows")
        }

        pub fn write_audio_pcm_i16(
            &mut self,
            _stereo_samples: &[i16],
            _sample_offset: u64,
        ) -> Result<()> {
            bail!("Windows Media Foundation MP4 encoder is only available on Windows")
        }

        pub fn finish(self) -> Result<()> {
            bail!("Windows Media Foundation MP4 encoder is only available on Windows")
        }
    }
}

pub use imp::MfMp4Encoder;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_to_nv12_bt709_converts_pure_colors_and_dimensions() {
        let rgba = vec![255u8, 255, 255, 255].repeat(4 * 4);
        let nv12 = rgba_to_nv12_bt709(&rgba, 4, 4).unwrap();
        assert_eq!(nv12.len(), 4 * 4 * 3 / 2);
        assert!(nv12[0] >= 230 && nv12[0] <= 235);
    }

    #[cfg(windows)]
    #[test]
    fn mf_mp4_encoder_writes_valid_1080p_30fps_h264_aac_mp4_container() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("timelapse.mp4");
        let mut enc = MfMp4Encoder::create(&out, 1080, 1080, 30, 48_000).unwrap();
        let frame = vec![128u8; 1080 * 1080 * 4];
        for i in 0..30 {
            enc.write_rgba_frame(&frame, i).unwrap();
        }
        let audio = crate::clip_music::synthesize_lofi_stereo_48k(1.0, 42);
        enc.write_audio_pcm_i16(&audio, 0).unwrap();
        enc.finish().unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.len() > 4096);
        assert_eq!(&bytes[4..8], b"ftyp", "output must be a real ISO BMFF MP4 file");
        assert!(bytes.windows(4).any(|w| w == b"moov"));
        assert!(bytes.windows(4).any(|w| w == b"avc1"));
        assert!(bytes.windows(4).any(|w| w == b"mp4a"));
    }

    #[cfg(windows)]
    #[test]
    fn odd_stereo_pcm_slice_is_rejected() {
        assert!(validate_stereo_pcm(&[0i16; 3]).is_err());
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("odd.mp4");
        let mut enc = MfMp4Encoder::create(&out, 64, 64, 30, 48_000).unwrap();
        assert!(
            enc.write_audio_pcm_i16(&[0i16; 3], 0).is_err(),
            "odd stereo PCM sample count must be rejected"
        );
    }

    #[test]
    fn rgba_to_nv12_rejects_overflow_dimensions() {
        assert!(rgba_to_nv12_bt709(&[], 0x8000_0000, 0x8000_0000).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn dynamic_mf_api_resolves_or_returns_structured_error_without_panic() {
        let res = imp::mf_api();
        if let Err(msg) = &res {
            assert!(msg.contains("Media Foundation unavailable"), "unexpected error: {msg}");
        } else {
            assert!(res.is_ok());
        }
    }
}
