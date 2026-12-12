use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{EncodeSummary, Encoder, EncoderCancel, Frame, MediaError};

/// The message a [`FrameSender`] reports when its writer has already stopped.
pub const WRITER_STOPPED: &str = "the encoder writer has stopped";

/// Cloneable producer handle for an [`OrderedWriter`]. Every clone must be dropped before
/// [`OrderedWriter::finish`] so the writer sees end-of-stream.
#[derive(Clone, Debug)]
pub struct FrameSender {
    tx: Arc<SyncSender<(u64, Frame)>>,
}

impl FrameSender {
    /// Queues `frame` at `index`, blocking while the writer is behind.
    pub fn send(&self, index: u64, frame: Frame) -> Result<(), MediaError> {
        self.tx.send((index, frame)).map_err(|_| MediaError::Writer(WRITER_STOPPED.into()))
    }
}

/// Writes frames from several producer threads to ffmpeg in index order.
///
/// Reordering buffers frames until the missing index arrives, so producers should claim frame
/// indices in ascending order; a delayed frame 0 can otherwise grow the buffer by a whole video.
pub struct OrderedWriter {
    sender: FrameSender,
    thread: JoinHandle<Result<EncodeSummary, MediaError>>,
    cancel: EncoderCancel,
}

impl OrderedWriter {
    /// Starts the writer thread. Accepts an ffmpeg encoder or any [`Encoder`].
    pub fn new(encoder: impl Into<Encoder>, capacity: usize) -> Result<Self, MediaError> {
        let encoder = encoder.into();
        let (tx, rx) = mpsc::sync_channel(capacity.max(1));
        let cancel = encoder.cancel_handle();
        let thread = thread::Builder::new()
            .name("nsh-media-writer".into())
            .spawn(move || write_in_order(encoder, rx))
            .map_err(|error| MediaError::io("spawn the encoder writer thread", error))?;
        Ok(Self { sender: FrameSender { tx: Arc::new(tx) }, thread, cancel })
    }

    pub fn sender(&self) -> FrameSender {
        self.sender.clone()
    }

    /// Drops this writer's sender and waits for ffmpeg. Fails if frames are missing or ffmpeg
    /// exited non-zero; the error carries the tail of ffmpeg's stderr.
    pub fn finish(self) -> Result<EncodeSummary, MediaError> {
        drop(self.sender);
        join(self.thread)
    }

    /// Ends the stream like [`OrderedWriter::finish`], but kills ffmpeg when the writer is still
    /// running `grace` later. A writer stuck in a write to a stalled ffmpeg ends that way: the
    /// killed child closes the pipe, so the write fails. Frames already queued are still written.
    pub fn abort(self, grace: Duration) -> Result<EncodeSummary, MediaError> {
        let Self { sender, thread, cancel } = self;
        drop(sender);
        let started = Instant::now();
        while !thread.is_finished() && started.elapsed() < grace {
            thread::sleep(Duration::from_millis(10));
        }
        if !thread.is_finished() {
            cancel.kill();
        }
        join(thread)
    }
}

fn join(thread: JoinHandle<Result<EncodeSummary, MediaError>>) -> Result<EncodeSummary, MediaError> {
    match thread.join() {
        Ok(result) => result,
        Err(_) => Err(MediaError::Writer("the encoder writer thread panicked".into())),
    }
}

fn write_in_order(mut encoder: Encoder, rx: Receiver<(u64, Frame)>) -> Result<EncodeSummary, MediaError> {
    let expected = encoder.config().frames;
    let mut pending = BTreeMap::new();
    let mut next = 0u64;
    for (index, frame) in rx {
        if index >= expected {
            return Err(MediaError::Writer(format!("frame index {index} is outside 0..{expected}")));
        }
        if index < next {
            return Err(MediaError::Writer(format!("frame index {index} was sent twice")));
        }
        if index == next && pending.is_empty() {
            encoder.write_frame(&frame)?;
            next += 1;
            continue;
        }
        if pending.insert(index, frame).is_some() {
            return Err(MediaError::Writer(format!("frame index {index} was sent twice")));
        }
        while let Some(frame) = pending.remove(&next) {
            encoder.write_frame(&frame)?;
            next += 1;
        }
    }
    drop(pending);
    encoder.finish()
}
