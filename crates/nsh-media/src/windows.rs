//! The native Windows encoder: Media Foundation's sink writer, with H.264 or HEVC and AAC in an MP4. The audio is
//! mixed on its own thread, so throttling on one stream never stalls the other.

use std::{
    ffi::c_void,
    iter::once,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::HMODULE,
        Media::MediaFoundation::{
            IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter,
            MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
            MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE,
            MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO,
            MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
            MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_ALL_STREAMS, MF_SINK_WRITER_DISABLE_THROTTLING,
            MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM, MFMediaType_Audio, MFMediaType_Video,
            MFNominalRange_16_235, MFSTARTUP_FULL, MFT_CATEGORY_VIDEO_ENCODER, MFT_REGISTER_TYPE_INFO,
            MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
            MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709,
        },
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{GUID, HRESULT, Interface, PCSTR, PCWSTR},
};

use crate::{
    Codec, Container, EncodeSummary, EncoderConfig, Fps, Frame, FrameSize, Hardware, MediaError,
    mix::{MIX_RATE, Mixer, to_i16},
    yuv,
};

/// AAC at 192 kbit/s, the rate of the other paths.
const AAC_BYTES_PER_SECOND: u32 = 24_000;
/// The AAC-LC profile level indicator that Media Foundation's AAC encoder expects.
const AAC_PROFILE_LEVEL: u32 = 0x29;
/// The H.264 High profile (eAVEncH264VProfile_High).
const H264_PROFILE_HIGH: u32 = 100;
/// MF_E_TOPO_CODEC_NOT_FOUND and MF_E_INVALIDMEDIATYPE.
const CODEC_NOT_FOUND: i32 = 0xC00D_5212_u32 as i32;
const INVALID_MEDIA_TYPE: i32 = 0xC00D_36B4_u32 as i32;
/// MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER: the software encoders.
const ENUM_SOFTWARE: u32 = 0x1 | 0x40;
/// MFT_ENUM_FLAG_ALL: software and hardware encoders.
const ENUM_ALL: u32 = 0x3F;
/// How long a stop waits for the audio thread to end before it is left running.
const STOP_LIMIT: Duration = Duration::from_secs(3);
/// How long the audio may go without a written frame before the encode fails.
const AUDIO_STALL_LIMIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(10);
/// How often the audio thread checks its stop flag once its work is done.
const IDLE_POLL: Duration = Duration::from_millis(50);

/// A video encode through Media Foundation's sink writer. See the module comment.
pub struct WindowsEncoder {
    config: EncoderConfig,
    /// Checked by `new`; moved to the audio thread when the sink opens.
    mixer: Option<Mixer>,
    /// Set by a cancel, by a failed audio write, or by Drop. Both threads check it.
    stop: Arc<AtomicBool>,
    /// The audio thread's first error, reported by the next call on the writer thread.
    audio_error: Arc<Mutex<Option<MediaError>>>,
    /// Created by the first `write_frame`, on the writer thread.
    sink: Option<Sink>,
    frames_written: u64,
    finished: bool,
}

// SAFETY: `new` creates no COM object. The sink is created by the first `write_frame`, on the writer thread, which
// owns the encoder from then on; the mixer and the flags are plain Rust values.
unsafe impl Send for WindowsEncoder {}

impl WindowsEncoder {
    /// Checks what can be checked without Media Foundation, then probes that an encoder for the codec is installed.
    pub(crate) fn new(config: EncoderConfig) -> Result<Self, MediaError> {
        config.validate()?;
        if !matches!(config.codec, Codec::H264 | Codec::Hevc) {
            return Err(MediaError::invalid_config(format!(
                "{} is not supported by Media Foundation; use --encoder ffmpeg",
                config.codec
            )));
        }
        if config.container()? != Container::Mp4 {
            return Err(MediaError::invalid_config(
                "Media Foundation writes .mp4 only; use an .mp4 output or --encoder ffmpeg",
            ));
        }
        if config.pix_fmt.is_some_and(|format| format != config.codec.default_pix_fmt()) {
            return Err(MediaError::invalid_config(format!(
                "the native encoder chooses the pixel format for {}; leave pix_fmt unset",
                config.codec
            )));
        }
        let mixer = if config.audio.is_empty() { None } else { Some(Mixer::new(&config.audio, config.duration_s())?) };
        if !encoder_installed(config.codec, config.hardware)? {
            return Err(MediaError::invalid_config(format!(
                "no {} encoder is installed on this Windows; use --encoder ffmpeg",
                codec_label(config.codec)
            )));
        }
        Ok(Self {
            config,
            mixer,
            stop: Arc::new(AtomicBool::new(false)),
            audio_error: Arc::new(Mutex::new(None)),
            sink: None,
            frames_written: 0,
            finished: false,
        })
    }

