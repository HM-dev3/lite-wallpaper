//! Event-driven WASAPI wallpaper audio engine.
//! Stays completely inert (0 threads, 0 COM audio clients, 0% CPU) whenever
//! muted, volume == 0, paused/occluded, or when the asset lacks audio.

use litewall_core::settings::AudioSettings;
use litewall_win::handles::Event;
use litewall_win::strings::to_wide;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{S_OK, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eConsole, eMultimedia, eRender, AudioSessionStateActive, IAudioClient, IAudioRenderClient,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSourceReader, MFAudioFormat_Float, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Audio, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{GetCurrentProcessId, WaitForMultipleObjects};
use windows::Win32::System::Variant::VT_I8;

const AUDCLNT_E_DEVICE_INVALIDATED_HR: i32 = 0x8889_0004u32 as i32;
const OUT_CHANNELS: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadAudioOutcome {
    Samples,
    SamplesAndEos,
    EndOfStream,
    Empty,
}

pub fn is_system_sounds_hr(hr: windows::core::HRESULT) -> bool {
    hr == S_OK
}

struct AudioAtomics {
    muted: AtomicBool,
    volume: AtomicI32,
    auto_mute_fullscreen: AtomicBool,
    auto_mute_other_audio: AtomicBool,
    playback_active: AtomicBool,
    fullscreen_active: AtomicBool,
    rate_milli: AtomicI32,
    is_video: AtomicBool,
    has_path: AtomicBool,
    other_audio_active: AtomicBool,
    no_audio_stream: AtomicBool,
    current_pts_100ns: AtomicI64,
}

impl AudioAtomics {
    fn new() -> Self {
        let def = AudioSettings::default();
        Self {
            muted: AtomicBool::new(def.muted),
            volume: AtomicI32::new(def.volume),
            auto_mute_fullscreen: AtomicBool::new(def.auto_mute_fullscreen),
            auto_mute_other_audio: AtomicBool::new(def.auto_mute_other_audio),
            playback_active: AtomicBool::new(false),
            fullscreen_active: AtomicBool::new(false),
            rate_milli: AtomicI32::new(1000),
            is_video: AtomicBool::new(false),
            has_path: AtomicBool::new(false),
            other_audio_active: AtomicBool::new(false),
            no_audio_stream: AtomicBool::new(false),
            current_pts_100ns: AtomicI64::new(0),
        }
    }
}

pub struct AudioController {
    path: Arc<Mutex<PathBuf>>,
    atomics: Arc<AudioAtomics>,
    stop: Arc<AtomicBool>,
    loop_seek_seq: Arc<AtomicU32>,
    loop_seek_pts: Arc<AtomicI64>,
    wake: Option<Event>,
    worker: Option<JoinHandle<()>>,
    last_other_check: Instant,
}

impl Default for AudioController {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioController {
    pub fn new() -> Self {
        Self {
            path: Arc::new(Mutex::new(PathBuf::new())),
            atomics: Arc::new(AudioAtomics::new()),
            stop: Arc::new(AtomicBool::new(false)),
            loop_seek_seq: Arc::new(AtomicU32::new(0)),
            loop_seek_pts: Arc::new(AtomicI64::new(0)),
            wake: Event::new(false, false).ok(),
            worker: None,
            last_other_check: Instant::now() - Duration::from_secs(5),
        }
    }

    pub fn set_media(&mut self, path: &Path, is_video: bool) {
        let path_changed = {
            let mut cur = self.path.lock().unwrap();
            if *cur != path {
                *cur = path.to_path_buf();
                true
            } else {
                false
            }
        };
        let kind_changed = self.atomics.is_video.swap(is_video, Ordering::AcqRel) != is_video;
        self.atomics
            .has_path
            .store(!path.as_os_str().is_empty(), Ordering::Release);
        if path_changed || kind_changed {
            self.atomics.no_audio_stream.store(false, Ordering::Release);
            self.atomics.current_pts_100ns.store(0, Ordering::Release);
            self.stop_worker();
        }
        self.reconcile_worker();
    }

    pub fn set_settings(&mut self, settings: &AudioSettings, rate_milli: i32) {
        self.atomics.muted.store(settings.muted, Ordering::Release);
        self.atomics
            .volume
            .store(settings.volume, Ordering::Release);
        self.atomics
            .auto_mute_fullscreen
            .store(settings.auto_mute_fullscreen, Ordering::Release);
        self.atomics
            .auto_mute_other_audio
            .store(settings.auto_mute_other_audio, Ordering::Release);
        self.atomics.rate_milli.store(rate_milli, Ordering::Release);
        if let Some(wake) = &self.wake {
            wake.set();
        }
        self.reconcile_worker();
    }

    pub fn set_playback_active(&mut self, active: bool) {
        if self
            .atomics
            .playback_active
            .swap(active, Ordering::AcqRel)
            == active
        {
            return;
        }
        if let Some(wake) = &self.wake {
            wake.set();
        }
        self.reconcile_worker();
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        if self
            .atomics
            .fullscreen_active
            .swap(fullscreen, Ordering::AcqRel)
            == fullscreen
        {
            return;
        }
        if let Some(wake) = &self.wake {
            wake.set();
        }
        self.reconcile_worker();
    }

    pub fn notify_loop(&mut self, pts_100ns: i64) {
        let pts = pts_100ns.max(0);
        self.atomics.current_pts_100ns.store(pts, Ordering::Release);
        if self.worker.is_some() {
            self.loop_seek_pts.store(pts, Ordering::Relaxed);
            self.loop_seek_seq.fetch_add(1, Ordering::Release);
            if let Some(wake) = &self.wake {
                wake.set();
            }
        }
    }

    pub fn sync_position(&self, pts_100ns: i64) {
        // Only track video position when no audio worker owns its own playback clock.
        if self.worker.as_ref().is_none_or(|h| h.is_finished()) {
            self.atomics
                .current_pts_100ns
                .store(pts_100ns.max(0), Ordering::Release);
        }
    }

    pub fn effective_muted(&mut self) -> bool {
        if self.atomics.muted.load(Ordering::Acquire)
            || self.atomics.volume.load(Ordering::Acquire) <= 0
            || !self.atomics.is_video.load(Ordering::Acquire)
            || !self.atomics.has_path.load(Ordering::Acquire)
            || self.atomics.no_audio_stream.load(Ordering::Acquire)
        {
            return true;
        }
        if self.atomics.auto_mute_fullscreen.load(Ordering::Acquire)
            && self.atomics.fullscreen_active.load(Ordering::Acquire)
        {
            return true;
        }
        if self.atomics.auto_mute_other_audio.load(Ordering::Acquire) {
            if self.worker.is_none() && self.last_other_check.elapsed() >= Duration::from_millis(500)
            {
                self.last_other_check = Instant::now();
                self.atomics
                    .other_audio_active
                    .store(other_app_audio_active(), Ordering::Release);
            }
            if self.atomics.other_audio_active.load(Ordering::Acquire) {
                return true;
            }
        }
        false
    }

    pub fn tick_auto_mute(&mut self) {
        if let Some(handle) = &self.worker {
            if handle.is_finished() {
                let _ = self.worker.take().unwrap().join();
            } else {
                // Active audio worker polls WASAPI session status on its own thread.
                return;
            }
        }
        let needs_check = !self.atomics.muted.load(Ordering::Acquire)
            && self.atomics.volume.load(Ordering::Acquire) > 0
            && self.atomics.is_video.load(Ordering::Acquire)
            && self.atomics.playback_active.load(Ordering::Acquire)
            && !self.atomics.no_audio_stream.load(Ordering::Acquire)
            && self.atomics.auto_mute_other_audio.load(Ordering::Acquire);
        if needs_check && self.last_other_check.elapsed() >= Duration::from_millis(500) {
            self.last_other_check = Instant::now();
            self.atomics
                .other_audio_active
                .store(other_app_audio_active(), Ordering::Release);
        }
    }

    fn wants_worker(&self, allow_pause_grace: bool) -> bool {
        self.atomics.is_video.load(Ordering::Acquire)
            && self.atomics.has_path.load(Ordering::Acquire)
            && !self.atomics.no_audio_stream.load(Ordering::Acquire)
            && (allow_pause_grace || self.atomics.playback_active.load(Ordering::Acquire))
            && !self.atomics.muted.load(Ordering::Acquire)
            && self.atomics.volume.load(Ordering::Acquire) > 0
            && !(self.atomics.auto_mute_fullscreen.load(Ordering::Acquire)
                && self.atomics.fullscreen_active.load(Ordering::Acquire))
    }

    fn reconcile_worker(&mut self) {
        if let Some(handle) = &self.worker {
            if handle.is_finished() {
                let _ = self.worker.take().unwrap().join();
            }
        }
        let has_worker = self.worker.is_some();
        if self.wants_worker(has_worker) {
            if has_worker {
                return;
            }
            let Some(wake) = self.wake.as_ref().map(|e| e.get()) else {
                return;
            };
            let wake_dup = match duplicate_event(wake) {
                Some(h) => h,
                None => return,
            };
            self.stop.store(false, Ordering::Release);
            let path = self.path.clone();
            let atomics = self.atomics.clone();
            let stop = self.stop.clone();
            let loop_seq = self.loop_seek_seq.clone();
            let loop_pts = self.loop_seek_pts.clone();
            self.worker = std::thread::Builder::new()
                .name("litewallpaper-audio".into())
                .spawn(move || {
                    audio_thread_main(path, atomics, stop, loop_seq, loop_pts, wake_dup);
                })
                .ok();
        } else {
            self.stop_worker();
        }
    }

    pub fn stop_worker(&mut self) {
        let Some(handle) = self.worker.take() else {
            return;
        };
        self.stop.store(true, Ordering::Release);
        if let Some(wake) = &self.wake {
            wake.set();
        }
        let _ = handle.join();
    }
}

impl Drop for AudioController {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

fn duplicate_event(handle: windows::Win32::Foundation::HANDLE) -> Option<litewall_win::OwnedHandle> {
    let mut dup = windows::Win32::Foundation::HANDLE::default();
    let proc_handle = unsafe { windows::Win32::System::Threading::GetCurrentProcess() };
    let ok = unsafe {
        windows::Win32::Foundation::DuplicateHandle(
            proc_handle,
            handle,
            proc_handle,
            &mut dup,
            0,
            false,
            windows::Win32::Foundation::DUPLICATE_SAME_ACCESS,
        )
    };
    if ok.is_ok() {
        litewall_win::OwnedHandle::new(dup)
    } else {
        None
    }
}

struct ComScope;
impl Drop for ComScope {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn audio_thread_main(
    path_lock: Arc<Mutex<PathBuf>>,
    atomics: Arc<AudioAtomics>,
    stop: Arc<AtomicBool>,
    loop_seq: Arc<AtomicU32>,
    loop_pts: Arc<AtomicI64>,
    wake_handle: litewall_win::OwnedHandle,
) {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _com = if com_hr.is_ok() {
        Some(ComScope)
    } else {
        None
    };

    let path = {
        let cur = path_lock.lock().unwrap();
        if cur.as_os_str().is_empty() {
            return;
        }
        cur.clone()
    };

    let Ok(enumerator) = (unsafe {
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }) else {
        return;
    };
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut last_other_check = Instant::now() - Duration::from_secs(2);
    let mut other_active = false;
    let mut last_seq = loop_seq.load(Ordering::Acquire);

    for attempt in 0u32..8 {
        if stop.load(Ordering::Acquire) {
            return;
        }
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) })
        else {
            continue;
        };
        let Ok(client) = (unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else {
            continue;
        };
        let Ok((reader, mut src_channels, mut src_sample_rate)) = open_audio_reader(&path) else {
            atomics.no_audio_stream.store(true, Ordering::Release);
            return;
        };
        let out_channels = OUT_CHANNELS;
        let wasapi_sample_rate = src_sample_rate.max(8000);
        let resume_pts = atomics.current_pts_100ns.load(Ordering::Acquire);
        if resume_pts > 0 {
            seek_audio_reader(&reader, resume_pts);
        }

        let Ok(audio_event) = Event::new(false, false) else {
            return;
        };
        let block_align = out_channels * 4;
        let avg_bytes = wasapi_sample_rate * block_align;
        let target_fmt = WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: out_channels as u16,
            nSamplesPerSec: wasapi_sample_rate,
            nAvgBytesPerSec: avg_bytes,
            nBlockAlign: block_align as u16,
            wBitsPerSample: 32,
            cbSize: 0,
        };

        let stream_flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                1_000_000, // 100 ms buffer
                0,
                &target_fmt,
                None,
            )
        }
        .is_err()
        {
            continue;
        }
        if unsafe { client.SetEventHandle(audio_event.get()) }.is_err() {
            continue;
        }
        let Ok(buffer_frames) = (unsafe { client.GetBufferSize() }) else {
            continue;
        };
        let Ok(render) = (unsafe { client.GetService::<IAudioRenderClient>() }) else {
            continue;
        };

        let max_queue_floats = ((wasapi_sample_rate as usize) * (out_channels as usize)).max(4096);
        let mut pcm_queue: VecDeque<f32> = VecDeque::with_capacity(max_queue_floats);
        let mut silence_scratch = vec![0.0f32; (buffer_frames as usize) * (out_channels as usize)];
        let mut eos = false;
        let mut resample_phase = 0.0f64;
        let mut paused_since: Option<Instant> = None;
        let pause_grace = Duration::from_millis(2500);

        // Prefill the initial render buffer before starting the WASAPI stream.
        if let Ok(initial_padding) = unsafe { client.GetCurrentPadding() } {
            let initial_avail = buffer_frames.saturating_sub(initial_padding);
            if initial_avail > 0 {
                let playback_active = atomics.playback_active.load(Ordering::Acquire);
                let vol = atomics.volume.load(Ordering::Acquire);
                let init_muted = !playback_active
                    || atomics.muted.load(Ordering::Acquire)
                    || vol <= 0
                    || (atomics.auto_mute_fullscreen.load(Ordering::Acquire)
                        && atomics.fullscreen_active.load(Ordering::Acquire));
                let init_gain = if init_muted {
                    0.0f32
                } else {
                    (vol as f32 / 100.0).clamp(0.0, 1.0).powf(1.5)
                };
                if !init_muted {
                    let raw_rate = atomics.rate_milli.load(Ordering::Acquire).clamp(100, 4000);
                    let eff_rate = ((f64::from(raw_rate) * f64::from(src_sample_rate))
                        / f64::from(wasapi_sample_rate))
                    .round()
                    .clamp(100.0, 8000.0) as i32;
                    let speed = f64::from(eff_rate) / 1000.0;
                    let needed_frames =
                        ((f64::from(initial_avail) * speed).ceil() as usize + 2).max(1);
                    let needed_floats = needed_frames * (out_channels as usize);
                    while pcm_queue.len() < needed_floats
                        && pcm_queue.len() < max_queue_floats
                        && !eos
                    {
                        match read_next_audio_floats(
                            &reader,
                            &mut src_channels,
                            &mut src_sample_rate,
                            &mut pcm_queue,
                        ) {
                            ReadAudioOutcome::Samples => {}
                            ReadAudioOutcome::SamplesAndEos | ReadAudioOutcome::EndOfStream => {
                                eos = true;
                            }
                            ReadAudioOutcome::Empty => break,
                        }
                    }
                }
                if let Ok(buf_ptr) = unsafe { render.GetBuffer(initial_avail) } {
                    let out_len = (initial_avail as usize) * (out_channels as usize);
                    if init_muted || pcm_queue.is_empty() {
                        let _ = unsafe {
                            render.ReleaseBuffer(initial_avail, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                        };
                    } else {
                        let raw_rate = atomics.rate_milli.load(Ordering::Acquire).clamp(100, 4000);
                        let eff_rate = ((f64::from(raw_rate) * f64::from(src_sample_rate))
                            / f64::from(wasapi_sample_rate))
                        .round()
                        .clamp(100.0, 8000.0) as i32;
                        let out = unsafe {
                            std::slice::from_raw_parts_mut(buf_ptr as *mut f32, out_len)
                        };
                        let consumed = consume_resampled_frames(
                            &mut pcm_queue,
                            out_channels as usize,
                            out,
                            &mut resample_phase,
                            eff_rate,
                            init_gain,
                        );
                        if consumed > 0 {
                            let delta = (consumed as i64 * 10_000_000)
                                / i64::from(src_sample_rate.max(1));
                            atomics.current_pts_100ns.fetch_add(delta, Ordering::AcqRel);
                        }
                        let _ = unsafe { render.ReleaseBuffer(initial_avail, 0) };
                    }
                }
            }
        }

        if unsafe { client.Start() }.is_err() {
            continue;
        }

        let handles = [audio_event.get(), wake_handle.get()];
        let mut device_invalidated = false;

        while !stop.load(Ordering::Acquire) {
            let cur_seq = loop_seq.load(Ordering::Acquire);
            if cur_seq != last_seq {
                last_seq = cur_seq;
                let pts = loop_pts.load(Ordering::Relaxed).max(0);
                seek_audio_reader(&reader, pts);
                atomics.current_pts_100ns.store(pts, Ordering::Release);
                pcm_queue.clear();
                resample_phase = 0.0;
                eos = false;
            }

            let playback_active = atomics.playback_active.load(Ordering::Acquire);
            if playback_active {
                paused_since = None;
            } else {
                let since = *paused_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= pause_grace {
                    break;
                }
            }

            let auto_other = atomics.auto_mute_other_audio.load(Ordering::Acquire);
            let vol = atomics.volume.load(Ordering::Acquire);
            let muted = !playback_active
                || atomics.muted.load(Ordering::Acquire)
                || vol <= 0
                || (atomics.auto_mute_fullscreen.load(Ordering::Acquire)
                    && atomics.fullscreen_active.load(Ordering::Acquire))
                || (auto_other && other_active);
            let gain = if muted {
                0.0f32
            } else {
                (vol as f32 / 100.0).clamp(0.0, 1.0).powf(1.5)
            };

            let padding = match unsafe { client.GetCurrentPadding() } {
                Ok(p) => p,
                Err(err) if err.code().0 == AUDCLNT_E_DEVICE_INVALIDATED_HR => {
                    device_invalidated = true;
                    break;
                }
                Err(_) => buffer_frames,
            };
            let available = buffer_frames.saturating_sub(padding);
            if available > 0 {
                let raw_rate = atomics.rate_milli.load(Ordering::Acquire).clamp(100, 4000);
                let effective_rate = ((f64::from(raw_rate) * f64::from(src_sample_rate))
                    / f64::from(wasapi_sample_rate))
                .round()
                .clamp(100.0, 8000.0) as i32;
                let speed = f64::from(effective_rate) / 1000.0;
                let needed_frames = ((f64::from(available) * speed).ceil() as usize + 2).max(1);
                let needed_floats = needed_frames * (out_channels as usize);
                while pcm_queue.len() < needed_floats && pcm_queue.len() < max_queue_floats && !eos {
                    match read_next_audio_floats(
                        &reader,
                        &mut src_channels,
                        &mut src_sample_rate,
                        &mut pcm_queue,
                    ) {
                        ReadAudioOutcome::Samples => {}
                        ReadAudioOutcome::SamplesAndEos | ReadAudioOutcome::EndOfStream => {
                            eos = true;
                        }
                        ReadAudioOutcome::Empty => break,
                    }
                }
                match unsafe { render.GetBuffer(available) } {
                    Ok(buf_ptr) => {
                        let out_len = (available as usize) * (out_channels as usize);
                        if muted || pcm_queue.is_empty() {
                            if playback_active && !pcm_queue.is_empty() {
                                let scratch_len = out_len.min(silence_scratch.len());
                                let consumed = consume_resampled_frames(
                                    &mut pcm_queue,
                                    out_channels as usize,
                                    &mut silence_scratch[..scratch_len],
                                    &mut resample_phase,
                                    effective_rate,
                                    0.0,
                                );
                                if consumed > 0 {
                                    let delta =
                                        (consumed as i64 * 10_000_000) / i64::from(src_sample_rate.max(1));
                                    atomics.current_pts_100ns.fetch_add(delta, Ordering::AcqRel);
                                }
                            }
                            if let Err(err) = unsafe {
                                render.ReleaseBuffer(available, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                            } {
                                if err.code().0 == AUDCLNT_E_DEVICE_INVALIDATED_HR {
                                    device_invalidated = true;
                                    break;
                                }
                            }
                        } else {
                            let out = unsafe {
                                std::slice::from_raw_parts_mut(buf_ptr as *mut f32, out_len)
                            };
                            let consumed = consume_resampled_frames(
                                &mut pcm_queue,
                                out_channels as usize,
                                out,
                                &mut resample_phase,
                                effective_rate,
                                gain,
                            );
                            if consumed > 0 {
                                let delta =
                                    (consumed as i64 * 10_000_000) / i64::from(src_sample_rate.max(1));
                                atomics.current_pts_100ns.fetch_add(delta, Ordering::AcqRel);
                            }
                            if let Err(err) = unsafe { render.ReleaseBuffer(available, 0) } {
                                if err.code().0 == AUDCLNT_E_DEVICE_INVALIDATED_HR {
                                    device_invalidated = true;
                                    break;
                                }
                            }
                        }
                    }
                    Err(err) if err.code().0 == AUDCLNT_E_DEVICE_INVALIDATED_HR => {
                        device_invalidated = true;
                        break;
                    }
                    Err(_) => {}
                }
            }

            if auto_other && last_other_check.elapsed() >= Duration::from_millis(500) {
                last_other_check = Instant::now();
                other_active = other_app_audio_active_with(&enumerator, own_pid);
                atomics
                    .other_audio_active
                    .store(other_active, Ordering::Release);
            }

            let wait_res = unsafe { WaitForMultipleObjects(&handles, false, 100) };
            if wait_res != WAIT_OBJECT_0 && wait_res.0 != WAIT_OBJECT_0.0 + 1 {
                continue;
            }
        }

        unsafe {
            let _ = client.Stop();
        }
        if !device_invalidated {
            break;
        }
    }
}

fn downmix_to_stereo(samples: &[f32], src_channels: usize, queue: &mut VecDeque<f32>) {
    if src_channels == 0 {
        return;
    }
    if src_channels == 1 {
        for &s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            queue.push_back(clamped);
            queue.push_back(clamped);
        }
        return;
    }
    if src_channels == 2 {
        queue.extend(samples.iter().copied());
        return;
    }
    for frame in samples.chunks_exact(src_channels) {
        let mut left = frame[0];
        let mut right = frame[1];
        if src_channels >= 6 {
            // Standard 5.1 / 7.1 layout: FL, FR, FC, LFE, BL/SL, BR/SR ...
            let center = frame[2] * 0.707;
            left += center;
            right += center;
            let mut ch = 4usize;
            while ch + 1 < src_channels {
                left += frame[ch] * 0.5;
                right += frame[ch + 1] * 0.5;
                ch += 2;
            }
        } else {
            for (idx, &s) in frame.iter().enumerate().skip(2) {
                if idx % 2 == 0 {
                    left += s * 0.5;
                    right += s * 0.5;
                } else {
                    right += s * 0.5;
                }
            }
        }
        queue.push_back(left.clamp(-1.0, 1.0));
        queue.push_back(right.clamp(-1.0, 1.0));
    }
}

