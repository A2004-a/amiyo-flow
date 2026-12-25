//! macOS microphone permission. Without it CoreAudio silently delivers zeros instead of an error.

use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use std::sync::mpsc::channel;
use std::time::Duration;

const DENIED: &str = "Microphone access is off. Turn on AMIYO FLOW in System Settings > Privacy & Security > Microphone, then reopen the app.";

/// Asks for microphone access if needed and waits for the answer. Must not run on the main thread.
pub fn ensure_microphone_access() -> Result<(), String> {
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Ok(());
    };
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status == AVAuthorizationStatus::Authorized {
        return Ok(());
    }
    if status != AVAuthorizationStatus::NotDetermined {
        return Err(DENIED.to_string());
    }
    let (tx, rx) = channel();
    let handler = block2::RcBlock::new(move |granted: Bool| {
        let _ = tx.send(granted.as_bool());
    });
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(true) => Ok(()),
        _ => Err(DENIED.to_string()),
    }
}