    pub(crate) fn config(&self) -> &EncoderConfig {
        &self.config
    }

    /// The flag that stops this encode; set from another thread.
    pub(crate) fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    /// Writes one video frame. The audio is written by its own thread.
    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        if self.finished {
            return Err(MediaError::Writer("the encoder is already finishing".into()));
        }
        if self.frames_written >= self.config.frames {
            return Err(MediaError::Writer(format!(
                "frame {} exceeds the configured {} frames",
                self.frames_written, self.config.frames
            )));
        }
        if frame.size() != self.config.size {
            return Err(MediaError::invalid_frame(format!("frame is {}, expected {}", frame.size(), self.config.size)));
        }
        if self.stop.load(Ordering::Acquire) {
            return Err(self.stopped());
        }
        if self.sink.is_none() {
            let mixer = self.mixer.take();
            self.sink = Some(Sink::open(&self.config, mixer, Arc::clone(&self.stop), Arc::clone(&self.audio_error))?);
        }
        let Some(sink) = self.sink.as_ref() else {
            return Err(MediaError::Writer("the sink is missing".into()));
        };
        if let Err(error) = sink.write_video(self.frames_written, frame, self.config.fps) {
            return Err(if self.stop.load(Ordering::Acquire) { self.stopped() } else { error });
        }
        self.frames_written += 1;
        Ok(())
    }

    /// Ends the video, waits for the audio thread, and finalises the file.
    pub fn finish(mut self) -> Result<EncodeSummary, MediaError> {
        self.finished = true;
        if self.frames_written != self.config.frames {
            return Err(MediaError::Writer(format!(
                "the encoder received {} of {} frames",
                self.frames_written, self.config.frames
            )));
        }
        let Some(sink) = self.sink.take() else {
            return Err(MediaError::Writer("the encoder received no frames".into()));
        };
        sink.finish()?;
        let bytes = std::fs::metadata(&self.config.output)
            .map_err(|error| MediaError::io(format!("stat {}", self.config.output.display()), error))?
            .len();
        Ok(EncodeSummary {
            output: self.config.output.clone(),
            frames: self.frames_written,
            duration_s: self.config.duration_s(),
            bytes,
        })
    }

    /// The error that ended the encode: the audio thread's, if it failed, else a cancel.
    fn stopped(&self) -> MediaError {
        lock(&self.audio_error).take().unwrap_or_else(|| MediaError::Writer("the encode was cancelled".into()))
    }
}

impl Drop for WindowsEncoder {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.stop.store(true, Ordering::Release);
        if let Some(sink) = self.sink.take() {
            sink.abandon();
        }
    }
}

/// The sink writer, shared with the audio thread. Each thread calls it for its own stream, which Media Foundation
/// allows, and both threads are initialised as multithreaded (MTA) COM.
#[derive(Clone)]
struct SharedWriter(IMFSinkWriter);

// SAFETY: the sink writer is an MTA object. The audio thread and the writer thread call it for different streams, and
// the clone lives in the audio thread only.
unsafe impl Send for SharedWriter {}

/// The writer and its audio thread. Field order matters: the writer is released before `_startup` shuts Media
/// Foundation and COM down on the writer thread.
struct Sink {
    writer: SharedWriter,
    video_stream: u32,
    audio: Option<JoinHandle<()>>,
    /// Set by a cancel, a failed write, or a failed finish: both threads stop, and a blocked write is flushed.
    stop: Arc<AtomicBool>,
    /// Set by finish once the video has ended: the audio thread may end after its work.
    release: Arc<AtomicBool>,
    /// Audio frames written so far; finish waits no longer than `AUDIO_STALL_LIMIT` without a change.
    progress: Arc<AtomicU64>,
    audio_error: Arc<Mutex<Option<MediaError>>>,
    _startup: Startup,
}