fn consume_resampled_frames(
    queue: &mut VecDeque<f32>,
    channels: usize,
    out: &mut [f32],
    phase: &mut f64,
    rate_milli: i32,
    gain: f32,
) -> usize {
    if channels == 0 || out.is_empty() || queue.is_empty() {
        out.fill(0.0);
        return 0;
    }
    let out_frames = out.len() / channels;
    let avail_frames = queue.len() / channels;
    if avail_frames == 0 {
        out.fill(0.0);
        return 0;
    }
    if rate_milli == 1000 && phase.abs() < 1e-6 {
        let copy_frames = out_frames.min(avail_frames);
        let copy_floats = copy_frames * channels;
        for (idx, slot) in out[..copy_floats].iter_mut().enumerate() {
            *slot = queue[idx] * gain;
        }
        out[copy_floats..].fill(0.0);
        queue.drain(..copy_floats);
        *phase = 0.0;
        return copy_frames;
    }

    let speed = (f64::from(rate_milli.clamp(100, 8000))) / 1000.0;
    let mut cur_phase = (*phase).max(0.0);
    for frame_idx in 0..out_frames {
        let i0 = cur_phase.floor() as usize;
        if i0 >= avail_frames {
            out[frame_idx * channels..].fill(0.0);
            break;
        }
        let frac = (cur_phase - i0 as f64) as f32;
        let i1 = (i0 + 1).min(avail_frames - 1);
        for ch in 0..channels {
            let s0 = queue[i0 * channels + ch];
            let s1 = queue[i1 * channels + ch];
            out[frame_idx * channels + ch] = (s0 + (s1 - s0) * frac) * gain;
        }
        cur_phase += speed;
    }
    let drop_frames = (cur_phase.floor() as usize).min(avail_frames);
    queue.drain(..(drop_frames * channels));
    *phase = (cur_phase - drop_frames as f64).max(0.0);
    drop_frames
}

