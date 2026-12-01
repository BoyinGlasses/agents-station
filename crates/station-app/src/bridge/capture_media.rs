use super::*;

#[derive(Debug, Clone)]
pub(super) struct PendingPhotoJob {
    pub(super) size: PhotoSize,
    pub(super) shots_dir: PathBuf,
    pub(super) assets_dir: PathBuf,
    pub(super) title: String,
    pub(super) show_names: bool,
    pub(super) show_mark: bool,
    pub(super) tags: Vec<station_canvas2d::PhotoNameTag>,
    pub(super) frames_until_shoot: u8,
}

#[derive(Resource, Default)]
pub(super) struct PendingPhotoCapture(pub(super) Option<PendingPhotoJob>);

pub(super) struct PendingTimelapseJob {
    pub(super) total_frames: u32,
    pub(super) captured_frames: u32,
    pub(super) frame_interval_sec: f32,
    pub(super) elapsed_since_last: f32,
    pub(super) frame_tx: Option<std::sync::mpsc::SyncSender<Image>>,
    pub(super) cancel_flag: Arc<std::sync::atomic::AtomicBool>,
    pub(super) is_timelapse: bool,
}

#[derive(Resource, Default)]
pub(super) struct PendingTimelapseCapture(pub(super) Option<PendingTimelapseJob>);


pub(super) fn drive_pending_photo_capture(
    mut commands: Commands,
    bridge: Res<LiveServerBridge>,
    mut ui: ResMut<UiState>,
    mut pending: ResMut<PendingPhotoCapture>,
) {
    if let Some(job) = pending.0.as_mut() {
        if job.frames_until_shoot > 0 {
            job.frames_until_shoot -= 1;
            return;
        }
        let job = pending.0.take().expect("checked Some");
        let toast_tx = bridge.toast_tx.clone();
        commands
            .spawn(Screenshot::primary_window())
            .observe(move |trigger: Trigger<ScreenshotCaptured>| {
                let raw_img = trigger.event().0.clone();
                let job = job.clone();
                let toast_tx = toast_tx.clone();
                std::thread::spawn(move || {
                    if let Ok(dyn_img) = raw_img.try_into_dynamic() {
                        let rgba = dyn_img.to_rgba8();
                        let (target_w, target_h) =
                            job.size.target_dimensions(rgba.width(), rgba.height());
                        let mut out_rgba = if (target_w, target_h) == (rgba.width(), rgba.height()) {
                            rgba
                        } else {
                            image::imageops::resize(
                                &rgba,
                                target_w,
                                target_h,
                                image::imageops::FilterType::Lanczos3,
                            )
                        };
                        if job.show_names || job.show_mark {
                            let mut fonts =
                                station_canvas2d::FontEngine::from_assets_dir(&job.assets_dir);
                            let tags = if job.show_names { job.tags.as_slice() } else { &[] };
                            let mark = job.show_mark.then_some("Agents Station");
                            station_canvas2d::paint_photo_overlays(
                                out_rgba.as_mut(),
                                target_w,
                                target_h,
                                tags,
                                mark,
                                &mut fonts,
                            );
                        }
                        let _ = std::fs::create_dir_all(&job.shots_dir);
                        let fname = format!("shot-{target_w}x{target_h}-{}.png", now_ms());
                        let shot_path = job.shots_dir.join(&fname);
                        let saved = out_rgba.save(&shot_path).is_ok();
                        drop(out_rgba);
                        if saved {
                            let _ = toast_tx.try_send((
                                job.title,
                                format!("shots/{fname} ({target_w}x{target_h})"),
                            ));
                        }
                    }
                });
            });
    }
    if ui.photo_capture_hide_frames > 0 {
        ui.photo_capture_hide_frames -= 1;
    }
}

pub(super) fn timelapse_dimensions(shape: ClipShape) -> (u32, u32) {
    match shape {
        ClipShape::Square => (1080, 1080),
        ClipShape::Tall => (1080, 1920),
    }
}

#[cfg(not(windows))]
pub(super) fn write_timelapse_wav_if_enabled(path: &std::path::Path) -> bool {
    let wav = crate::clip_music::generate_lofi_wav(15.0, station_3d::audio::SAMPLE_RATE);
    let ok = std::fs::write(path, &wav).is_ok();
    drop(wav);
    ok
}

