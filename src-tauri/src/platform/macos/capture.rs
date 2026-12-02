use crate::platform::traits::{CaptureRect, CapturedFrame, ScreenGrabber};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static CAPTURE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Grabs the screen with the system `screencapture` tool (needs Screen Recording permission).
#[derive(Default)]
pub struct MacosScreenGrabber {
    pub scale_factor: f64,
    pub origin_override: Option<(i32, i32)>,
}

impl MacosScreenGrabber {
    pub fn with_scale_and_origin(scale_factor: f64, origin_override: Option<(i32, i32)>) -> Self {
        Self {
            scale_factor,
            origin_override,
        }
    }
}

/// Converts a logical rect (relative to a monitor whose physical origin is known) to the global
/// point-based coordinates that `screencapture -R` expects.
pub fn region_in_points(
    rect: CaptureRect,
    scale_factor: f64,
    origin: Option<(i32, i32)>,
) -> (i32, i32, u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.25 {
        scale_factor
    } else {
        1.0
    };
    let (ox, oy) = origin.unwrap_or((0, 0));
    let x = (f64::from(ox) / scale).round() as i32 + rect.x;
    let y = (f64::from(oy) / scale).round() as i32 + rect.y;
    (x, y, rect.width.max(1), rect.height.max(1))
}

impl ScreenGrabber for MacosScreenGrabber {
    fn capture_screen(&self, rect: Option<CaptureRect>) -> Result<CapturedFrame, String> {
        let seq = CAPTURE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("oc-frame-{}-{seq}.png", std::process::id()));
        let mut cmd = Command::new("/usr/sbin/screencapture");
        cmd.args(["-x", "-t", "png"]);
        if let Some(r) = rect {
            let (x, y, w, h) = region_in_points(r, self.scale_factor, self.origin_override);
            cmd.arg("-R").arg(format!("{x},{y},{w},{h}"));
        }
        cmd.arg(&path);
        let out = cmd
            .output()
            .map_err(|e| format!("failed running screencapture: {e}"))?;
        if !out.status.success() || !path.exists() {
            let _ = std::fs::remove_file(&path);
            return Err("Screen capture failed. Allow OpenCluely under System Settings -> Privacy & Security -> Screen Recording, then try again.".to_string());
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("failed reading capture: {e}"));
        let _ = std::fs::remove_file(&path);
        let img = image::load_from_memory(&bytes?)
            .map_err(|e| format!("failed decoding capture: {e}"))?
            .into_rgba8();
        let (width, height) = img.dimensions();
        Ok(CapturedFrame {
            width,
            height,
            scale_factor: self.scale_factor.max(1.0),
            rgba: img.into_raw(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_converts_physical_origin_to_points() {
        let r = CaptureRect {
            x: 10,
            y: 20,
            width: 300,
            height: 200,
        };
        assert_eq!(
            region_in_points(r, 2.0, Some((2880, 0))),
            (1450, 20, 300, 200)
        );
        assert_eq!(region_in_points(r, 1.0, None), (10, 20, 300, 200));
    }
}
