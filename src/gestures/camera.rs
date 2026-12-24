//! Camera setup and macOS permission handling.

use std::{error::Error, io, sync::mpsc};

use nokhwa::{
    Camera, FormatDecoder,
    pixel_format::RgbFormat,
    utils::{ApiBackend, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType},
};
use nokhwa_bindings_macos::AVCaptureDevice;

const CAMERA_INDEX: CameraIndex = CameraIndex::Index(0);
const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;
const FPS: u32 = 30;

pub(super) fn open_camera() -> Result<Camera, Box<dyn Error>> {
    // macOS answers the permission request through a callback.
    let (permission_sender, permission_receiver) = mpsc::channel();
    nokhwa::nokhwa_initialize(move |granted| {
        let _ = permission_sender.send(granted);
    });
    let granted = permission_receiver.recv()?;
    println!("Camera permission: {granted}");
    if !granted {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "macOS denied camera access",
        )
        .into());
    }

    // Ask macOS which combinations of resolution, pixel format and FPS it supports.
    let device = AVCaptureDevice::new(&CAMERA_INDEX)?;
    let mut formats = device.supported_formats()?;
    formats.sort_unstable();
    formats.dedup();

    // Keep formats that the library can convert to RGB images.
    let decodable_formats = formats
        .iter()
        .copied()
        .filter(|format| RgbFormat::FORMATS.contains(&format.format()));
    let selected_format = decodable_formats
        .min_by_key(|format| {
            let width_diff = u64::from(format.width().abs_diff(WIDTH));
            let height_diff = u64::from(format.height().abs_diff(HEIGHT));
            let resolution_distance = width_diff * width_diff + height_diff * height_diff;
            let fps_distance = format.frame_rate().abs_diff(FPS);
            // Prefer NV12, then pick the closest resolution and frame rate.
            let other_format = format.format() != FrameFormat::NV12;
            (other_format, resolution_distance, fps_distance)
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "camera has no RGB-decodable formats",
            )
        })?;

    let request = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Exact(selected_format));
    let camera = Camera::with_backend(CAMERA_INDEX, request, ApiBackend::AVFoundation)?;

    Ok(camera)
}
