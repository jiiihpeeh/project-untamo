use camera::{CameraSystem, CaptureRequest, DeviceSelector, Orientation};

use super::convert::{RgbaFrame, apply_orientation, rgba_from_frame, validate_plane, yuv_to_rgb};
use super::luma::luma_from_frame;
use super::preview::preview_rgba_from_frame;
use super::{LumaFrame, decode_qr_luma, decode_qr_luma_multiscale, resized_luma};

#[cfg(test)]
pub(crate) fn decode_qr(frame: &RgbaFrame) -> Option<String> {
    if frame.width == 0 || frame.height == 0 || frame.rgba.len() < frame.width * frame.height * 4 {
        return None;
    }
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(frame.width, frame.height, |x, y| {
            let index = (y * frame.width + x) * 4;
            let r = frame.rgba[index] as u32;
            let g = frame.rgba[index + 1] as u32;
            let b = frame.rgba[index + 2] as u32;
            ((77 * r + 150 * g + 29 * b) >> 8) as u8
        });
    let grids = prepared.detect_grids();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode()
            && !content.is_empty()
        {
            return Some(content);
        }
    }
    None
}

fn qr_image(payload: &str) -> RgbaFrame {
    let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
    let image = code
        .render::<image::Luma<u8>>()
        .quiet_zone(true)
        .min_dimensions(240, 240)
        .build();
    let width = image.width() as usize;
    let height = image.height() as usize;
    let mut rgba = Vec::with_capacity(width * height * 4);
    for luma in image.into_raw() {
        rgba.extend_from_slice(&[luma, luma, luma, 255]);
    }
    RgbaFrame {
        width,
        height,
        rgba,
    }
}

#[test]
fn yuv_chroma_plane_length_allows_last_sample_only() {
    // 640x480 YUV_420_888 interleaved U/V planes can report a length that
    // ends at the final sample byte rather than the full row stride.
    let plane = vec![128u8; 240 * 640 - 1];
    assert!(validate_plane(&plane, 640, 639, 240).is_ok());
    assert!(validate_plane(&plane[..plane.len() - 1], 640, 639, 240).is_err());
}

#[test]
fn decodes_qr_payload_from_rgba_frame() {
    let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
    let frame = qr_image(payload);
    assert_eq!(decode_qr(&frame).as_deref(), Some(payload));
}

fn luma_qr_image(payload: &str) -> LumaFrame {
    let frame = qr_image(payload);
    let data = frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| {
            ((77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2])) >> 8)
                as u8
        })
        .collect();
    LumaFrame {
        width: frame.width,
        height: frame.height,
        data,
    }
}

#[test]
fn decodes_qr_payload_from_luma_and_rotated_luma() {
    let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
    let frame = luma_qr_image(payload);
    assert_eq!(decode_qr_luma(&frame).as_deref(), Some(payload));

    for rotation in [90, 180, 270] {
        let rotated = apply_orientation(
            qr_image(payload),
            Orientation {
                rotation_degrees: rotation,
                mirrored: false,
            },
        );
        let data = rotated
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[0])
            .collect();
        let rotated = LumaFrame {
            width: rotated.width,
            height: rotated.height,
            data,
        };
        assert_eq!(
            decode_qr_luma(&rotated).as_deref(),
            Some(payload),
            "failed to decode QR rotated by {rotation} degrees"
        );
    }
}

#[test]
fn downscaled_preview_preserves_aspect_and_alpha() {
    let frame = RgbaFrame {
        width: 4,
        height: 2,
        rgba: vec![
            10, 20, 30, 255, 11, 21, 31, 255, 12, 22, 32, 255, 13, 23, 33, 255, 40, 50, 60, 255,
            41, 51, 61, 255, 42, 52, 62, 255, 43, 53, 63, 255,
        ],
    };
    let preview = frame.downscaled(2);
    assert_eq!((preview.width, preview.height), (2, 1));
    assert_eq!(preview.rgba.len(), 8);
    assert_eq!(preview.rgba[3], 255);
}

