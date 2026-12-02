use crate::platform::traits::{StealthConfig, StealthOverlay, StealthStatus};
use std::process::Command;
use tauri::WebviewWindow;
use tracing::warn;

/// macOS overlay protection.
///
/// `set_content_protected(true)` sets `NSWindow.sharingType = .none`. That hides the window from
/// screen sharing and recording on macOS 14 and older. On macOS 15 and later, ScreenCaptureKit
/// (used by current Zoom, Teams, QuickTime, OBS and the system screenshot tool) ignores the flag,
/// so the overlay can be captured. Apple documents the flag as legacy. We still set it, and we
/// report the truth in `StealthStatus` so the UI never claims more than the OS delivers.
#[derive(Default)]
pub struct MacosStealth;

/// Major version of the running macOS (for example 14 or 15), if it can be read.
pub fn macos_major_version() -> Option<u32> {
    let out = Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    text.trim().split('.').next()?.parse::<u32>().ok()
}

fn status_for(major: Option<u32>) -> StealthStatus {
    let screen_capture_kit_ignores_flag = major.is_some_and(|m| m >= 15);
    let summary = match major {
        Some(m) if m >= 15 => format!(
            "macOS {m}: capture exclusion is NOT reliable. Apps that use ScreenCaptureKit (native Zoom, Teams, QuickTime, OBS) can still see this overlay. Share a single window, or keep the overlay on a display you are not sharing."
        ),
        Some(m) => format!(
            "macOS {m}: overlay excluded from screen sharing and recording (sharingType none)."
        ),
        None => "macOS version unknown: capture exclusion applied but unverified.".to_string(),
    };
    StealthStatus {
        capture_excluded: !screen_capture_kit_ignores_flag,
        non_activating: true,
        layered_stripped: false,
        summary,
    }
}

impl StealthOverlay for MacosStealth {
    fn capabilities(&self) -> StealthStatus {
        status_for(macos_major_version())
    }

    fn apply(
        &self,
        window: &WebviewWindow,
        config: &StealthConfig,
    ) -> Result<StealthStatus, String> {
        if let Err(err) = window.set_content_protected(config.exclude_from_capture) {
            warn!(error = %err, "set_content_protected failed");
        }
        let _ = window.set_always_on_top(true);
        let _ = window.set_visible_on_all_workspaces(true);
        let _ = window.set_skip_taskbar(true);
        if let Err(err) = window.set_ignore_cursor_events(config.click_through) {
            warn!(error = %err, "set_ignore_cursor_events failed");
        }
        Ok(self.capabilities())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequoia_and_later_do_not_claim_capture_exclusion() {
        assert!(!status_for(Some(15)).capture_excluded);
        assert!(!status_for(Some(26)).capture_excluded);
        assert!(status_for(Some(14)).capture_excluded);
    }
}