impl Sink {
    /// Opens the file and its streams, and starts the audio thread with the mixer.
    fn open(
        config: &EncoderConfig,
        mixer: Option<Mixer>,
        stop: Arc<AtomicBool>,
        audio_error: Arc<Mutex<Option<MediaError>>>,
    ) -> Result<Self, MediaError> {
        let api = api()?;
        remove_reserved(&config.output)?;
        let startup = Startup::new(api)?;
        let attributes = sink_attributes(api, config)?;
        let url: Vec<u16> = config.output.as_os_str().encode_wide().chain(once(0)).collect();
        let mut raw: *mut c_void = ptr::null_mut();
        // SAFETY: the URL is NUL-terminated and lives for the call; no byte stream is given; the attributes are live.
        check(
            unsafe { (api.create_sink_writer)(PCWSTR(url.as_ptr()), ptr::null_mut(), attributes.as_raw(), &mut raw) },
            "creating the sink writer",
            None,
        )?;
        // SAFETY: a successful call returns an owned reference, which from_raw takes over.
        let writer = SharedWriter(unsafe { IMFSinkWriter::from_raw(raw) });
        let video_stream = add_video_stream(&writer.0, config)?;
        let audio_stream = mixer.as_ref().map(|_| add_audio_stream(&writer.0)).transpose()?;
        // SAFETY: every stream is set up and no sample has been written.
        unsafe { writer.0.BeginWriting() }.map_err(|error| mf_error("starting the writer", &error, None))?;
        let release = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU64::new(0));
        let audio = match (mixer, audio_stream) {
            (Some(mixer), Some(stream)) => {
                let shared = writer.clone();
                let (thread_stop, thread_release) = (Arc::clone(&stop), Arc::clone(&release));
                let (thread_progress, thread_error) = (Arc::clone(&progress), Arc::clone(&audio_error));
                let handle = thread::Builder::new()
                    .name("nsh-media-audio".into())
                    .spawn(move || {
                        run_audio_thread(
                            shared,
                            mixer,
                            stream,
                            thread_progress,
                            thread_stop,
                            thread_release,
                            thread_error,
                        )
                    })
                    .map_err(|error| MediaError::io("spawn the audio thread", error))?;
                Some(handle)
            }
            _ => None,
        };
        Ok(Self { writer, video_stream, audio, stop, release, progress, audio_error, _startup: startup })
    }

    fn write_video(&self, index: u64, frame: &Frame, fps: Fps) -> Result<(), MediaError> {
        let width = frame.size().width as usize;
        let bytes = yuv::nv12(frame, width)?;
        let start = video_time(index, fps);
        let sample = sample_from(&bytes, start, video_time(index + 1, fps) - start)?;
        write_sample(&self.writer.0, self.video_stream, &sample, &self.stop)
    }

    /// Ends the video stream, waits for the audio thread, and finalises the file.
    fn finish(mut self) -> Result<(), MediaError> {
        // SAFETY: NotifyEndOfSegment marks the end of the video stream; no video sample follows it.
        if let Err(error) = unsafe { self.writer.0.NotifyEndOfSegment(self.video_stream) } {
            self.halt();
            return Err(mf_error("ending the video", &error, None));
        }
        self.release.store(true, Ordering::Release);
        let joined = match self.audio.take() {
            Some(audio) => self.wait_audio(audio),
            None => Ok(()),
        };
        if let Some(error) = lock(&self.audio_error).take() {
            return Err(error);
        }
        joined?;
        if self.stop.load(Ordering::Acquire) {
            return Err(MediaError::Writer("the encode was cancelled".into()));
        }
        // SAFETY: every stream has ended, and the writer is not used after this call.
        unsafe { self.writer.0.Finalize() }.map_err(|error| mf_error("finishing the file", &error, None))
    }

    /// Waits for the audio thread. It fails when no audio frame is written for `AUDIO_STALL_LIMIT`.
    fn wait_audio(&self, audio: JoinHandle<()>) -> Result<(), MediaError> {
        let mut seen = self.progress.load(Ordering::Acquire);
        let mut changed = Instant::now();
        let mut flushed = false;
        loop {
            if audio.is_finished() {
                return audio.join().map_err(|_| MediaError::Writer("the audio thread panicked".into()));
            }
            if self.stop.load(Ordering::Acquire) && !flushed {
                flush_all(&self.writer.0);
                flushed = true;
            }
            let now = self.progress.load(Ordering::Acquire);
            if now != seen {
                seen = now;
                changed = Instant::now();
            }
            if changed.elapsed() > AUDIO_STALL_LIMIT {
                self.stop.store(true, Ordering::Release);
                flush_all(&self.writer.0);
                return Err(MediaError::Writer(format!(
                    "the audio stalled: no audio was written for {} s",
                    AUDIO_STALL_LIMIT.as_secs()
                )));
            }
            thread::sleep(POLL);
        }
    }

    /// Stops both threads and releases the audio thread within `STOP_LIMIT`. A thread that does not end is left running.
    fn halt(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.release.store(true, Ordering::Release);
        flush_all(&self.writer.0);
        if let Some(audio) = self.audio.take() {
            let started = Instant::now();
            while !audio.is_finished() && started.elapsed() < STOP_LIMIT {
                thread::sleep(POLL);
            }
        }
    }

    /// Releases the writer after an encode that did not finish.
    fn abandon(mut self) {
        self.halt();
    }
}

