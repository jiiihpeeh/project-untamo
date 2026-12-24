use camera::{ColorRange, Frame, PixelFormat};

use super::convert::{
    RgbaFrame, apply_frame_orientation, source_row, validate_plane, write_rgb, yuv_to_rgb,
};
use super::{MAX_CAMERA_ZOOM, MIN_CAMERA_ZOOM};

struct PlaneSlice<'a> {
    data: &'a [u8],
    row_stride: usize,
    pixel_stride: usize,
}

enum PreviewSource<'a> {
    Rgb {
        plane: PlaneSlice<'a>,
        height: usize,
        format: PixelFormat,
        bottom_up: bool,
    },
    Gray {
        plane: PlaneSlice<'a>,
        height: usize,
        bottom_up: bool,
    },
    Yuyv {
        plane: PlaneSlice<'a>,
        height: usize,
        yuyv: bool,
        bottom_up: bool,
    },
    Nv12 {
        y: PlaneSlice<'a>,
        uv: PlaneSlice<'a>,
        height: usize,
        nv12: bool,
        bottom_up: bool,
    },
    Yuv420p {
        y: PlaneSlice<'a>,
        u: PlaneSlice<'a>,
        v: PlaneSlice<'a>,
        height: usize,
        bottom_up: bool,
    },
    Mjpeg {
        image: image::RgbImage,
        bottom_up: bool,
    },
}

