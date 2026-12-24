use camera::Orientation;
#[cfg(test)]
use camera::{ColorRange, Frame, PixelFormat};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RgbaFrame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl RgbaFrame {
    #[cfg(test)]
    pub(crate) fn downscaled(&self, max_width: usize) -> Self {
        if self.width <= max_width || self.width == 0 || self.height == 0 {
            return self.clone();
        }
        let width = max_width.max(1);
        let height = ((self.height * width) / self.width).max(1);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let src_y = ((y * self.height) / height).min(self.height - 1);
            for x in 0..width {
                let src_x = ((x * self.width) / width).min(self.width - 1);
                let index = (src_y * self.width + src_x) * 4;
                rgba.extend_from_slice(&self.rgba[index..index + 4]);
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }
}

#[cfg(test)]
pub(crate) fn rgba_from_frame(frame: &Frame) -> Result<RgbaFrame, String> {
    let layout = frame.layout();
    let width = layout.width as usize;
    let height = layout.height as usize;
    if width == 0 || height == 0 {
        return Err("Camera returned an empty frame".to_owned());
    }
    let full_range = layout.color.range == ColorRange::Full;
    let rgba = match layout.format {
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
            let mut out = vec![0u8; width * height * 4];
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
                    let out_start = (y * width + x) * 4;
                    out[out_start] = r;
                    out[out_start + 1] = g;
                    out[out_start + 2] = b;
                    out[out_start + 3] = 255;
                }
            }
            out
        }
        PixelFormat::Gray8 => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing grayscale data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let step = plane_layout.pixel_stride.max(1);
            let row_bytes = (width.saturating_sub(1)) * step + 1;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    let value = row[x * step];
                    let out_start = (y * width + x) * 4;
                    out[out_start] = value;
                    out[out_start + 1] = value;
                    out[out_start + 2] = value;
                    out[out_start + 3] = 255;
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
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for pair in 0..width.div_ceil(2) {
                    let base = pair * 4;
                    let (y0, u, y1, v) = if yuyv {
                        (row[base], row[base + 1], row[base + 2], row[base + 3])
                    } else {
                        (row[base + 1], row[base], row[base + 3], row[base + 2])
                    };
                    let x0 = pair * 2;
                    write_rgb(&mut out, width, x0, y, yuv_to_rgb(y0, u, v, full_range));
                    if x0 + 1 < width {
                        write_rgb(&mut out, width, x0 + 1, y, yuv_to_rgb(y1, u, v, full_range));
                    }
                }
            }
            out
        }
        PixelFormat::Nv12 | PixelFormat::Nv21 => {
            if layout.planes.len() < 2 {
                return Err("Camera returned an unsupported NV12/NV21 layout".to_owned());
            }
            let y_plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing luma data".to_owned())?;
            let uv_plane = frame
                .plane(1)
                .ok_or_else(|| "Camera frame is missing chroma data".to_owned())?;
            let y_layout = &layout.planes[0];
            let uv_layout = &layout.planes[1];
            let y_stride = y_layout.row_stride.max(width);
            validate_plane(y_plane, y_stride, width, height)?;
            let uv_width = width.div_ceil(2) * 2;
            let uv_height = height.div_ceil(2);
            let uv_stride = uv_layout.row_stride.max(uv_width);
            validate_plane(uv_plane, uv_stride, uv_width, uv_height)?;
            let nv12 = layout.format == PixelFormat::Nv12;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let y_row = &y_plane[source_y * y_stride..];
                let chroma_y = if layout.bottom_up {
                    uv_height - 1 - (y / 2)
                } else {
                    y / 2
                };
                let uv_row = &uv_plane[chroma_y * uv_stride..];
                for (x, &luma) in y_row.iter().take(width).enumerate() {
                    let uv_x = (x / 2) * 2;
                    let first = uv_row[uv_x];
                    let second = uv_row[uv_x + 1];
                    let (u, v) = if nv12 {
                        (first, second)
                    } else {
                        (second, first)
                    };
                    write_rgb(&mut out, width, x, y, yuv_to_rgb(luma, u, v, full_range));
                }
            }
            out
        }
        PixelFormat::Yuv420p => {
            if layout.planes.len() < 3 {
                return Err("Camera returned an unsupported YUV420p layout".to_owned());
            }
            let y_plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing luma data".to_owned())?;
            let u_plane = frame
                .plane(1)
                .ok_or_else(|| "Camera frame is missing U data".to_owned())?;
            let v_plane = frame
                .plane(2)
                .ok_or_else(|| "Camera frame is missing V data".to_owned())?;
            let y_layout = &layout.planes[0];
            let u_layout = &layout.planes[1];
            let v_layout = &layout.planes[2];
            let y_stride = y_layout.row_stride.max(width);
            validate_plane(y_plane, y_stride, width, height)?;
            let chroma_width = width.div_ceil(2);
            let chroma_height = height.div_ceil(2);
            let u_step = u_layout.pixel_stride.max(1);
            let v_step = v_layout.pixel_stride.max(1);
            // AImage_getPlaneData lengths end at the last sample byte, which
            // for interleaved pixel_stride=2 U/V planes is one byte shorter
            // than row_stride * height.
            let u_row_bytes = (chroma_width.saturating_sub(1)) * u_step + 1;
            let v_row_bytes = (chroma_width.saturating_sub(1)) * v_step + 1;
            let u_stride = u_layout.row_stride.max(u_row_bytes);
            let v_stride = v_layout.row_stride.max(v_row_bytes);
            validate_plane(u_plane, u_stride, u_row_bytes, chroma_height)?;
            validate_plane(v_plane, v_stride, v_row_bytes, chroma_height)?;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let y_row = &y_plane[source_y * y_stride..];
                let chroma_y = if layout.bottom_up {
                    chroma_height - 1 - (y / 2)
                } else {
                    y / 2
                };
                let u_row = &u_plane[chroma_y * u_stride..];
                let v_row = &v_plane[chroma_y * v_stride..];
                for (x, &luma) in y_row.iter().take(width).enumerate() {
                    let chroma_x = x / 2;
                    let u = u_row[chroma_x * u_step];
                    let v = v_row[chroma_x * v_step];
                    write_rgb(&mut out, width, x, y, yuv_to_rgb(luma, u, v, full_range));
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
            let source = decoded.as_raw();
            let mut out = vec![0u8; decoded_width * decoded_height * 4];
            for y in 0..decoded_height {
                let source_y = source_row(y, decoded_height, layout.bottom_up);
                let row = &source[source_y * decoded_width * 3..];
                for x in 0..decoded_width {
                    let start = x * 3;
                    let out_start = (y * decoded_width + x) * 4;
                    out[out_start] = row[start];
                    out[out_start + 1] = row[start + 1];
                    out[out_start + 2] = row[start + 2];
                    out[out_start + 3] = 255;
                }
            }
            let result = RgbaFrame {
                width: decoded_width,
                height: decoded_height,
                rgba: out,
            };
            return Ok(apply_frame_orientation(result, layout.orientation));
        }
        // H264 is a compressed video stream and cannot be used as a still QR frame.
        _ => {
            return Err(format!(
                "Camera format {:?} is not supported for QR scanning",
                layout.format
            ));
        }
    };

    let result = RgbaFrame {
        width,
        height,
        rgba,
    };
    Ok(apply_frame_orientation(result, layout.orientation))
}