/// The audio thread: the mix is written, then the thread holds its stream open until the encode ends or stops. On a
/// failure or a stop it flushes the writer, which releases a write that the video thread is blocked in.
fn run_audio_thread(
    writer: SharedWriter,
    mixer: Mixer,
    stream: u32,
    progress: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    error_slot: Arc<Mutex<Option<MediaError>>>,
) {
    let outcome = match Com::new() {
        Ok(com) => {
            let outcome = audio_session(&writer, mixer, stream, &progress, &stop, &release);
            if outcome.is_err() || stop.load(Ordering::Acquire) {
                flush_all(&writer.0);
            }
            // The clone is released before COM is undone on this thread.
            drop(writer);
            drop(com);
            outcome
        }
        Err(error) => {
            drop(writer);
            Err(error)
        }
    };
    if let Err(error) = outcome {
        *lock(&error_slot) = Some(error);
        stop.store(true, Ordering::Release);
    }
}

fn audio_session(
    writer: &SharedWriter,
    mixer: Mixer,
    stream: u32,
    progress: &AtomicU64,
    stop: &AtomicBool,
    release: &AtomicBool,
) -> Result<(), MediaError> {
    write_audio(writer, mixer, stream, progress, stop)?;
    while !stop.load(Ordering::Acquire) && !release.load(Ordering::Acquire) {
        thread::sleep(IDLE_POLL);
    }
    Ok(())
}

/// Writes the mix to the audio stream, as fast as the writer takes it, then ends the stream.
fn write_audio(
    writer: &SharedWriter,
    mut mixer: Mixer,
    stream: u32,
    progress: &AtomicU64,
    stop: &AtomicBool,
) -> Result<(), MediaError> {
    let mut block = Vec::new();
    let mut written = 0u64;
    loop {
        let frames = mixer.next_block(&mut block)?;
        if frames == 0 {
            break;
        }
        let bytes: Vec<u8> = block.iter().flat_map(|sample| to_i16(*sample).to_le_bytes()).collect();
        let start = audio_time(written);
        let sample = sample_from(&bytes, start, audio_time(written + frames as u64) - start)?;
        write_sample(&writer.0, stream, &sample, stop)?;
        written += frames as u64;
        progress.store(written, Ordering::Release);
    }
    // SAFETY: NotifyEndOfSegment marks the end of this stream; no sample of it follows.
    unsafe { writer.0.NotifyEndOfSegment(stream) }.map_err(|error| mf_error("ending the audio", &error, None))
}

/// Flushes every stream of the writer, which ends any write that is blocked. An error leaves the wait to its limit.
fn flush_all(writer: &IMFSinkWriter) {
    // SAFETY: flushing every stream is allowed at any time on a live writer.
    let _ = unsafe { writer.Flush(MF_SINK_WRITER_ALL_STREAMS.0) };
}

/// COM on the current thread, as a multithreaded apartment. Undone by Drop on the same thread.
struct Com;

