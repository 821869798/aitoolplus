//! Procedural tray icon artwork for AI ToolPlus.
//!
//! A generated icon avoids external asset loading failures and provides
//! a crisp, mathematically antialiased 32x32 RGBA buffer suitable for
//! Windows high-DPI notification areas.

pub const SIZE: u32 = 32;
/// 2x Retina pixel size for the 18pt macOS menu bar template icon.
pub const TEMPLATE_SIZE: u32 = 36;

static APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/aitoolplus_icon.png");
static MACOS_TRAY_TEMPLATE_PNG: &[u8] = include_bytes!("../../../assets/tray_icon_macos_template.png");

fn decode_png_rgba(png_bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .chunks_exact(3)
            .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|ga| [ga[0], ga[0], ga[0], ga[1]])
            .collect(),
        png::ColorType::Grayscale => data
            .iter()
            .flat_map(|&g| [g, g, g, 255])
            .collect(),
        _ => return None,
    };
    Some((rgba, info.width, info.height))
}

/// Decode the embedded application icon PNG into straight RGBA pixels.
pub fn app_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    decode_png_rgba(APP_ICON_PNG)
}

/// Decode the dedicated monochrome macOS menu bar template PNG into straight RGBA pixels.
#[allow(dead_code)]
pub fn macos_tray_template_rgba() -> Option<(Vec<u8>, u32, u32)> {
    decode_png_rgba(MACOS_TRAY_TEMPLATE_PNG)
}

/// Tile background color: modern AI ToolPlus blue.
const TILE: [f32; 3] = [0.18, 0.45, 0.96];
/// Inner plus symbol: crisp white.
const MARK: [f32; 3] = [1.0, 1.0, 1.0];