pub(super) fn paint_timelapse_overlay_frame(
    w: u32,
    h: u32,
    frame_idx: u32,
    total_frames: u32,
    sessions_count: usize,
    fonts: &mut station_canvas2d::FontEngine,
) -> Vec<u8> {
    let mut c = station_canvas2d::Canvas2d::new(w, h);
    let prog = (frame_idx as f32 / total_frames.saturating_sub(1).max(1) as f32).clamp(0.0, 1.0);
    let is_intro = prog < 0.2;
    let is_outro = prog >= 0.82;
    let dusk = prog >= 0.66;

    let top = if dusk {
        station_canvas2d::hex("#0D1322")
    } else {
        station_canvas2d::hex("#1C2B48")
    };
    let bot = if dusk {
        station_canvas2d::hex("#080C15")
    } else {
        station_canvas2d::hex("#121A2C")
    };
    c.linear_gradient_rect(
        0.0,
        0.0,
        w as f32,
        h as f32,
        (0.0, 0.0),
        (0.0, h as f32),
        &[(0.0, top), (1.0, bot)],
    );

    // Architectural desk grid silhouette moving smoothly across camera orbit
    let theta = prog * std::f32::consts::TAU * 0.35;
    let cx0 = w as f32 * 0.5 + theta.cos() * (w as f32 * 0.08);
    let cy0 = h as f32 * 0.52 + theta.sin() * (h as f32 * 0.04);
    for row in 0..3 {
        for col in 0..3 {
            let bx = cx0 + (col as f32 - 1.0) * (w as f32 * 0.19);
            let by = cy0 + (row as f32 - 1.0) * (h as f32 * 0.14);
            c.round_rect(
                bx - 48.0,
                by - 24.0,
                96.0,
                48.0,
                10.0,
                if dusk { [34, 46, 70, 230] } else { [54, 72, 102, 235] },
            );
            c.fill_circle(bx, by - 4.0, 14.0, station_canvas2d::hex("#EF8A5F"));
        }
    }

    let hour = 8 + (prog * 15.0).round() as u32;
    let clock = format!("{hour:02}:00");
    c.round_rect(28.0, 28.0, 140.0, 44.0, 22.0, [14, 19, 27, 220]);
    fonts.draw_text(
        &mut c,
        &clock,
        98.0,
        38.0,
        24.0,
        station_canvas2d::hex("#FFD166"),
        station_canvas2d::TextAlign::Center,
        None,
        true,
        true,
    );

    let caption = if is_intro {
        format!("Agents Station · {sessions_count} sessions")
    } else if is_outro {
        "Agents Station · Day in review".to_owned()
    } else {
        format!("Agents Station · Live Timelapse ({sessions_count})")
    };
    c.round_rect(
        w as f32 * 0.5 - 240.0,
        h as f32 - 86.0,
        480.0,
        48.0,
        14.0,
        [14, 19, 27, 210],
    );
    fonts.draw_text(
        &mut c,
        &caption,
        w as f32 * 0.5,
        h as f32 - 72.0,
        20.0,
        station_canvas2d::hex("#E8ECF4"),
        station_canvas2d::TextAlign::Center,
        Some(w as f32 - 48.0),
        true,
        false,
    );
    c.into_surface().rgba
}

