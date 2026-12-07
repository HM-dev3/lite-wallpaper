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
    IMFSourceReader, MFAudioFormat_Float, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Audio, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{GetCurrentProcessId, WaitForMultipleObjects};
use windows::Win32::System::Variant::VT_I8;

const AUDCLNT_E_DEVICE_INVALIDATED_HR: i32 = 0x8889_0004u32 as i32;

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
        if self.worker.is_some() {
            self.loop_seek_pts.store(pts_100ns, Ordering::Relaxed);
            self.loop_seek_seq.fetch_add(1, Ordering::Release);
            if let Some(wake) = &self.wake {
                wake.set();
            }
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

    fn wants_worker(&self) -> bool {
        self.atomics.is_video.load(Ordering::Acquire)
            && self.atomics.has_path.load(Ordering::Acquire)
            && !self.atomics.no_audio_stream.load(Ordering::Acquire)
            && self.atomics.playback_active.load(Ordering::Acquire)
            && !self.atomics.muted.load(Ordering::Acquire)
            && self.atomics.volume.load(Ordering::Acquire) > 0
            && !(self.atomics.auto_mute_fullscreen.load(Ordering::Acquire)
                && self.atomics.fullscreen_active.load(Ordering::Acquire))
    }

    fn reconcile_worker(&mut self) {
        if self.wants_worker() {
            if let Some(handle) = &self.worker {
                if handle.is_finished() {
                    let _ = self.worker.take().unwrap().join();
                } else {
                    return;
                }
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
        let Ok(mix_ptr) = (unsafe { client.GetMixFormat() }) else {
            continue;
        };
        let mix = unsafe { *mix_ptr };
        unsafe {
            CoTaskMemFree(Some(mix_ptr as *const _));
        }

        // Clamp to stereo so 5.1/7.1 devices receive stereo PCM cleanly via AUTOCONVERTPCM.
        let channels = u32::from(mix.nChannels).clamp(1, 2);
        let sample_rate = mix.nSamplesPerSec.max(8000);
        let Ok(reader) = open_audio_reader(&path, channels, sample_rate) else {
            atomics.no_audio_stream.store(true, Ordering::Release);
            return;
        };
        let cur_pts = loop_pts.load(Ordering::Relaxed);
        if attempt > 0 && cur_pts > 0 {
            seek_audio_reader(&reader, cur_pts);
        }

        let Ok(audio_event) = Event::new(false, false) else {
            return;
        };
        let block_align = channels * 4;
        let avg_bytes = sample_rate * block_align;
        let target_fmt = WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: channels as u16,
            nSamplesPerSec: sample_rate,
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

        let max_queue_floats = ((sample_rate / 5) * channels).max(1024) as usize;
        let mut pcm_queue: VecDeque<f32> = VecDeque::with_capacity(max_queue_floats);
        let mut eos = false;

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
                pcm_queue.clear();
                eos = false;
            }

            let auto_other = atomics.auto_mute_other_audio.load(Ordering::Acquire);
            if auto_other && last_other_check.elapsed() >= Duration::from_millis(500) {
                last_other_check = Instant::now();
                other_active = other_app_audio_active_with(&enumerator, own_pid);
                atomics
                    .other_audio_active
                    .store(other_active, Ordering::Release);
            }
            let vol = atomics.volume.load(Ordering::Acquire);
            let muted = !atomics.playback_active.load(Ordering::Acquire)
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
                let needed_floats = (available as usize) * (channels as usize);
                while pcm_queue.len() < needed_floats && pcm_queue.len() < max_queue_floats && !eos {
                    if !read_next_audio_floats(&reader, &mut pcm_queue) {
                        eos = true;
                    }
                }
                match unsafe { render.GetBuffer(available) } {
                    Ok(buf_ptr) => {
                        if muted || pcm_queue.is_empty() {
                            let consume = needed_floats.min(pcm_queue.len());
                            pcm_queue.drain(..consume);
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
                                std::slice::from_raw_parts_mut(buf_ptr as *mut f32, needed_floats)
                            };
                            for slot in out.iter_mut() {
                                *slot = pcm_queue.pop_front().unwrap_or(0.0) * gain;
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

fn open_audio_reader(path: &Path, channels: u32, sample_rate: u32) -> litewall_core::Result<IMFSourceReader> {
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
        media_type
            .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)
            .map_err(|_| litewall_core::Error::new("audio channels"))?;
        media_type
            .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate)
            .map_err(|_| litewall_core::Error::new("audio sample rate"))?;
        media_type
            .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)
            .map_err(|_| litewall_core::Error::new("audio bits"))?;
        let align = channels * 4;
        let _ = media_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, align);
        let _ = media_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, sample_rate * align);
        reader
            .SetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, None, &media_type)
            .map_err(|_| litewall_core::Error::new("audio negotiate float"))?;
    }
    Ok(reader)
}

fn read_next_audio_floats(reader: &IMFSourceReader, queue: &mut VecDeque<f32>) -> bool {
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
        return false;
    }
    if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
        return false;
    }
    let Some(sample) = sample else {
        return true;
    };
    let Ok(buffer) = (unsafe { sample.ConvertToContiguousBuffer() }) else {
        return false;
    };
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut len = 0u32;
    if unsafe { buffer.Lock(&mut ptr, None, Some(&mut len)) }.is_err() || ptr.is_null() {
        return false;
    }
    let count = (len as usize) / 4;
    let floats = unsafe { std::slice::from_raw_parts(ptr as *const f32, count) };
    queue.extend(floats.iter().copied());
    unsafe {
        let _ = buffer.Unlock();
    }
    true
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
    let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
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
}