impl Com {
    fn new() -> Result<Self, MediaError> {
        // SAFETY: initialises COM on this thread; Drop undoes it on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|error| mf_error("initialising COM", &error, None))?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

/// Media Foundation for the process, started on the writer thread. Drop shuts it down, then COM is undone.
struct Startup {
    api: &'static Api,
    _com: Com,
}

impl Startup {
    fn new(api: &'static Api) -> Result<Self, MediaError> {
        let com = Com::new()?;
        // SAFETY: paired with the MFShutdown in Drop.
        check(unsafe { (api.startup)(MF_VERSION, MFSTARTUP_FULL) }, "starting Media Foundation", None)?;
        Ok(Self { api, _com: com })
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        // SAFETY: balances the MFStartup in Startup::new. A failed shutdown has nothing left to undo.
        let _ = unsafe { (self.api.shutdown)() };
    }
}

/// The Media Foundation entry points this encoder calls, resolved by name from mfplat.dll and mfreadwrite.dll. A
/// static import would stop the executable from starting on a machine without them.
struct Api {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    create_attributes: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
    create_media_type: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT,
    create_memory_buffer: unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT,
    create_sample: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT,
    create_sink_writer: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    enum_encoders: unsafe extern "system" fn(
        GUID,
        u32,
        *const MFT_REGISTER_TYPE_INFO,
        *const MFT_REGISTER_TYPE_INFO,
        *mut *mut *mut c_void,
        *mut u32,
    ) -> HRESULT,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The Media Foundation entry points, loaded on first use. Missing ones are a typed error.
fn api() -> Result<&'static Api, MediaError> {
    API.get_or_init(load_api).as_ref().map_err(|message| MediaError::Native { message: message.clone() })
}

fn load_api() -> Result<Api, String> {
    let mfplat = module("mfplat.dll")?;
    let mfreadwrite = module("mfreadwrite.dll")?;
    Ok(Api {
        startup: symbol(mfplat, "MFStartup")?,
        shutdown: symbol(mfplat, "MFShutdown")?,
        create_attributes: symbol(mfplat, "MFCreateAttributes")?,
        create_media_type: symbol(mfplat, "MFCreateMediaType")?,
        create_memory_buffer: symbol(mfplat, "MFCreateMemoryBuffer")?,
        create_sample: symbol(mfplat, "MFCreateSample")?,
        create_sink_writer: symbol(mfreadwrite, "MFCreateSinkWriterFromURL")?,
        enum_encoders: symbol(mfplat, "MFTEnumEx")?,
    })
}

/// Loads a DLL from the system directory only, never from the current directory or PATH.
fn module(name: &str) -> Result<HMODULE, String> {
    let wide: Vec<u16> = name.encode_utf16().chain(once(0)).collect();
    // SAFETY: the name is NUL-terminated and lives for the call; no file handle is given.
    unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|error| format!("Media Foundation is not installed: {name} could not be loaded ({error})"))
}

fn symbol<T: Copy>(module: HMODULE, name: &str) -> Result<T, String> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.push(0);
    // SAFETY: the name is NUL-terminated and lives for the call; the module stays loaded for the process.
    let address = unsafe { GetProcAddress(module, PCSTR(bytes.as_ptr())) }
        .ok_or_else(|| format!("Media Foundation has no {name}"))?;
    // SAFETY: T is a function-pointer type of Api, the size of a pointer, and the export has that signature.
    Ok(unsafe { std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, T>(&address) })
}

/// Whether an encoder for `codec` is installed: a software one only under the Software option. The probe runs on its
/// own thread, which starts and stops Media Foundation itself.
fn encoder_installed(codec: Codec, hardware: Hardware) -> Result<bool, MediaError> {
    let api = api()?;
    let subtype = match codec {
        Codec::Hevc => MFVideoFormat_HEVC,
        _ => MFVideoFormat_H264,
    };
    let flags = if hardware == Hardware::Software { ENUM_SOFTWARE } else { ENUM_ALL };
    thread::scope(|scope| {
        scope
            .spawn(move || -> Result<bool, MediaError> {
                let _startup = Startup::new(api)?;
                let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: subtype };
                let mut activates: *mut *mut c_void = ptr::null_mut();
                let mut count = 0u32;
                // SAFETY: the output type lives for the call; the array and its items are released below.
                check(
                    unsafe {
                        (api.enum_encoders)(
                            MFT_CATEGORY_VIDEO_ENCODER,
                            flags,
                            ptr::null(),
                            &output,
                            &mut activates,
                            &mut count,
                        )
                    },
                    "looking for an encoder",
                    None,
                )?;
                for index in 0..count as usize {
                    // SAFETY: MFTEnumEx returns `count` owned IMFActivate references in its array.
                    drop(unsafe { IMFActivate::from_raw(*activates.add(index)) });
                }
                if !activates.is_null() {
                    // SAFETY: the array was allocated by MFTEnumEx with CoTaskMemAlloc.
                    unsafe { CoTaskMemFree(Some(activates.cast_const().cast())) };
                }
                Ok(count > 0)
            })
            .join()
            .unwrap_or_else(|_| Err(MediaError::Writer("the encoder probe thread panicked".into())))
    })
}

/// The sink writer's attributes: hardware transforms as the Hardware option asks, and throttling on.
fn sink_attributes(api: &Api, config: &EncoderConfig) -> Result<IMFAttributes, MediaError> {
    let attributes = attributes(api, 2)?;
    set_u32(&attributes, &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, u32::from(config.hardware != Hardware::Software))?;
    // Throttling stays on: WriteSample waits while the encoder is behind, so frames are never queued without bound.
    set_u32(&attributes, &MF_SINK_WRITER_DISABLE_THROTTLING, 0)?;
    Ok(attributes)
}