/// Encodes a clean H.264+AAC MP4 timelapse on Windows (zero external binaries).
pub fn export_headless_timelapse_mp4(
    mp4_path: &std::path::Path,
    shape: ClipShape,
    music: bool,
    sessions_count: usize,
    total_frames: u32,
    assets_dir: &std::path::Path,
) -> anyhow::Result<()> {
    let (w, h) = timelapse_dimensions(shape);
    let mut fonts = station_canvas2d::FontEngine::from_assets_dir(assets_dir);
    let mut enc = crate::mp4_mux::MfMp4Encoder::create(
        mp4_path,
        w,
        h,
        30,
        station_3d::audio::SAMPLE_RATE,
    )?;
    for f in 0..total_frames.max(1) {
        let rgba = paint_timelapse_overlay_frame(w, h, f, total_frames, sessions_count, &mut fonts);
        enc.write_rgba_frame(&rgba, f as u64)?;
    }
    let dur_secs = (total_frames.max(1) as f32 / 30.0).max(0.5);
    let pcm = if music {
        crate::clip_music::synthesize_lofi_stereo_48k(dur_secs, 7)
    } else {
        vec![0i16; (dur_secs * 48_000.0).round() as usize * 2]
    };
    enc.write_audio_pcm_i16(&pcm, 0)?;
    enc.finish()?;
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn write_headless_timelapse_gif(
    gif_path: &std::path::Path,
    shape: ClipShape,
    ui: &UiState,
    shared_fonts: Option<&mut station_3d::SharedFontEngine>,
    assets_dir: &std::path::Path,
) -> bool {
    let (w, h) = timelapse_dimensions(shape);
    let Ok(file) = std::fs::File::create(gif_path) else {
        return false;
    };
    let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(file, 20);
    let _ = encoder.set_repeat(image::codecs::gif::Repeat::Infinite);
    let mut fallback_fonts = if shared_fonts.is_none() {
        Some(station_canvas2d::FontEngine::from_assets_dir(assets_dir))
    } else {
        None
    };
    let fonts = match shared_fonts {
        Some(sf) => sf.get_or_init(),
        None => fallback_fonts.as_mut().expect("fallback fonts"),
    };

    const FRAMES: u32 = 15;
    for f in 0..FRAMES {
        let rgba_raw = paint_timelapse_overlay_frame(w, h, f, FRAMES, ui.sessions.len(), fonts);
        let Some(rgba) = image::RgbaImage::from_raw(w, h, rgba_raw) else {
            return false;
        };
        let frame = image::Frame::from_parts(
            rgba,
            0,
            0,
            image::Delay::from_numer_denom_ms(1000, 1),
        );
        if encoder.encode_frame(frame).is_err() {
            return false;
        }
    }
    true
}

#[cfg(windows)]
fn complete_timelapse_encoding(
    result: anyhow::Result<()>,
    mp4_path: &std::path::Path,
    title: String,
    toast_tx: &mpsc::Sender<(String, String)>,
    cancel_flag: &std::sync::atomic::AtomicBool,
) {
    let error = result.err();
    if error.is_some() {
        cancel_flag.store(true, std::sync::atomic::Ordering::Release);
    }
    if cancel_flag.load(std::sync::atomic::Ordering::Acquire) {
        // The Result closure drops the encoder so Windows can delete the partial file.
        let _ = std::fs::remove_file(mp4_path);
        if let Some(error) = error {
            let _ = toast_tx.try_send((title, format!("Capture failed: {error:#}")));
        }
        return;
    }
    let name = mp4_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("timelapse.mp4");
    let _ = toast_tx.try_send((title, format!("shots/{name}")));
}

#[cfg(windows)]
pub(super) fn spawn_timelapse_encoder_worker(
    shape: ClipShape,
    music: bool,
    mp4_path: PathBuf,
    _wav_path: Option<PathBuf>,
    title: String,
    toast_tx: mpsc::Sender<(String, String)>,
    cancel_flag: Arc<std::sync::atomic::AtomicBool>,
) -> Option<std::sync::mpsc::SyncSender<Image>> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Image>(2);
    let (tw, th) = timelapse_dimensions(shape);
    let spawn_cancel = Arc::clone(&cancel_flag);
    let spawn_toast = toast_tx.clone();
    let spawn_title = title.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("station-timelapse-mp4-encoder".to_owned())
        .spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let mut enc = crate::mp4_mux::MfMp4Encoder::create(
                    &mp4_path,
                    tw,
                    th,
                    30,
                    station_3d::audio::SAMPLE_RATE,
                )?;
                let mut frame_idx = 0u64;
                for raw_img in rx {
                    if cancel_flag.load(std::sync::atomic::Ordering::Acquire) {
                        return Ok(());
                    }
                    let dyn_img = raw_img.try_into_dynamic()?;
                    let resized =
                        dyn_img.resize_to_fill(tw, th, image::imageops::FilterType::Triangle);
                    let rgba = resized.to_rgba8();
                    enc.write_rgba_frame(rgba.as_raw(), frame_idx)?;
                    frame_idx += 1;
                }
                if cancel_flag.load(std::sync::atomic::Ordering::Acquire) {
                    return Ok(());
                }
                let dur_secs = (frame_idx.max(1) as f32 / 30.0).max(0.5);
                let pcm = if music {
                    crate::clip_music::synthesize_lofi_stereo_48k(dur_secs, 7)
                } else {
                    vec![0i16; (dur_secs * 48_000.0).round() as usize * 2]
                };
                enc.write_audio_pcm_i16(&pcm, 0)?;
                enc.finish()
            })();
            complete_timelapse_encoding(result, &mp4_path, title, &toast_tx, &cancel_flag);
        })
    {
        spawn_cancel.store(true, std::sync::atomic::Ordering::Release);
        let _ = spawn_toast.try_send((spawn_title, format!("Capture failed: {error}")));
        return None;
    }
    Some(tx)
}