fn read_audio_type_params(media_type: &IMFMediaType) -> (u32, u32) {
    let ch = unsafe { media_type.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }
        .unwrap_or(2)
        .clamp(1, 16);
    let rate = unsafe { media_type.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
        .unwrap_or(48_000)
        .clamp(8_000, 384_000);
    (ch, rate)
}

fn open_audio_reader(path: &Path) -> litewall_core::Result<(IMFSourceReader, u32, u32)> {
    let wide = to_wide(&path.to_string_lossy());
    let mut attrs = None;
    let _ = unsafe { MFCreateAttributes(&mut attrs, 1) };
    let reader = unsafe { MFCreateSourceReaderFromURL(windows::core::PCWSTR(wide.as_ptr()), attrs.as_ref()) }
        .map_err(|_| litewall_core::Error::new("audio reader open failed"))?;
    unsafe {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        reader
            .SetStreamSelection(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, true)
            .map_err(|_| litewall_core::Error::new("no audio stream"))?;
        let media_type = MFCreateMediaType()
            .map_err(|_| litewall_core::Error::new("audio media type"))?;
        media_type
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
            .map_err(|_| litewall_core::Error::new("audio major type"))?;
        media_type
            .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
            .map_err(|_| litewall_core::Error::new("audio float subtype"))?;
        reader
            .SetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, None, &media_type)
            .map_err(|_| litewall_core::Error::new("audio negotiate float"))?;
        let actual = reader
            .GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
            .map_err(|_| litewall_core::Error::new("audio read negotiated type"))?;
        let (channels, sample_rate) = read_audio_type_params(&actual);
        Ok((reader, channels, sample_rate))
    }
}