#[test]
fn yuv_conversion_handles_white_black_and_neutral_chroma() {
    assert_eq!(yuv_to_rgb(235, 128, 128, false), [255, 255, 255]);
    assert_eq!(yuv_to_rgb(16, 128, 128, false), [0, 0, 0]);
    assert_eq!(yuv_to_rgb(235, 128, 128, true), [235, 235, 235]);
    let red = yuv_to_rgb(81, 90, 240, false);
    assert!(red[0] > 200 && red[1] < 60 && red[2] < 60);
}

#[test]
fn orientation_rotation_swaps_dimensions_and_moves_pixels() {
    let frame = RgbaFrame {
        width: 2,
        height: 1,
        rgba: vec![1, 0, 0, 255, 2, 0, 0, 255],
    };
    let rotated = apply_orientation(
        frame,
        Orientation {
            rotation_degrees: 90,
            mirrored: false,
        },
    );
    assert_eq!((rotated.width, rotated.height), (1, 2));
    assert_eq!(&rotated.rgba[0..4], &[1, 0, 0, 255]);
    assert_eq!(&rotated.rgba[4..8], &[2, 0, 0, 255]);
}

#[test]
fn decodes_downscaled_luma_qr_payload() {
    let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
    let frame = luma_qr_image(payload);
    let scaled = resized_luma(&frame, 160);
    assert!(scaled.width.max(scaled.height) <= 160);
    assert_eq!(decode_qr_luma(&scaled).as_deref(), Some(payload));
}

#[test]
fn multiscale_decoder_finds_qr_at_scale_sensitive_size() {
    let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
    let qr = qr_image(payload);
    let qr_gray = image::GrayImage::from_fn(qr.width as u32, qr.height as u32, |x, y| {
        let index = (y as usize * qr.width + x as usize) * 4;
        image::Luma([qr.rgba[index]])
    });
    let small = image::imageops::resize(&qr_gray, 150, 150, image::imageops::FilterType::Triangle);
    let (width, height) = (1280usize, 960usize);
    let mut data = vec![140u8; width * height];
    let left = (width - 150) / 2;
    let top = (height - 150) / 2;
    for y in 0..150 {
        for x in 0..150 {
            data[(top + y) * width + left + x] = small.get_pixel(x as u32, y as u32)[0];
        }
    }
    let frame = LumaFrame {
        width,
        height,
        data,
    };
    assert_eq!(decode_qr_luma_multiscale(&frame).as_deref(), Some(payload));
}

#[tokio::test]
async fn synthetic_camera_frame_previews_and_luma_are_smaller() {
    let system = CameraSystem::synthetic();
    let request = CaptureRequest::builder()
        .preferred_resolution(32, 24)
        .build()
        .unwrap();
    let mut capture = system
        .capture(DeviceSelector::Default)
        .request(request)
        .start()
        .await
        .unwrap();
    let frame = capture.next_frame().await.unwrap();
    let luma = luma_from_frame(&frame).unwrap();
    assert_eq!((luma.width, luma.height), (32, 24));
    assert_eq!(luma.data.len(), 32 * 24);
    let preview = preview_rgba_from_frame(&frame, 16, 1.0).unwrap();
    assert_eq!((preview.width, preview.height), (16, 12));
    assert_eq!(preview.rgba.len(), 16 * 12 * 4);
    capture.close().await.unwrap();
}

#[tokio::test]
async fn synthetic_camera_frame_converts_to_rgba() {
    let system = CameraSystem::synthetic();
    let request = CaptureRequest::builder()
        .preferred_resolution(32, 24)
        .build()
        .unwrap();
    let mut capture = system
        .capture(DeviceSelector::Default)
        .request(request)
        .start()
        .await
        .unwrap();
    let frame = capture.next_frame().await.unwrap();
    let rgba = rgba_from_frame(&frame).unwrap();
    assert_eq!((rgba.width, rgba.height), (32, 24));
    assert_eq!(rgba.rgba.len(), 32 * 24 * 4);
    capture.close().await.unwrap();
}