#[cfg(not(windows))]
pub(super) fn spawn_timelapse_encoder_worker(
    shape: ClipShape,
    music: bool,
    gif_path: PathBuf,
    wav_path: Option<PathBuf>,
    title: String,
    toast_tx: mpsc::Sender<(String, String)>,
    cancel_flag: Arc<std::sync::atomic::AtomicBool>,
) -> Option<std::sync::mpsc::SyncSender<Image>> {
    let file = std::fs::File::create(&gif_path).ok()?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Image>(1);
    let (tw, th) = timelapse_dimensions(shape);
    std::thread::Builder::new()
        .name("station-timelapse-encoder".to_owned())
        .spawn(move || {
            let mut enc = image::codecs::gif::GifEncoder::new_with_speed(file, 20);
            let _ = enc.set_repeat(image::codecs::gif::Repeat::Infinite);
            for raw_img in rx {
                if cancel_flag.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                if let Ok(dyn_img) = raw_img.try_into_dynamic() {
                    let resized =
                        dyn_img.resize_to_fill(tw, th, image::imageops::FilterType::Triangle);
                    let frame = image::Frame::from_parts(
                        resized.to_rgba8(),
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(1000, 1),
                    );
                    let _ = enc.encode_frame(frame);
                }
            }
            drop(enc);
            if cancel_flag.load(std::sync::atomic::Ordering::Acquire) {
                let _ = std::fs::remove_file(&gif_path);
                if let Some(wp) = wav_path {
                    let _ = std::fs::remove_file(wp);
                }
                return;
            }
            let gif_name = gif_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("timelapse.gif")
                .to_owned();
            let mut detail = format!("shots/{gif_name}");
            if music
                && let Some(wp) = wav_path
                && write_timelapse_wav_if_enabled(&wp)
                && let Some(wn) = wp.file_name().and_then(|s| s.to_str())
            {
                detail = format!("shots/{gif_name} + shots/{wn}");
            }
            let _ = toast_tx.try_send((title, detail));
        })
        .ok()?;
    Some(tx)
}

pub(super) fn drive_pending_timelapse_capture(
    mut commands: Commands,
    time: Res<Time>,
    mut ui: ResMut<UiState>,
    mut pending: ResMut<PendingTimelapseCapture>,
    mut rig: Option<ResMut<station_3d::camera::CameraRig>>,
    mut lighting: Option<ResMut<station_3d::lights::LightingState>>,
) {
    let Some(job) = pending.0.as_mut() else {
        return;
    };

    if job.cancel_flag.load(std::sync::atomic::Ordering::Acquire) {
        pending.0.take();
        ui.timelapse_recording = false;
        ui.replay_recording = false;
        ui.timelapse_progress = 0.0;
        ui.timelapse_elapsed_sec = 0;
        return;
    }

    if job.captured_frames >= job.total_frames {
        // Dropping `frame_tx` closes the bounded channel so the MP4 encoder flushes cleanly.
        let done = pending.0.take();
        ui.timelapse_recording = false;
        ui.timelapse_progress = 1.0;
        let total_secs = done
            .as_ref()
            .map(|j| ((j.total_frames as f32) * j.frame_interval_sec).round() as u32)
            .unwrap_or(15);
        ui.timelapse_elapsed_sec = total_secs;
        if done.is_some_and(|j| !j.is_timelapse) {
            ui.replay_recording = false;
        }
        return;
    }

    job.elapsed_since_last += time.delta_secs();
    if job.elapsed_since_last < job.frame_interval_sec {
        return;
    }
    let Some(frame_tx) = job.frame_tx.clone() else {
        let done = pending.0.take();
        ui.timelapse_recording = false;
        if done.is_some_and(|j| !j.is_timelapse) {
            ui.replay_recording = false;
        }
        return;
    };
    job.elapsed_since_last = 0.0;
    job.captured_frames += 1;
    let frac = (job.captured_frames as f32 / job.total_frames.max(1) as f32).clamp(0.0, 1.0);
    if job.is_timelapse {
        if let Some(r) = rig.as_deref_mut() {
            r.yaw += 0.012;
        }
        if let Some(l) = lighting.as_deref_mut() {
            l.night = frac >= 0.66;
        }
    }
    let total_secs = ((job.total_frames as f32) * job.frame_interval_sec).round() as u32;
    ui.timelapse_progress = frac;
    ui.timelapse_elapsed_sec = (frac * total_secs as f32).round() as u32;

    commands
        .spawn(Screenshot::primary_window())
        .observe(move |trigger: Trigger<ScreenshotCaptured>| {
            let _ = frame_tx.try_send(trigger.event().0.clone());
        });
}