/// Render the icon as straight (non-premultiplied) RGBA, row-major.
pub fn rgba() -> Vec<u8> {
    let size = SIZE as f32;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // Outer rounded tile
            let tile = rounded_rect(px, py, size / 2.0, size / 2.0, 14.5, 14.5, 6.5);
            // Inner plus sign: horizontal bar + vertical bar
            let h_bar = rounded_rect(px, py, size / 2.0, size / 2.0, 8.5, 2.8, 1.5);
            let v_bar = rounded_rect(px, py, size / 2.0, size / 2.0, 2.8, 8.5, 1.5);
            let mark = h_bar.max(v_bar);

            let mut rgb = [0.0f32; 3];
            for c in 0..3 {
                rgb[c] = TILE[c] * (1.0 - mark) + MARK[c] * mark;
            }
            let alpha = tile;

            for channel in rgb {
                pixels.push((channel * 255.0).round().clamp(0.0, 255.0) as u8);
            }
            pixels.push((alpha * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    pixels
}

/// Render a monochrome alpha-only macOS menu bar template icon (`36x36` @2x Retina)
/// with the rounded tile solid black and the inner `+` mark punched out.
#[allow(dead_code)]
pub fn macos_template_rgba() -> Vec<u8> {
    let size = TEMPLATE_SIZE as f32;
    let center = size / 2.0;
    let mut pixels = Vec::with_capacity((TEMPLATE_SIZE * TEMPLATE_SIZE * 4) as usize);

    for y in 0..TEMPLATE_SIZE {
        for x in 0..TEMPLATE_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let tile = rounded_rect(px, py, center, center, 15.0, 15.0, 7.2);
            let h_bar = rounded_rect(px, py, center, center, 8.6, 2.6, 1.5);
            let v_bar = rounded_rect(px, py, center, center, 2.6, 8.6, 1.5);
            let mark = h_bar.max(v_bar);
            let alpha = tile * (1.0 - mark);

            pixels.push(0);
            pixels.push(0);
            pixels.push(0);
            pixels.push((alpha * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    pixels
}

fn rounded_rect(px: f32, py: f32, cx: f32, cy: f32, half_w: f32, half_h: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - (half_w - r);
    let dy = (py - cy).abs() - (half_h - r);
    let outside = dx.max(0.0).hypot(dy.max(0.0));
    let inside = dx.max(dy).min(0.0);
    let distance = outside + inside - r;
    (0.5 - distance).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(data: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * SIZE + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    }

    #[test]
    fn the_buffer_is_exactly_four_bytes_per_pixel() {
        assert_eq!(rgba().len(), (SIZE * SIZE * 4) as usize);
    }

    #[test]
    fn the_corners_are_transparent_and_the_middle_is_not() {
        let data = rgba();
        assert_eq!(pixel(&data, 0, 0)[3], 0, "top-left corner is rounded off");
        assert_eq!(pixel(&data, SIZE - 1, SIZE - 1)[3], 0);
        assert_eq!(pixel(&data, SIZE / 2, SIZE / 2)[3], 255);
    }

    #[test]
    fn the_plus_mark_is_centered() {
        let data = rgba();
        let centre = pixel(&data, SIZE / 2, SIZE / 2);
        assert_eq!(centre, [255, 255, 255, 255], "center of the plus mark is white");
    }

    #[test]
    fn the_edge_is_antialiased() {
        let data = rgba();
        let partial = (0..SIZE)
            .flat_map(|y| (0..SIZE).map(move |x| (x, y)))
            .filter(|&(x, y)| matches!(pixel(&data, x, y)[3], 1..=254))
            .count();
        assert!(partial > 8, "expected soft edges, found {partial} pixels");
    }

    #[test]
    fn app_icon_decodes_as_rgba() {
        let (rgba, width, height) = app_icon_rgba().expect("embedded app icon png should decode");
        assert_eq!(width, 256);
        assert_eq!(height, 256);
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        let center = (((height / 2) * width + (width / 2)) * 4) as usize;
        assert_eq!(rgba[center + 3], 255);
    }

    #[test]
    fn macos_template_icon_is_monochrome_with_plus_cutout() {
        let data = macos_template_rgba();
        assert_eq!(data.len(), (TEMPLATE_SIZE * TEMPLATE_SIZE * 4) as usize);

        for chunk in data.chunks_exact(4) {
            assert_eq!(chunk[0], 0);
            assert_eq!(chunk[1], 0);
            assert_eq!(chunk[2], 0);
        }

        let alpha_at = |x: u32, y: u32| -> u8 {
            data[((y * TEMPLATE_SIZE + x) * 4 + 3) as usize]
        };

        assert_eq!(alpha_at(0, 0), 0);
        assert_eq!(alpha_at(TEMPLATE_SIZE - 1, TEMPLATE_SIZE - 1), 0);
        assert_eq!(alpha_at(TEMPLATE_SIZE / 2, TEMPLATE_SIZE / 2), 0);
        assert_eq!(alpha_at(8, 8), 255);

        let partial = (0..TEMPLATE_SIZE)
            .flat_map(|y| (0..TEMPLATE_SIZE).map(move |x| (x, y)))
            .filter(|&(x, y)| matches!(alpha_at(x, y), 1..=254))
            .count();
        assert!(partial > 8, "expected antialiased edges, found {partial} pixels");
    }

    #[test]
    fn macos_tray_template_png_decodes_as_monochrome_36x36() {
        let (rgba, width, height) =
            macos_tray_template_rgba().expect("embedded macOS tray template PNG should decode");
        assert_eq!(width, TEMPLATE_SIZE);
        assert_eq!(height, TEMPLATE_SIZE);
        assert_eq!(rgba.len(), (TEMPLATE_SIZE * TEMPLATE_SIZE * 4) as usize);

        let mut solid_count = 0usize;
        let mut aa_count = 0usize;
        for chunk in rgba.chunks_exact(4) {
            let a = chunk[3];
            if a > 0 {
                assert_eq!(chunk[0], 0);
                assert_eq!(chunk[1], 0);
                assert_eq!(chunk[2], 0);
            }
            if a == 255 {
                solid_count += 1;
            } else if a > 0 {
                aa_count += 1;
            }
        }

        let alpha_at = |x: u32, y: u32| -> u8 {
            rgba[((y * width + x) * 4 + 3) as usize]
        };
        assert_eq!(alpha_at(0, 0), 0);
        assert_eq!(alpha_at(width - 1, height - 1), 0);
        assert!(solid_count > 50, "expected solid foreground pixels, found {solid_count}");
        assert!(aa_count > 50, "expected antialiased edge pixels, found {aa_count}");
    }
}
