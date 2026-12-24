use camera::{Frame, PixelFormat};

use super::LumaFrame;
use super::convert::{source_row, validate_plane};

/// Extract grayscale pixels directly from the camera frame planes. This avoids
/// converting a high-resolution frame to RGBA just to run QR detection.
pub(crate) fn luma_from_frame(frame: &Frame) -> Result<LumaFrame, String> {
    let layout = frame.layout();
    let width = layout.width as usize;
    let height = layout.height as usize;
    if width == 0 || height == 0 {
        return Err("Camera returned an empty frame".to_owned());
    }
    let data = match layout.format {
        PixelFormat::Gray8 | PixelFormat::Nv12 | PixelFormat::Nv21 | PixelFormat::Yuv420p => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing luma data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let step = plane_layout.pixel_stride.max(1);
            let row_bytes = (width.saturating_sub(1)) * step + 1;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    out.push(row[x * step]);
                }
            }
            out
        }
        PixelFormat::Yuyv | PixelFormat::Uyvy => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing YUV data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let row_bytes = width.div_ceil(2) * 4;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let yuyv = layout.format == PixelFormat::Yuyv;
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for pair in 0..width.div_ceil(2) {
                    let base = pair * 4;
                    let (y0, y1) = if yuyv {
                        (row[base], row[base + 2])
                    } else {
                        (row[base + 1], row[base + 3])
                    };
                    let x0 = pair * 2;
                    out.push(y0);
                    if x0 + 1 < width {
                        out.push(y1);
                    }
                }
            }
            out
        }
        PixelFormat::Rgb8
        | PixelFormat::Bgr8
        | PixelFormat::Rgba8
        | PixelFormat::Bgra8
        | PixelFormat::Argb8 => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing pixel data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let channels = match layout.format {
                PixelFormat::Rgb8 | PixelFormat::Bgr8 => 3,
                _ => 4,
            };
            let step = plane_layout.pixel_stride.max(channels);
            let row_bytes = (width.saturating_sub(1)) * step + channels;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    let start = x * step;
                    let (r, g, b) = match layout.format {
                        PixelFormat::Rgb8 => (row[start], row[start + 1], row[start + 2]),
                        PixelFormat::Bgr8 => (row[start + 2], row[start + 1], row[start]),
                        PixelFormat::Rgba8 => (row[start], row[start + 1], row[start + 2]),
                        PixelFormat::Bgra8 => (row[start + 2], row[start + 1], row[start]),
                        PixelFormat::Argb8 => (row[start + 1], row[start + 2], row[start + 3]),
                        _ => unreachable!(),
                    };
                    out.push(
                        ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) >> 8) as u8,
                    );
                }
            }
            out
        }
        PixelFormat::Mjpeg => {
            let decoded =
                image::load_from_memory_with_format(frame.bytes(), image::ImageFormat::Jpeg)
                    .map_err(|err| format!("Could not decode camera JPEG frame: {err}"))?
                    .to_rgb8();
            let decoded_width = decoded.width() as usize;
            let decoded_height = decoded.height() as usize;
            if decoded_width == 0 || decoded_height == 0 {
                return Err("Camera returned an empty JPEG frame".to_owned());
            }
            let mut out = Vec::with_capacity(decoded_width * decoded_height);
            for y in 0..decoded_height {
                let source_y = source_row(y, decoded_height, layout.bottom_up);
                for x in 0..decoded_width {
                    let pixel = decoded.get_pixel(x as u32, source_y as u32);
                    out.push(
                        ((77 * u32::from(pixel[0])
                            + 150 * u32::from(pixel[1])
                            + 29 * u32::from(pixel[2]))
                            >> 8) as u8,
                    );
                }
            }
            return Ok(LumaFrame {
                width: decoded_width,
                height: decoded_height,
                data: out,
            });
        }
        _ => {
            return Err(format!(
                "Camera format {:?} is not supported for QR scanning",
                layout.format
            ));
        }
    };
    Ok(LumaFrame {
        width,
        height,
        data,
    })
}
