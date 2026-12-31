//! The microphone's samples, for Whisper (`whisper`). Apple's recognizers
//! open it themselves (`mac`, `swift/Analyzer.swift`).

use crate::SpeechError;
use block2::RcBlock;
use core::ptr::NonNull;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_avf_audio::{AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSBundle, NSString};

pub struct Mic {
    engine: Retained<AVAudioEngine>,
    /// Samples a second.
    pub rate: f64,
    stopped: std::cell::Cell<bool>,
}

/// The mic is allowed; the first time, macOS asks, and this start fails
/// (as Apple's recognizer does then): the next one works.
fn allowed() -> Result<(), SpeechError> {
    // Without the words macOS shows, it ends the app at the first use.
    if NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str("NSMicrophoneUsageDescription")).is_none() {
        return Err(SpeechError::Backend("no Info.plist (run `scripts/bundle.sh` once, then launch the .app)".into()));
    }
    // SAFETY: a constant, and class methods taking it.
    unsafe {
        let audio = AVMediaTypeAudio.ok_or_else(|| SpeechError::Backend("AVMediaTypeAudio missing".into()))?;
        match AVCaptureDevice::authorizationStatusForMediaType(audio) {
            AVAuthorizationStatus::Authorized => Ok(()),
            AVAuthorizationStatus::NotDetermined => {
                let nothing = RcBlock::new(|_: Bool| {});
                AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &nothing);
                Err(SpeechError::NotAuthorized)
            }
            _ => Err(SpeechError::NotAuthorized),
        }
    }
}

impl Mic {
    /// Each buffer's samples go to `heard`, on the audio's own thread.
    pub fn start(heard: impl Fn(&[f32]) + Send + Sync + 'static) -> Result<Self, SpeechError> {
        allowed()?;
        // SAFETY: the engine is used from this thread only. The tap's buffer
        // is valid during the call, its channel 0 `frameLength` floats long
        // (the input node's format is deinterleaved floats).
        unsafe {
            let engine = AVAudioEngine::new();
            let input = engine.inputNode();
            engine.prepare();
            let format = input.outputFormatForBus(0);
            let rate = format.sampleRate();
            // No mic at all: a tap on that would raise an exception.
            if rate <= 0. || format.channelCount() == 0 {
                return Err(SpeechError::Backend("no microphone".into()));
            }
            let tap: RcBlock<dyn Fn(NonNull<AVAudioPCMBuffer>, NonNull<AVAudioTime>)> = RcBlock::new(move |b: NonNull<AVAudioPCMBuffer>, _| {
                let b = b.as_ref();
                let ch = b.floatChannelData();
                let n = b.frameLength() as usize;
                if !ch.is_null() && n > 0 {
                    heard(core::slice::from_raw_parts((*ch).as_ptr(), n));
                }
            });
            // The node keeps its own copy of the block.
            input.installTapOnBus_bufferSize_format_block(0, 4096, Some(&format), &*tap as *const _ as *mut _);
            let mic = Self { engine, rate, stopped: Default::default() };
            // On failure `mic` is dropped, and its tap removed.
            mic.engine.startAndReturnError().map_err(|e| SpeechError::Backend(format!("engine start: {e:?}")))?;
            Ok(mic)
        }
    }

    pub fn stop(&self) {
        if self.stopped.replace(true) {
            return;
        }
        unsafe {
            self.engine.stop();
            self.engine.inputNode().removeTapOnBus(0);
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop();
    }
}