impl<'a> PreviewSource<'a> {
    fn new(frame: &'a Frame) -> Result<Self, String> {
        let layout = frame.layout();
        let width = layout.width as usize;
        let height = layout.height as usize;
        let plane = |index: usize, name: &str| {
            frame
                .plane(index)
                .ok_or_else(|| format!("Camera frame is missing {name}"))
        };
        let plane_layout = |index: usize| {
            layout
                .planes
                .get(index)
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())
        };
        match layout.format {
            PixelFormat::Rgb8
            | PixelFormat::Bgr8
            | PixelFormat::Rgba8
            | PixelFormat::Bgra8
            | PixelFormat::Argb8 => {
                let data = plane(0, "pixel data")?;
                let meta = plane_layout(0)?;
                let channels = match layout.format {
                    PixelFormat::Rgb8 | PixelFormat::Bgr8 => 3,
                    _ => 4,
                };
                let step = meta.pixel_stride.max(channels);
                let row_bytes = (width.saturating_sub(1)) * step + channels;
                let stride = meta.row_stride.max(row_bytes);
                validate_plane(data, stride, row_bytes, height)?;
                Ok(Self::Rgb {
                    plane: PlaneSlice {
                        data,
                        row_stride: stride,
                        pixel_stride: step,
                    },
                    height,
                    format: layout.format,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Gray8 => {
                let data = plane(0, "grayscale data")?;
                let meta = plane_layout(0)?;
                let step = meta.pixel_stride.max(1);
                let row_bytes = (width.saturating_sub(1)) * step + 1;
                let stride = meta.row_stride.max(row_bytes);
                validate_plane(data, stride, row_bytes, height)?;
                Ok(Self::Gray {
                    plane: PlaneSlice {
                        data,
                        row_stride: stride,
                        pixel_stride: step,
                    },
                    height,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Yuyv | PixelFormat::Uyvy => {
                let data = plane(0, "YUV data")?;
                let meta = plane_layout(0)?;
                let row_bytes = width.div_ceil(2) * 4;
                let stride = meta.row_stride.max(row_bytes);
                validate_plane(data, stride, row_bytes, height)?;
                Ok(Self::Yuyv {
                    plane: PlaneSlice {
                        data,
                        row_stride: stride,
                        pixel_stride: 1,
                    },
                    height,
                    yuyv: layout.format == PixelFormat::Yuyv,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Nv12 | PixelFormat::Nv21 => {
                let y_data = plane(0, "luma data")?;
                let y_meta = plane_layout(0)?;
                let y_stride = y_meta.row_stride.max(width);
                validate_plane(y_data, y_stride, width, height)?;
                let uv_data = plane(1, "chroma data")?;
                let uv_meta = plane_layout(1)?;
                let uv_width = width.div_ceil(2) * 2;
                let uv_height = height.div_ceil(2);
                let uv_stride = uv_meta.row_stride.max(uv_width);
                validate_plane(uv_data, uv_stride, uv_width, uv_height)?;
                Ok(Self::Nv12 {
                    y: PlaneSlice {
                        data: y_data,
                        row_stride: y_stride,
                        pixel_stride: y_meta.pixel_stride.max(1),
                    },
                    uv: PlaneSlice {
                        data: uv_data,
                        row_stride: uv_stride,
                        pixel_stride: 2,
                    },
                    height,
                    nv12: layout.format == PixelFormat::Nv12,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Yuv420p => {
                let y_data = plane(0, "luma data")?;
                let y_meta = plane_layout(0)?;
                let y_stride = y_meta.row_stride.max(width);
                validate_plane(y_data, y_stride, width, height)?;
                let u_data = plane(1, "U data")?;
                let u_meta = plane_layout(1)?;
                let v_data = plane(2, "V data")?;
                let v_meta = plane_layout(2)?;
                let chroma_width = width.div_ceil(2);
                let chroma_height = height.div_ceil(2);
                let u_step = u_meta.pixel_stride.max(1);
                let v_step = v_meta.pixel_stride.max(1);
                let u_row_bytes = (chroma_width.saturating_sub(1)) * u_step + 1;
                let v_row_bytes = (chroma_width.saturating_sub(1)) * v_step + 1;
                let u_stride = u_meta.row_stride.max(u_row_bytes);
                let v_stride = v_meta.row_stride.max(v_row_bytes);
                validate_plane(u_data, u_stride, u_row_bytes, chroma_height)?;
                validate_plane(v_data, v_stride, v_row_bytes, chroma_height)?;
                Ok(Self::Yuv420p {
                    y: PlaneSlice {
                        data: y_data,
                        row_stride: y_stride,
                        pixel_stride: y_meta.pixel_stride.max(1),
                    },
                    u: PlaneSlice {
                        data: u_data,
                        row_stride: u_stride,
                        pixel_stride: u_step,
                    },
                    v: PlaneSlice {
                        data: v_data,
                        row_stride: v_stride,
                        pixel_stride: v_step,
                    },
                    height,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Mjpeg => {
                let decoded =
                    image::load_from_memory_with_format(frame.bytes(), image::ImageFormat::Jpeg)
                        .map_err(|err| format!("Could not decode camera JPEG frame: {err}"))?
                        .to_rgb8();
                if decoded.width() == 0 || decoded.height() == 0 {
                    return Err("Camera returned an empty JPEG frame".to_owned());
                }
                Ok(Self::Mjpeg {
                    image: decoded,
                    bottom_up: layout.bottom_up,
                })
            }
            _ => Err(format!(
                "Camera format {:?} is not supported for QR scanning",
                layout.format
            )),
        }
    }

    fn sample(&self, sx: usize, sy: usize, full_range: bool) -> [u8; 3] {
        match self {
            Self::Rgb {
                plane,
                height,
                format,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let row = &plane.data[source_y * plane.row_stride..];
                let start = sx * plane.pixel_stride;
                match format {
                    PixelFormat::Rgb8 => [row[start], row[start + 1], row[start + 2]],
                    PixelFormat::Bgr8 => [row[start + 2], row[start + 1], row[start]],
                    PixelFormat::Rgba8 => [row[start], row[start + 1], row[start + 2]],
                    PixelFormat::Bgra8 => [row[start + 2], row[start + 1], row[start]],
                    PixelFormat::Argb8 => [row[start + 1], row[start + 2], row[start + 3]],
                    _ => unreachable!(),
                }
            }
            Self::Gray {
                plane,
                height,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let value = plane.data[source_y * plane.row_stride + sx * plane.pixel_stride];
                [value, value, value]
            }
            Self::Yuyv {
                plane,
                height,
                yuyv,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let row = &plane.data[source_y * plane.row_stride..];
                let pair = sx / 2;
                let base = pair * 4;
                let (y0, u, y1, v) = if *yuyv {
                    (row[base], row[base + 1], row[base + 2], row[base + 3])
                } else {
                    (row[base + 1], row[base], row[base + 3], row[base + 2])
                };
                let luma = if sx.is_multiple_of(2) { y0 } else { y1 };
                yuv_to_rgb(luma, u, v, full_range)
            }
            Self::Nv12 {
                y,
                uv,
                height,
                nv12,
                bottom_up,
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let luma = y.data[source_y * y.row_stride + sx * y.pixel_stride];
                let uv_height = height.div_ceil(2);
                let chroma_y = if *bottom_up {
                    uv_height - 1 - (sy / 2)
                } else {
                    sy / 2
                };
                let uv_x = (sx / 2) * 2;
                let row = &uv.data[chroma_y * uv.row_stride..];
                let first = row[uv_x];
                let second = row[uv_x + 1];
                let (u, v) = if *nv12 {
                    (first, second)
                } else {
                    (second, first)
                };
                yuv_to_rgb(luma, u, v, full_range)
            }
            Self::Yuv420p {
                y,
                u,
                v,
                height,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let luma = y.data[source_y * y.row_stride + sx * y.pixel_stride];
                let chroma_height = height.div_ceil(2);
                let chroma_y = if *bottom_up {
                    chroma_height - 1 - (sy / 2)
                } else {
                    sy / 2
                };
                let chroma_x = sx / 2;
                let u_value = u.data[chroma_y * u.row_stride + chroma_x * u.pixel_stride];
                let v_value = v.data[chroma_y * v.row_stride + chroma_x * v.pixel_stride];
                yuv_to_rgb(luma, u_value, v_value, full_range)
            }
            Self::Mjpeg { image, bottom_up } => {
                let height = image.height() as usize;
                let source_y = source_row(sy, height, *bottom_up).min(height - 1);
                let source_x = sx.min(image.width() as usize - 1);
                let pixel = image.get_pixel(source_x as u32, source_y as u32);
                [pixel[0], pixel[1], pixel[2]]
            }
        }
    }
}

pub(crate) fn preview_rgba_from_frame(
    frame: &Frame,
    max_width: usize,
    zoom: f32,
) -> Result<RgbaFrame, String> {
    let layout = frame.layout();
    let source_width = layout.width as usize;
    let source_height = layout.height as usize;
    if source_width == 0 || source_height == 0 {
        return Err("Camera returned an empty frame".to_owned());
    }
    let source = PreviewSource::new(frame)?;
    let full_range = layout.color.range == ColorRange::Full;
    let (width, height) = if source_width <= max_width {
        (source_width, source_height)
    } else {
        let width = max_width.max(1);
        (width, ((source_height * width) / source_width).max(1))
    };
    let zoom = zoom.clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM);
    let crop_width = ((source_width as f32) / zoom).round().max(1.0) as usize;
    let crop_height = ((source_height as f32) / zoom).round().max(1.0) as usize;
    let crop_left = (source_width - crop_width) / 2;
    let crop_top = (source_height - crop_height) / 2;
    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        let sy = crop_top + ((y * crop_height) / height).min(crop_height - 1);
        for x in 0..width {
            let sx = crop_left + ((x * crop_width) / width).min(crop_width - 1);
            write_rgb(&mut rgba, width, x, y, source.sample(sx, sy, full_range));
        }
    }
    let preview = RgbaFrame {
        width,
        height,
        rgba,
    };
    Ok(apply_frame_orientation(preview, layout.orientation))
}