pub(super) fn load_or_render_wrapped_hero_shot(
    shots_dir: &std::path::Path,
    assets_dir: &std::path::Path,
    sessions_count: usize,
) -> Option<station_canvas2d::RgbaSurface> {
    if let Ok(entries) = std::fs::read_dir(shots_dir) {
        let mut latest: Option<(std::time::SystemTime, PathBuf)> = None;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("shot-") && n.ends_with(".png"))
                && let Ok(meta) = entry.metadata()
                && let Ok(mod_t) = meta.modified()
                && latest.as_ref().is_none_or(|(bt, _)| mod_t > *bt)
            {
                latest = Some((mod_t, p));
            }
        }
        if let Some((_, best_path)) = latest
            && let Ok(img) = image::open(&best_path)
        {
            let resized = img.resize_to_fill(960, 470, image::imageops::FilterType::Triangle);
            let rgba = resized.to_rgba8();
            return Some(station_canvas2d::RgbaSurface {
                width: 960,
                height: 470,
                rgba: rgba.into_raw(),
            });
        }
    }
    let mut fonts = station_canvas2d::FontEngine::from_assets_dir(assets_dir);
    let rgba = paint_timelapse_overlay_frame(960, 470, 20, 60, sessions_count, &mut fonts);
    Some(station_canvas2d::RgbaSurface {
        width: 960,
        height: 470,
        rgba,
    })
}

pub(super) fn build_wrapped_card_input(
    ui: &UiState,
    i18n: &I18nStore,
    shots_dir: Option<&std::path::Path>,
    assets_dir: Option<&std::path::Path>,
) -> station_canvas2d::WrappedCardInput {
    let w = &ui.wrapped;
    let date_range = station_ui::drawers::modals::format_wrapped_date_range(w, i18n);
    let hours_headline =
        station_ui::drawers::modals::format_wrapped_hours_key("wrapped.hours", w.hours_sum, i18n);
    let worked_line =
        station_ui::drawers::modals::format_wrapped_hours_key("wrapped.worked", w.hours_wall, i18n);
    let waited_str =
        station_ui::drawers::modals::format_wrapped_hours_key("wrapped.waited", w.wait_hours, i18n);
    let sess_str = i18n.tr_vars(
        "wrapped.sessions",
        &[
            ("n", &w.sessions.to_string()),
            ("c", &w.sessions.to_string()),
        ],
    );
    let highlights =
        station_ui::drawers::modals::format_wrapped_highlights(w, ui.streamer_mode, i18n);
    let office_shot = match (shots_dir, assets_dir) {
        (Some(sd), Some(ad)) => load_or_render_wrapped_hero_shot(sd, ad, w.sessions as usize),
        _ => None,
    };

    station_canvas2d::WrappedCardInput {
        brand_title: "Agents Station".to_owned(),
        date_range,
        heading: i18n.tr("wrapped.title"),
        hours_headline,
        worked_line,
        waited_sessions_line: format!("{waited_str} · {sess_str}"),
        tiles: [
            (w.prompts.to_string(), i18n.tr("wrapped.prompts")),
            (w.edits.to_string(), i18n.tr("wrapped.edits")),
            (w.cmds.to_string(), i18n.tr("wrapped.cmds")),
            (format!("${:.1}", w.cost), i18n.tr("wrapped.cost")),
        ],
        highlights,
        footer: i18n.tr("wrapped.footer"),
        office_shot,
    }
}

pub(super) fn copy_rgba_or_path_to_clipboard(surf: &station_canvas2d::RgbaSurface, path_str: &str) -> bool {
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return false;
    };
    let data = arboard::ImageData {
        width: surf.width as usize,
        height: surf.height as usize,
        bytes: std::borrow::Cow::Borrowed(&surf.rgba),
    };
    if cb.set_image(data).is_ok() {
        return true;
    }
    cb.set_text(path_str.to_owned()).is_ok()
}

