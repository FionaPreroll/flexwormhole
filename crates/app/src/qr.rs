// SPDX-License-Identifier: GPL-3.0-only
//! QR codes: drawing one for a code, finding one in a camera image.

use qrcode::{Color, QrCode};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use crate::platform::Frame;

/// The QR code as an image with one pixel per module and the usual quiet
/// zone; the UI scales it up without smoothing.
pub fn qr_image(text: &str) -> Option<Image> {
    let code = QrCode::new(text.as_bytes()).ok()?;
    let modules = code.width();
    let colors = code.to_colors();
    let quiet = 4;
    let size = modules + 2 * quiet;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(size as u32, size as u32);
    let white = Rgb8Pixel::new(255, 255, 255);
    let black = Rgb8Pixel::new(0, 0, 0);
    let pixels = buffer.make_mut_slice();
    pixels.fill(white);
    for (i, color) in colors.iter().enumerate() {
        if *color == Color::Dark {
            let (x, y) = (i % modules + quiet, i / modules + quiet);
            pixels[y * size + x] = black;
        }
    }
    Some(Image::from_rgb8(buffer))
}

/// Looks for a QR code in a camera image and returns its text.
pub fn decode(frame: &Frame) -> Option<String> {
    let (w, h) = (frame.width, frame.height);
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| frame.luma[y * w + x]);
    image
        .detect_grids()
        .into_iter()
        .find_map(|grid| grid.decode().ok().map(|(_, text)| text))
}

/// The camera image for the viewfinder: upright and at most `max` pixels
/// wide or high.
pub fn preview(frame: &Frame, max: usize) -> SharedPixelBuffer<Rgb8Pixel> {
    let step = frame.width.max(frame.height).div_ceil(max).max(1);
    let (sw, sh) = (frame.width / step, frame.height / step);
    let turned = frame.rotation % 180 == 90;
    let (ow, oh) = if turned { (sh, sw) } else { (sw, sh) };
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(ow as u32, oh as u32);
    let out = buffer.make_mut_slice();
    for oy in 0..oh {
        for ox in 0..ow {
            // Map the output pixel back to the sensor image.
            let (sx, sy) = match frame.rotation % 360 {
                90 => (oy, sh - 1 - ox),
                180 => (sw - 1 - ox, sh - 1 - oy),
                270 => (sw - 1 - oy, ox),
                _ => (ox, oy),
            };
            let v = frame.luma[(sy * step) * frame.width + sx * step];
            out[oy * ow + ox] = Rgb8Pixel::new(v, v, v);
        }
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws a QR code into a gray "camera" image, scaled up, and finds it.
    #[test]
    fn decodes_what_it_draws() {
        let text = "wormhole-transfer:7-guitarist-revenge";
        let code = QrCode::new(text.as_bytes()).unwrap();
        let modules = code.width();
        let colors = code.to_colors();
        let (scale, margin) = (6, 40);
        let size = modules * scale + 2 * margin;
        let (w, h) = (size + 100, size);
        let mut luma = vec![200u8; w * h];
        for y in 0..modules * scale {
            for x in 0..modules * scale {
                if colors[(y / scale) * modules + x / scale] == Color::Dark {
                    luma[(y + margin) * w + x + margin + 50] = 20;
                }
            }
        }
        let frame = Frame {
            width: w,
            height: h,
            rotation: 90,
            luma,
        };
        assert_eq!(decode(&frame).as_deref(), Some(text));
        let p = preview(&frame, 100);
        assert!(p.width() <= 100 && p.height() <= 100);
        assert!(p.height() > p.width(), "turned by 90 degrees");
        assert!(qr_image(text).is_some());
    }
}