pub(super) fn apply_frame_orientation(frame: RgbaFrame, orientation: Orientation) -> RgbaFrame {
    let explicit = !orientation.rotation_degrees.is_multiple_of(360) || orientation.mirrored;
    let result = if explicit {
        apply_orientation(frame, orientation)
    } else {
        frame
    };
    // camera-rs currently reports rotation 0 for Camera2 frames; Android's
    // back-camera sensor is mounted rotated 90 degrees, so rotate the raw
    // frame clockwise to make the preview upright.
    #[cfg(target_os = "android")]
    let result = if explicit {
        result
    } else {
        apply_orientation(
            result,
            Orientation {
                rotation_degrees: 90,
                mirrored: false,
            },
        )
    };
    result
}

pub(super) fn validate_plane(
    plane: &[u8],
    stride: usize,
    row_bytes: usize,
    height: usize,
) -> Result<(), String> {
    if height == 0 || stride < row_bytes {
        return Err("Camera frame has an invalid stride".to_owned());
    }
    let needed = stride
        .checked_mul(height - 1)
        .and_then(|prefix| prefix.checked_add(row_bytes))
        .ok_or_else(|| "Camera frame dimensions overflowed".to_owned())?;
    if plane.len() < needed {
        return Err("Camera frame plane is truncated".to_owned());
    }
    Ok(())
}

pub(super) fn source_row(row: usize, height: usize, bottom_up: bool) -> usize {
    if bottom_up { height - 1 - row } else { row }
}

pub(super) fn write_rgb(out: &mut [u8], width: usize, x: usize, y: usize, rgb: [u8; 3]) {
    let start = (y * width + x) * 4;
    out[start] = rgb[0];
    out[start + 1] = rgb[1];
    out[start + 2] = rgb[2];
    out[start + 3] = 255;
}

pub(super) fn yuv_to_rgb(y: u8, u: u8, v: u8, full_range: bool) -> [u8; 3] {
    let luma = if full_range {
        y as i32
    } else {
        ((y as i32 - 16) * 255 / 219).clamp(0, 255)
    };
    let d = u as i32 - 128;
    let e = v as i32 - 128;
    let r = (luma + (359 * e) / 256).clamp(0, 255) as u8;
    let g = (luma - (88 * d + 183 * e) / 256).clamp(0, 255) as u8;
    let b = (luma + (454 * d) / 256).clamp(0, 255) as u8;
    [r, g, b]
}

pub(super) fn apply_orientation(frame: RgbaFrame, orientation: Orientation) -> RgbaFrame {
    let rotation = orientation.rotation_degrees % 360;
    let (mut width, mut height, mut rgba) = (frame.width, frame.height, frame.rgba);
    if rotation != 0 {
        let (out_width, out_height) = if rotation == 180 {
            (width, height)
        } else {
            (height, width)
        };
        let mut out = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let (dest_x, dest_y) = match rotation {
                    90 => (height - 1 - y, x),
                    180 => (width - 1 - x, height - 1 - y),
                    270 => (y, width - 1 - x),
                    _ => (x, y),
                };
                let src = (y * width + x) * 4;
                let dst = (dest_y * out_width + dest_x) * 4;
                out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
        width = out_width;
        height = out_height;
        rgba = out;
    }
    if orientation.mirrored {
        let stride = width * 4;
        for y in 0..height {
            for x in 0..width / 2 {
                let left = y * stride + x * 4;
                let right = y * stride + (width - 1 - x) * 4;
                let mut temp = [0u8; 4];
                temp.copy_from_slice(&rgba[left..left + 4]);
                rgba.copy_within(right..right + 4, left);
                rgba[right..right + 4].copy_from_slice(&temp);
            }
        }
    }
    RgbaFrame {
        width,
        height,
        rgba,
    }
}
