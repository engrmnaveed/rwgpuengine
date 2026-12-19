//! PNG encoding/decoding (rented: the `png` crate) and image comparison.

use std::io::Cursor;

/// An RGBA8 image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    encode_reference(width, height, rgba, None)
}

const ORIGINAL: &str = "rwgpu original";

/// Compact references still pin the hash and dimensions of the original frame.
pub fn encode_reference(width: u32, height: u32, rgba: &[u8], original: Option<&str>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        if let Some(text) = original {
            enc.add_text_chunk(ORIGINAL.to_owned(), text.to_owned()).map_err(|e| e.to_string())?;
        }
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Decode any 8-bit-or-less PNG into RGBA8.
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    decode_reference(bytes).map(|(image, _)| image)
}

pub fn decode_reference(bytes: &[u8]) -> Result<(Image, Option<String>), String> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("image too large")?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => {
            buf.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        png::ColorType::Indexed => return Err("indexed PNG was not expanded".into()),
    };
    let original =
        reader.info().uncompressed_latin1_text.iter().find(|t| t.keyword == ORIGINAL).map(|t| t.text.clone());
    Ok((Image { width: w, height: h, rgba }, original))
}

impl Image {
    /// Box-filter a CPU reference preview, including partial edge blocks.
    pub fn preview(&self, factor: u32) -> Image {
        let scale = factor.clamp(1, 4);
        let width = self.width.div_ceil(scale);
        let height = self.height.div_ceil(scale);
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                let mut sums = [0u32; 4];
                let mut n = 0;
                for row in y * scale..((y + 1) * scale).min(self.height) {
                    for col in x * scale..((x + 1) * scale).min(self.width) {
                        let offset = (row as usize * self.width as usize + col as usize) * 4;
                        for (sum, channel) in sums.iter_mut().zip(&self.rgba[offset..offset + 4]) {
                            *sum += u32::from(*channel);
                        }
                        n += 1;
                    }
                }
                rgba.extend(sums.map(|s| ((s + n / 2) / n) as u8));
            }
        }
        Image { width, height, rgba }
    }
}

/// Result of comparing an image with a reference.
#[derive(Clone, Debug)]
pub struct Diff {
    pub same_size: bool,
    pub diff_pixels: u64,
    pub total_pixels: u64,
    /// Largest per-channel difference.
    pub max_delta: u8,
    /// Visualization: differing pixels red, the rest a dim copy of `actual`.
    pub image: Option<Image>,
}

pub fn diff(actual: &Image, reference: &Image) -> Diff {
    if actual.width != reference.width || actual.height != reference.height {
        return Diff {
            same_size: false,
            diff_pixels: actual.width as u64 * actual.height as u64,
            total_pixels: actual.width as u64 * actual.height as u64,
            max_delta: 255,
            image: None,
        };
    }
    let mut diff_pixels = 0;
    let mut max_delta = 0u8;
    let mut vis = Vec::with_capacity(actual.rgba.len());
    for (a, r) in actual.rgba.as_chunks::<4>().0.iter().zip(reference.rgba.as_chunks::<4>().0.iter()) {
        let d = a.iter().zip(r).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
        if d > 0 {
            diff_pixels += 1;
            max_delta = max_delta.max(d);
            vis.extend_from_slice(&[255, 0, 0, 255]);
        } else {
            let g = ((a[0] as u32 * 3 + a[1] as u32 * 6 + a[2] as u32) / 10 / 3) as u8;
            vis.extend_from_slice(&[g, g, g, 255]);
        }
    }
    Diff {
        same_size: true,
        diff_pixels,
        total_pixels: actual.width as u64 * actual.height as u64,
        max_delta,
        image: Some(Image { width: actual.width, height: actual.height, rgba: vis }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_reference_keeps_odd_edges_and_the_full_frame_identity() {
        let image = Image { width: 3, height: 1, rgba: vec![1, 2, 3, 255, 3, 6, 9, 255, 7, 8, 9, 255] };
        let preview = image.preview(2);
        assert_eq!(preview.rgba, [2, 4, 6, 255, 7, 8, 9, 255]);
        let bytes = encode_reference(2, 1, &preview.rgba, Some("3x1 abc")).unwrap();
        let (back, original) = decode_reference(&bytes).unwrap();
        assert_eq!(back, preview);
        assert_eq!(original.as_deref(), Some("3x1 abc"));
    }

    #[test]
    fn png_round_trip_and_diff() {
        let img = Image { width: 2, height: 1, rgba: vec![1, 2, 3, 255, 9, 8, 7, 255] };
        let bytes = encode_png(img.width, img.height, &img.rgba).unwrap();
        let back = decode_png(&bytes).unwrap();
        assert_eq!(back, img);
        let mut other = img.clone();
        other.rgba[4] = 19;
        let d = diff(&other, &img);
        assert_eq!((d.diff_pixels, d.max_delta), (1, 10));
    }
}
