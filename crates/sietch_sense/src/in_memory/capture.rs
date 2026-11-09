use std::{collections::VecDeque, sync::Mutex};

use futures::future::{BoxFuture, FutureExt};

use super::lock;
use crate::{
    traits::{CameraCapture, ScreenCapture},
    types::{CameraRequest, Image, ScreenRequest, SenseError, Sensor},
};

/// One scripted capture: an image or an error.
pub type CaptureStep = Result<Image, SenseError>;

fn next(script: &Mutex<VecDeque<CaptureStep>>, sensor: Sensor) -> Result<Image, SenseError> {
    lock(script)?
        .pop_front()
        .unwrap_or(Err(SenseError::DeviceUnavailable(sensor)))
}

/// A screen that yields scripted images; once the script is spent it is unavailable.
#[derive(Debug)]
pub struct InMemoryScreenCapture {
    script: Mutex<VecDeque<CaptureStep>>,
}

impl InMemoryScreenCapture {
    /// A screen playing `script`.
    #[must_use]
    pub fn new(script: Vec<CaptureStep>) -> Self {
        Self {
            script: Mutex::new(script.into()),
        }
    }
}

impl ScreenCapture for InMemoryScreenCapture {
    fn capture(&self, _request: ScreenRequest) -> BoxFuture<'_, Result<Image, SenseError>> {
        async move { next(&self.script, Sensor::Screen) }.boxed()
    }
}

/// A camera that yields scripted images; once the script is spent it is unavailable.
#[derive(Debug)]
pub struct InMemoryCameraCapture {
    script: Mutex<VecDeque<CaptureStep>>,
}

impl InMemoryCameraCapture {
    /// A camera playing `script`.
    #[must_use]
    pub fn new(script: Vec<CaptureStep>) -> Self {
        Self {
            script: Mutex::new(script.into()),
        }
    }
}

impl CameraCapture for InMemoryCameraCapture {
    fn capture(&self, _request: CameraRequest) -> BoxFuture<'_, Result<Image, SenseError>> {
        async move { next(&self.script, Sensor::Camera) }.boxed()
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use futures::executor::block_on;

    use super::*;
    use crate::types::ImageFormat;

    fn image(width: u32) -> Image {
        Image::new(width, 1, ImageFormat::Png, Bytes::from_static(b"x")).unwrap()
    }

    #[test]
    fn screen_yields_script_then_unavailable() {
        let screen = InMemoryScreenCapture::new(vec![
            Ok(image(2)),
            Err(SenseError::Unsupported(Sensor::Screen)),
        ]);
        assert_eq!(
            block_on(screen.capture(ScreenRequest::default())),
            Ok(image(2))
        );
        assert_eq!(
            block_on(screen.capture(ScreenRequest::default())),
            Err(SenseError::Unsupported(Sensor::Screen))
        );
        assert_eq!(
            block_on(screen.capture(ScreenRequest::default())),
            Err(SenseError::DeviceUnavailable(Sensor::Screen))
        );
    }

    #[test]
    fn camera_yields_script_then_unavailable() {
        let camera = InMemoryCameraCapture::new(vec![Ok(image(3))]);
        assert_eq!(
            block_on(camera.capture(CameraRequest::default())),
            Ok(image(3))
        );
        assert_eq!(
            block_on(camera.capture(CameraRequest::default())),
            Err(SenseError::DeviceUnavailable(Sensor::Camera))
        );
    }
}