/// Adds the H.264 or HEVC output stream and sets the NV12 input for it. Returns the stream index.
fn add_video_stream(writer: &IMFSinkWriter, config: &EncoderConfig) -> Result<u32, MediaError> {
    let subject = Some((codec_label(config.codec), Some(config.size)));
    let (subtype, profile) = match config.codec {
        Codec::H264 => (MFVideoFormat_H264, Some(H264_PROFILE_HIGH)),
        Codec::Hevc => (MFVideoFormat_HEVC, None),
        other => return Err(MediaError::invalid_config(format!("Media Foundation cannot encode {other}"))),
    };
    let output = video_type(config, &subtype)?;
    set_u32(&output, &MF_MT_AVG_BITRATE, video_bitrate(config)?)?;
    if let Some(profile) = profile {
        set_u32(&output, &MF_MT_MPEG2_PROFILE, profile)?;
    }
    // SAFETY: the output type is complete; AddStream copies what it needs.
    let stream =
        unsafe { writer.AddStream(&output) }.map_err(|error| mf_error("adding the video stream", &error, subject))?;
    let input = video_type(config, &MFVideoFormat_NV12)?;
    set_u32(&input, &MF_MT_DEFAULT_STRIDE, config.size.width)?;
    // SAFETY: the input type matches the NV12 frames that `write_video` writes.
    unsafe { writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>) }
        .map_err(|error| mf_error("setting the NV12 input", &error, subject))?;
    Ok(stream)
}