pub(super) fn render_group_chat_photo_data_url(
    ui: &UiState,
    i18n: &I18nStore,
    shared_fonts: Option<&mut station_3d::SharedFontEngine>,
    assets_dir: &std::path::Path,
) -> Option<String> {
    let mut c = station_canvas2d::Canvas2d::new(480, 360);
    c.linear_gradient_rect(
        0.0,
        0.0,
        480.0,
        360.0,
        (0.0, 0.0),
        (480.0, 360.0),
        &[
            (0.0, station_canvas2d::hex("#1C2436")),
            (1.0, station_canvas2d::hex("#0D1219")),
        ],
    );
    let mut fallback = if shared_fonts.is_none() {
        Some(station_canvas2d::FontEngine::from_assets_dir(assets_dir))
    } else {
        None
    };
    let fonts = match shared_fonts {
        Some(sf) => sf.get_or_init(),
        None => fallback.as_mut()?,
    };
    fonts.draw_text(
        &mut c,
        "Agents Station",
        24.0,
        24.0,
        26.0,
        station_canvas2d::hex("#EF8A5F"),
        station_canvas2d::TextAlign::Left,
        Some(430.0),
        true,
        false,
    );
    let live_lbl = i18n.tr("ui.activityPanel.live");
    fonts.draw_text(
        &mut c,
        &format!("{} {} · {}", ui.sessions.len(), live_lbl, ui.clock_label),
        24.0,
        62.0,
        18.0,
        station_canvas2d::hex("#DCE3F0"),
        station_canvas2d::TextAlign::Left,
        Some(430.0),
        false,
        false,
    );
    let redacted = i18n.tr("station.streamerRedacted");
    for (idx, s) in ui.sessions.iter().take(4).enumerate() {
        let y = 112.0 + idx as f32 * 54.0;
        c.round_rect(24.0, y, 432.0, 42.0, 8.0, station_canvas2d::hex("#18202B"));
        let label = if ui.streamer_mode {
            redacted.as_str()
        } else {
            s.project.as_str()
        };
        fonts.draw_text(
            &mut c,
            label,
            38.0,
            y + 11.0,
            16.0,
            station_canvas2d::hex("#E8ECF4"),
            station_canvas2d::TextAlign::Left,
            Some(390.0),
            true,
            false,
        );
    }
    let surf = c.into_surface();
    let rgba = image::RgbaImage::from_raw(surf.width, surf.height, surf.rgba)?;
    let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
    let mut jpg = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 80);
    enc.encode_image(&rgb).ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&jpg);
    Some(format!("data:image/jpeg;base64,{encoded}"))
}