fn read_next_audio_floats(
    reader: &IMFSourceReader,
    src_channels: &mut u32,
    src_sample_rate: &mut u32,
    queue: &mut VecDeque<f32>,
) -> ReadAudioOutcome {
    for _ in 0..8 {
        let mut flags = 0u32;
        let mut sample = None;
        if unsafe {
            reader.ReadSample(
                MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                None,
                Some(&mut sample),
            )
        }
        .is_err()
        {
            return ReadAudioOutcome::EndOfStream;
        }
        if flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
            if let Ok(actual) =
                unsafe { reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32) }
            {
                let (ch, rate) = read_audio_type_params(&actual);
                *src_channels = ch;
                *src_sample_rate = rate;
            }
        }
        let hit_eos = flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0;
        if let Some(sample) = sample {
            let Ok(buffer) = (unsafe { sample.ConvertToContiguousBuffer() }) else {
                return ReadAudioOutcome::EndOfStream;
            };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            if unsafe { buffer.Lock(&mut ptr, None, Some(&mut len)) }.is_err() || ptr.is_null() {
                return ReadAudioOutcome::EndOfStream;
            }
            let count = (len as usize) / 4;
            let floats = unsafe { std::slice::from_raw_parts(ptr as *const f32, count) };
            let before = queue.len();
            downmix_to_stereo(floats, *src_channels as usize, queue);
            unsafe {
                let _ = buffer.Unlock();
            }
            if hit_eos {
                return ReadAudioOutcome::SamplesAndEos;
            }
            if queue.len() > before {
                return ReadAudioOutcome::Samples;
            }
            continue;
        }
        if hit_eos {
            return ReadAudioOutcome::EndOfStream;
        }
    }
    ReadAudioOutcome::Empty
}