/// Adds the AAC output stream and sets 16-bit stereo 48 kHz PCM input for it. Returns the stream index.
fn add_audio_stream(writer: &IMFSinkWriter) -> Result<u32, MediaError> {
    let subject = Some(("AAC", None));
    let output = media_type()?;
    set_guid(&output, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    set_guid(&output, &MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
    set_audio_common(&output)?;
    set_u32(&output, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
    set_u32(&output, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 1)?;
    set_u32(&output, &MF_MT_AAC_PAYLOAD_TYPE, 0)?;
    set_u32(&output, &MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, AAC_PROFILE_LEVEL)?;
    // SAFETY: the output type is complete; AddStream copies what it needs.
    let stream =
        unsafe { writer.AddStream(&output) }.map_err(|error| mf_error("adding the audio stream", &error, subject))?;
    let input = media_type()?;
    set_guid(&input, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    set_guid(&input, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
    set_audio_common(&input)?;
    set_u32(&input, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MIX_RATE * 4)?;
    set_u32(&input, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
    // SAFETY: the input type matches the PCM blocks that `write_audio` writes.
    unsafe { writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>) }
        .map_err(|error| mf_error("setting the PCM input", &error, subject))?;
    Ok(stream)
}

fn set_audio_common(media: &IMFMediaType) -> Result<(), MediaError> {
    set_u32(media, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    set_u32(media, &MF_MT_AUDIO_SAMPLES_PER_SECOND, MIX_RATE)?;
    set_u32(media, &MF_MT_AUDIO_NUM_CHANNELS, 2)
}

/// A video media type with the frame geometry and the BT.709 tags, for the output or the NV12 input.
fn video_type(config: &EncoderConfig, subtype: &GUID) -> Result<IMFMediaType, MediaError> {
    let media = media_type()?;
    set_guid(&media, &MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    set_guid(&media, &MF_MT_SUBTYPE, subtype)?;
    set_u64(&media, &MF_MT_FRAME_SIZE, pack(config.size.width, config.size.height))?;
    set_u64(&media, &MF_MT_FRAME_RATE, pack(config.fps.num(), config.fps.den()))?;
    set_u64(&media, &MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
    set_u32(&media, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    set_u32(&media, &MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    set_u32(&media, &MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    set_u32(&media, &MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    set_u32(&media, &MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    Ok(media)
}

/// The average bit rate in bits per second: the bit rate set, else the rate for the CRF, else 12 Mbit/s. The CRF
/// rate is 12 Mbit/s at CRF 18 and halves for every 6 steps higher, the x264 rule of thumb. It is not calibrated.
fn video_bitrate(config: &EncoderConfig) -> Result<u32, MediaError> {
    let bits = match (config.bitrate, config.crf) {
        (Some(bitrate), _) => bitrate,
        (None, Some(crf)) => (12_000_000.0 * 2f64.powf((18.0 - f64::from(crf)) / 6.0)).round() as u64,
        (None, None) => 12_000_000,
    };
    u32::try_from(bits).map_err(|_| MediaError::invalid_config(format!("bit rate {bits} is too large")))
}

/// The video frame `index` starts at, in 100 ns units. Computed from the index, so the times never drift.
fn video_time(index: u64, fps: Fps) -> i64 {
    (u128::from(index) * u128::from(fps.den()) * 10_000_000 / u128::from(fps.num())) as i64
}

/// The audio frame `index` starts at, in 100 ns units.
fn audio_time(index: u64) -> i64 {
    (u128::from(index) * 10_000_000 / u128::from(MIX_RATE)) as i64
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn codec_label(codec: Codec) -> &'static str {
    match codec {
        Codec::Hevc => "HEVC",
        _ => "H.264",
    }
}

/// A sample holding `bytes`, at `time` for `duration` (100 ns units).
fn sample_from(bytes: &[u8], time: i64, duration: i64) -> Result<IMFSample, MediaError> {
    let api = api()?;
    let mut buffer_raw: *mut c_void = ptr::null_mut();
    // SAFETY: the out pointer is valid for one write.
    check(unsafe { (api.create_memory_buffer)(bytes.len() as u32, &mut buffer_raw) }, "creating a media buffer", None)?;
    // SAFETY: a successful call returns an owned reference, which from_raw takes over.
    let buffer = unsafe { IMFMediaBuffer::from_raw(buffer_raw) };
    let mut destination: *mut u8 = ptr::null_mut();
    // SAFETY: Lock gives a pointer to `bytes.len()` writable bytes until Unlock; the copy stays inside them.
    unsafe {
        buffer.Lock(&mut destination, None, None).map_err(|error| mf_error("locking a media buffer", &error, None))?;
        ptr::copy_nonoverlapping(bytes.as_ptr(), destination, bytes.len());
        buffer.Unlock().map_err(|error| mf_error("unlocking a media buffer", &error, None))?;
        buffer.SetCurrentLength(bytes.len() as u32).map_err(|error| mf_error("sizing a media buffer", &error, None))?;
    }
    let mut sample_raw: *mut c_void = ptr::null_mut();
    // SAFETY: the out pointer is valid for one write.
    check(unsafe { (api.create_sample)(&mut sample_raw) }, "creating a sample", None)?;
    // SAFETY: a successful call returns an owned reference, which from_raw takes over.
    let sample = unsafe { IMFSample::from_raw(sample_raw) };
    // SAFETY: the sample and the buffer are live; the times are in 100 ns units.
    unsafe {
        sample.AddBuffer(&buffer).map_err(|error| mf_error("adding a buffer to a sample", &error, None))?;
        sample.SetSampleTime(time).map_err(|error| mf_error("setting a sample time", &error, None))?;
        sample.SetSampleDuration(duration).map_err(|error| mf_error("setting a sample duration", &error, None))?;
    }
    Ok(sample)
}

fn write_sample(writer: &IMFSinkWriter, stream: u32, sample: &IMFSample, stop: &AtomicBool) -> Result<(), MediaError> {
    if stop.load(Ordering::Acquire) {
        return Err(MediaError::Writer("the encode was cancelled".into()));
    }
    // SAFETY: the writer is writing and the sample matches the stream's input type. With throttling on, this waits
    // while the encoder is behind; a stop flushes the writer, which returns it.
    unsafe { writer.WriteSample(stream, sample) }.map_err(|error| mf_error("writing a sample", &error, None))
}

fn attributes(api: &Api, count: u32) -> Result<IMFAttributes, MediaError> {
    let mut raw: *mut c_void = ptr::null_mut();
    // SAFETY: the out pointer is valid for one write.
    check(unsafe { (api.create_attributes)(&mut raw, count) }, "creating the writer attributes", None)?;
    // SAFETY: a successful call returns an owned reference, which from_raw takes over.
    Ok(unsafe { IMFAttributes::from_raw(raw) })
}

fn media_type() -> Result<IMFMediaType, MediaError> {
    let api = api()?;
    let mut raw: *mut c_void = ptr::null_mut();
    // SAFETY: the out pointer is valid for one write.
    check(unsafe { (api.create_media_type)(&mut raw) }, "creating a media type", None)?;
    // SAFETY: a successful call returns an owned reference, which from_raw takes over.
    Ok(unsafe { IMFMediaType::from_raw(raw) })
}

fn set_u32(attributes: &IMFAttributes, key: &GUID, value: u32) -> Result<(), MediaError> {
    // SAFETY: the key is a live GUID for the duration of the call.
    unsafe { attributes.SetUINT32(key, value) }.map_err(|error| mf_error("setting a media attribute", &error, None))
}

fn set_u64(attributes: &IMFAttributes, key: &GUID, value: u64) -> Result<(), MediaError> {
    // SAFETY: the key is a live GUID for the duration of the call.
    unsafe { attributes.SetUINT64(key, value) }.map_err(|error| mf_error("setting a media attribute", &error, None))
}

fn set_guid(attributes: &IMFAttributes, key: &GUID, value: &GUID) -> Result<(), MediaError> {
    // SAFETY: both GUIDs are live for the duration of the call.
    unsafe { attributes.SetGUID(key, value) }.map_err(|error| mf_error("setting a media attribute", &error, None))
}

/// Removes the empty file the render reserved for the output. A file with content is kept, and the encode fails.
fn remove_reserved(output: &Path) -> Result<(), MediaError> {
    match std::fs::metadata(output) {
        Ok(metadata) if metadata.len() == 0 => std::fs::remove_file(output)
            .map_err(|error| MediaError::io(format!("removing the reserved file {}", output.display()), error)),
        Ok(_) => Err(MediaError::invalid_config(format!("{} already has content", output.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(MediaError::io(format!("checking {}", output.display()), error)),
    }
}

fn check(result: HRESULT, context: &str, subject: Subject<'_>) -> Result<(), MediaError> {
    result.ok().map_err(|error| mf_error(context, &error, subject))
}

/// What a Media Foundation call was for: the codec, and for a video stream its frame size.
type Subject<'a> = Option<(&'a str, Option<FrameSize>)>;

/// A Media Foundation failure with its context and HRESULT. For a stream, a missing encoder and a refused media type
/// each get a message that names the codec.
fn mf_error(context: &str, error: &windows::core::Error, subject: Subject<'_>) -> MediaError {
    let code = error.code().0;
    if let Some((codec, size)) = subject {
        if code == CODEC_NOT_FOUND {
            return MediaError::invalid_config(format!(
                "no {codec} encoder is installed on this Windows; use --encoder ffmpeg"
            ));
        }
        if code == INVALID_MEDIA_TYPE {
            let at = size.map(|size| format!(" at {size}")).unwrap_or_default();
            return MediaError::Native {
                message: format!(
                    "Media Foundation refused {codec}{at} (HRESULT 0x{:08X}); use --encoder ffmpeg",
                    code as u32
                ),
            };
        }
    }
    MediaError::Native { message: format!("{context}: {error} (HRESULT 0x{:08X})", code as u32) }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntsc_frame_times_are_exact_and_do_not_drift() {
        let fps = Fps::new(30_000, 1001);
        assert_eq!(video_time(0, fps), 0);
        assert_eq!(video_time(1, fps), 333_666);
        // 30000 frames are exactly 1001 seconds.
        assert_eq!(video_time(30_000, fps), 10_010_000_000);
    }

    #[test]
    fn audio_times_follow_the_48_khz_frames() {
        assert_eq!(audio_time(48_000), 10_000_000);
        assert_eq!(audio_time(1), 208);
    }

    #[test]
    fn bit_rate_from_crf_halves_every_six_steps() {
        let mut config = EncoderConfig::new("out.mp4", FrameSize::new(2, 2), Fps::new(30, 1), 1, Codec::H264);
        assert_eq!(video_bitrate(&config).unwrap(), 12_000_000);
        config.crf = Some(24);
        assert_eq!(video_bitrate(&config).unwrap(), 6_000_000);
        config.bitrate = Some(8_000_000);
        assert_eq!(video_bitrate(&config).unwrap(), 8_000_000);
    }

    #[test]
    fn a_missing_encoder_and_a_refused_media_type_have_their_own_messages() {
        let subject = Some(("H.264", None));
        let missing =
            mf_error("adding the video stream", &windows::core::Error::from(HRESULT(CODEC_NOT_FOUND)), subject);
        assert!(missing.to_string().contains("no H.264 encoder is installed"), "{missing}");
        let refused = mf_error(
            "setting the NV12 input",
            &windows::core::Error::from(HRESULT(INVALID_MEDIA_TYPE)),
            Some(("H.264", Some(FrameSize::new(2, 2)))),
        );
        let text = refused.to_string();
        assert!(text.contains("Media Foundation refused H.264 at 2x2"), "{text}");
        assert!(text.contains("HRESULT 0xC00D36B4"), "{text}");
        let other = mf_error("adding the video stream", &windows::core::Error::from(HRESULT(-1)), subject);
        assert!(other.to_string().contains("HRESULT 0xFFFFFFFF"), "{other}");
    }
}
