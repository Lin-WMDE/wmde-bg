// SPDX-License-Identifier: MPL-2.0

use crate::{CosmicBg, CosmicBgLayer};
use image::DynamicImage;
use sctk::reexports::client::QueueHandle;
use sctk::reexports::client::protocol::wl_shm;
use sctk::shm::slot::{Buffer, CreateBufferError, SlotPool};

pub fn canvas(
    pool: &mut SlotPool,
    image: &DynamicImage,
    width: i32,
    height: i32,
    stride: i32,
) -> Result<Buffer, CreateBufferError> {
    // TODO: Check if we need 8-bit or 10-bit
    let hdr_layer = false;

    let (buffer, canvas) = pool.create_buffer(
        width,
        height,
        stride,
        if hdr_layer {
            wl_shm::Format::Xrgb2101010
        } else {
            wl_shm::Format::Xrgb8888
        },
    )?;

    // Draw to the window:
    {
        if hdr_layer {
            xrgb21010_canvas(canvas, image);
        } else {
            xrgb888_canvas(canvas, stride as usize, image);
        }
    }

    Ok(buffer)
}

pub fn layer_surface(
    layer: &mut CosmicBgLayer,
    queue_handle: &QueueHandle<CosmicBg>,
    buffer: &Buffer,
    buffer_damage: (i32, i32),
) {
    let (width, height) = layer.size.unwrap();

    let wl_surface = layer.surface();

    // Damage the entire window
    wl_surface.damage_buffer(0, 0, buffer_damage.0, buffer_damage.1);

    // Request our next frame
    wl_surface.frame(queue_handle, wl_surface.clone());

    // Attach and commit to present.
    if let Err(why) = buffer.attach_to(wl_surface) {
        tracing::error!(?why, "buffer attachment failed");
    }

    layer.viewport.set_destination(width as i32, height as i32);

    wl_surface.commit();
}

/// Draws the image on a 10-bit canvas.
pub fn xrgb21010_canvas(canvas: &mut [u8], image: &DynamicImage) {
    for (pos, pixel) in image.to_rgb16().pixels().enumerate() {
        let indice = pos * 4;

        let [r, g, b] = pixel.0;

        // The top 10 of 16 bits.
        let r = (u32::from(r) >> 6) << 20;
        let g = (u32::from(g) >> 6) << 10;
        let b = u32::from(b) >> 6;

        canvas[indice..indice + 4].copy_from_slice(&(r | g | b).to_le_bytes());
    }
}

/// Draws the image on an 8-bit canvas of `stride` bytes a row, a row at a time. An image
/// that is not 8-bit RGB is converted first.
pub fn xrgb888_canvas(canvas: &mut [u8], stride: usize, image: &DynamicImage) {
    let converted;
    let rgb = if let Some(rgb) = image.as_rgb8() {
        rgb
    } else {
        converted = image.to_rgb8();
        &converted
    };

    let row_len = rgb.width() as usize * 3;
    if row_len == 0 || stride == 0 {
        return;
    }

    for (dst_row, src_row) in canvas
        .chunks_exact_mut(stride)
        .zip(rgb.as_raw().chunks_exact(row_len))
    {
        // XRGB8888 is little-endian: blue, green, red, unused.
        let (dst_pixels, _) = dst_row.as_chunks_mut::<4>();
        let (src_pixels, _) = src_row.as_chunks::<3>();
        for (dst, &[r, g, b]) in dst_pixels.iter_mut().zip(src_pixels) {
            *dst = [b, g, r, 0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{xrgb888_canvas, xrgb21010_canvas};
    use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};

    #[test]
    fn rgb8_rows_land_as_xrgb8888() {
        let mut image = RgbImage::new(2, 2);
        image.put_pixel(0, 0, Rgb([1, 2, 3]));
        image.put_pixel(1, 0, Rgb([4, 5, 6]));
        image.put_pixel(0, 1, Rgb([7, 8, 9]));
        image.put_pixel(1, 1, Rgb([10, 11, 12]));

        let mut canvas = vec![0xAA; 16];
        xrgb888_canvas(&mut canvas, 8, &DynamicImage::ImageRgb8(image));

        assert_eq!(
            canvas,
            [3, 2, 1, 0, 6, 5, 4, 0, 9, 8, 7, 0, 12, 11, 10, 0],
            "each pixel is blue, green, red, 0"
        );
    }

    #[test]
    fn other_formats_are_converted() {
        let image = RgbaImage::from_pixel(1, 1, Rgba([10, 20, 30, 40]));

        let mut canvas = vec![0; 4];
        xrgb888_canvas(&mut canvas, 4, &DynamicImage::ImageRgba8(image));

        assert_eq!(canvas, [30, 20, 10, 0]);
    }

    #[test]
    fn ten_bit_white_stays_white() {
        let image = RgbImage::from_pixel(1, 1, Rgb([255, 255, 255]));

        let mut canvas = vec![0; 4];
        xrgb21010_canvas(&mut canvas, &DynamicImage::ImageRgb8(image));

        assert_eq!(u32::from_le_bytes(canvas.try_into().unwrap()), 0x3FFF_FFFF);
    }
}