pub(super) fn save_photostrip_png(
    shot_path: &std::path::Path,
    ui: &UiState,
    i18n: &station_ui::I18nStore,
    shared_fonts: Option<&mut station_3d::SharedFontEngine>,
    assets_dir: &std::path::Path,
) -> bool {
    use station_canvas2d::boards_and_social::{PhotostripInput, StripPerson, draw_photostrip};
    use station_canvas2d::{FontEngine, hex};

    if let Some(parent) = shot_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let people: Vec<StripPerson> = if ui.sessions.is_empty() {
        vec![
            StripPerson {
                hair: hex("#3B2618"),
                skin: hex("#F5D0B5"),
                shirt: hex("#D97757"),
            },
            StripPerson {
                hair: hex("#1E1E24"),
                skin: hex("#EBC3A0"),
                shirt: hex("#5F8FD8"),
            },
        ]
    } else {
        ui.sessions
            .iter()
            .take(4)
            .enumerate()
            .map(|(i, s)| {
                let cfg = station_3d::chibi::ChibiConfig::for_agent(&s.agent, &s.project, i);
                StripPerson {
                    hair: hex(cfg.hair),
                    skin: hex(cfg.skin),
                    shirt: hex(cfg.shirt),
                }
            })
            .collect()
    };
    let n_str = ui.sessions.len().to_string();
    let tag_tr = i18n.tr_vars("station.photostripTag", &[("n", n_str.as_str())]);
    let tag = if tag_tr == "station.photostripTag" {
        format!("Agents Station · {} live", ui.sessions.len())
    } else {
        tag_tr
    };
    let input = PhotostripInput {
        tag,
        day: Local::now().format("%d/%m").to_string(),
        seed: (now_ms() % 97) as usize,
        people,
    };
    let surf = if let Some(sf) = shared_fonts {
        draw_photostrip(&input, sf.get_or_init())
    } else {
        let mut fonts = FontEngine::from_assets_dir(assets_dir);
        draw_photostrip(&input, &mut fonts)
    };
    image::RgbaImage::from_raw(surf.width, surf.height, surf.rgba)
        .and_then(|img| img.save(shot_path).ok())
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[cfg(windows)]
    #[test]
    fn timelapse_worker_create_failure_cancels_and_reports_error() {
        let dir = tempfile::tempdir().unwrap();
        let blocked_parent = dir.path().join("parent-is-a-file");
        std::fs::write(&blocked_parent, b"keep").unwrap();
        let out = blocked_parent.join("missing").join("capture.mp4");
        let cancel = Arc::new(AtomicBool::new(false));
        let (toast_tx, mut toast_rx) = mpsc::channel(2);
        let frames = spawn_timelapse_encoder_worker(
            ClipShape::Square,
            false,
            out.clone(),
            None,
            "Capture".to_owned(),
            toast_tx,
            Arc::clone(&cancel),
        );
        drop(frames);

        let notice = toast_rx.blocking_recv();
        assert!(cancel.load(Ordering::Acquire), "encoder failure must stop capture");
        let (title, detail) = notice.expect("encoder failure must emit an error toast");
        assert_eq!(title, "Capture");
        assert!(detail.contains("failed"), "unexpected notice: {detail}");
        assert!(!out.exists());
        assert_eq!(std::fs::read(blocked_parent).unwrap(), b"keep");
    }

    #[cfg(windows)]
    #[test]
    fn timelapse_worker_invalid_frame_removes_partial_mp4() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("partial.mp4");
        let cancel = Arc::new(AtomicBool::new(false));
        let (toast_tx, mut toast_rx) = mpsc::channel(2);
        let frames = spawn_timelapse_encoder_worker(
            ClipShape::Square,
            false,
            out.clone(),
            None,
            "Capture".to_owned(),
            toast_tx,
            Arc::clone(&cancel),
        )
        .expect("encoder thread must start");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !out.exists() {
            assert!(!cancel.load(Ordering::Acquire), "encoder creation failed");
            assert!(std::time::Instant::now() < deadline, "encoder did not create output");
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut invalid_frame = Image::default();
        invalid_frame.texture_descriptor.format = bevy::render::render_resource::TextureFormat::R32Float;
        assert!(invalid_frame.clone().try_into_dynamic().is_err());
        frames.send(invalid_frame).unwrap();
        drop(frames);

        let notice = toast_rx.blocking_recv();
        assert!(cancel.load(Ordering::Acquire), "invalid frame must stop capture");
        assert!(!out.exists(), "failed output must be deleted after releasing the encoder");
        let (_, detail) = notice.expect("frame failure must emit an error toast");
        assert!(detail.contains("failed"), "unexpected notice: {detail}");
    }

    #[test]
    fn cancelled_timelapse_stops_before_screenshot_or_completion() {
        for is_timelapse in [true, false] {
            for captured_frames in [0, 1] {
                let (frames, _rx) = std::sync::mpsc::sync_channel(2);
                let mut ui = UiState::default();
                ui.timelapse_recording = true;
                ui.replay_recording = true;
                ui.timelapse_progress = 0.25;
                ui.timelapse_elapsed_sec = 2;
                let mut app = App::new();
                app.insert_resource(Time::<()>::default())
                    .insert_resource(ui)
                    .insert_resource(PendingTimelapseCapture(Some(PendingTimelapseJob {
                        total_frames: 1,
                        captured_frames,
                        frame_interval_sec: 1.0,
                        elapsed_since_last: 1.0,
                        frame_tx: Some(frames),
                        cancel_flag: Arc::new(AtomicBool::new(true)),
                        is_timelapse,
                    })))
                    .add_systems(Update, drive_pending_timelapse_capture);

                app.update();

                assert!(app.world().resource::<PendingTimelapseCapture>().0.is_none());
                let ui = app.world().resource::<UiState>();
                assert!(!ui.timelapse_recording && !ui.replay_recording);
                assert_eq!(ui.timelapse_progress, 0.0);
                assert_eq!(ui.timelapse_elapsed_sec, 0);
                assert_eq!(app.world_mut().query::<&Screenshot>().iter(app.world()).count(), 0);
            }
        }
    }
}