fn seek_audio_reader(reader: &IMFSourceReader, pts_100ns: i64) {
    let inner = PROPVARIANT_0_0 {
        vt: VT_I8,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: PROPVARIANT_0_0_0 { hVal: pts_100ns },
    };
    let mut prop = PROPVARIANT::default();
    prop.Anonymous = PROPVARIANT_0 {
        Anonymous: core::mem::ManuallyDrop::new(inner),
    };
    unsafe {
        let _ = reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &prop);
        let _ = PropVariantClear(&mut prop);
    }
}

/// Checks whether any other process currently has an active WASAPI render audio session.
pub fn other_app_audio_active() -> bool {
    let own_pid = unsafe { GetCurrentProcessId() };
    let Ok(enumerator) = (unsafe {
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }) else {
        return false;
    };
    other_app_audio_active_with(&enumerator, own_pid)
}

fn other_app_audio_active_with(enumerator: &IMMDeviceEnumerator, own_pid: u32) -> bool {
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .or_else(|_| unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) });
    let Ok(device) = device else {
        return false;
    };
    let Ok(mgr) = (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else {
        return false;
    };
    let Ok(list) = (unsafe { mgr.GetSessionEnumerator() }) else {
        return false;
    };
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    for idx in 0..count {
        let Ok(ctrl) = (unsafe { list.GetSession(idx) }) else {
            continue;
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        if is_system_sounds_hr(unsafe { ctrl2.IsSystemSoundsSession() }) {
            continue;
        }
        let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
        if pid != 0 && pid != own_pid {
            if let Ok(state) = unsafe { ctrl.GetState() } {
                if state == AudioSessionStateActive {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, S_FALSE};

    #[test]
    fn audio_controller_stays_inert_when_muted() {
        let mut audio = AudioController::new();
        assert!(audio.effective_muted());
        assert!(audio.worker.is_none());
        audio.set_playback_active(true);
        assert!(audio.worker.is_none());
        let mut s = AudioSettings::default();
        s.volume = 0;
        s.muted = false;
        audio.set_settings(&s, 1000);
        assert!(audio.worker.is_none());
        assert!(audio.effective_muted());
    }

    #[test]
    fn system_sounds_check_requires_exact_s_ok() {
        assert!(is_system_sounds_hr(S_OK));
        assert!(!is_system_sounds_hr(S_FALSE));
        assert!(!is_system_sounds_hr(E_FAIL));
    }

    #[test]
    fn downmix_and_resampling_preserve_audio_across_speeds() {
        let mut q = VecDeque::new();
        // Mono duplicates cleanly to interleaved stereo L/R so mid-stream channel changes stay aligned.
        downmix_to_stereo(&[0.25, -0.5], 1, &mut q);
        assert_eq!(q.len(), 4);
        assert_eq!(q[0], 0.25);
        assert_eq!(q[1], 0.25);
        assert_eq!(q[2], -0.5);
        assert_eq!(q[3], -0.5);
        q.clear();
        // 5.1 frame: FL=0.2, FR=0.4, FC=0.5, LFE=0.9, SL=0.1, SR=0.3
        downmix_to_stereo(&[0.2, 0.4, 0.5, 0.9, 0.1, 0.3], 6, &mut q);
        assert_eq!(q.len(), 2);
        assert!((q[0] - (0.2 + 0.5 * 0.707 + 0.1 * 0.5)).abs() < 1e-4);
        assert!((q[1] - (0.4 + 0.5 * 0.707 + 0.3 * 0.5)).abs() < 1e-4);
        // Switching back to 2ch stereo appends cleanly in the same stereo queue
        downmix_to_stereo(&[0.1, 0.9], 2, &mut q);
        assert_eq!(q.len(), 4);

        let mut fast_q = VecDeque::from(vec![
            0.0, 0.0, 0.2, 0.2, 0.4, 0.4, 0.6, 0.6, 0.8, 0.8, 1.0, 1.0,
        ]);
        let mut out = [0.0f32; 4];
        let mut phase = 0.0;
        let consumed = consume_resampled_frames(&mut fast_q, 2, &mut out, &mut phase, 2000, 1.0);
        assert_eq!(consumed, 4);
        assert!((out[0] - 0.0).abs() < 1e-5);
        assert!((out[2] - 0.4).abs() < 1e-5);
        assert_eq!(fast_q.len(), 4);

        let mut slow_q = VecDeque::from(vec![0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
        let mut slow_out = [0.0f32; 4];
        let mut slow_phase = 0.0;
        let slow_consumed =
            consume_resampled_frames(&mut slow_q, 2, &mut slow_out, &mut slow_phase, 500, 1.0);
        assert_eq!(slow_consumed, 1);
        assert!((slow_out[0] - 0.0).abs() < 1e-5);
        assert!((slow_out[2] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn sync_position_tracks_resume_pts_without_restarting_zero() {
        let mut audio = AudioController::new();
        audio.sync_position(12_345_678);
        assert_eq!(audio.atomics.current_pts_100ns.load(Ordering::Acquire), 12_345_678);
        audio.notify_loop(0);
        assert_eq!(audio.atomics.current_pts_100ns.load(Ordering::Acquire), 0);
        audio.sync_position(5_000_000);
        audio.set_media(Path::new("C:\\other.mp4"), true);
        assert_eq!(audio.atomics.current_pts_100ns.load(Ordering::Acquire), 0);
    }
}
