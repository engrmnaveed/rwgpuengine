//! Pictures in and out: PNG and JPEG read to RGBA, RGBA written as PNG.
use std::io::Cursor;

pub fn decode(data: &[u8]) -> Result<(u32, u32, Vec<u8>, &'static str), String> {
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        let mut d = png::Decoder::new(Cursor::new(data));
        d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut r = d.read_info().map_err(|e| e.to_string())?;
        let mut buf = vec![0; r.output_buffer_size().ok_or("the PNG is too large")?];
        let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let px = &buf[..info.buffer_size()];
        let rgba = match info.color_type {
            png::ColorType::Rgba => px.to_vec(),
            png::ColorType::Rgb => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Grayscale => px.iter().flat_map(|&p| [p, p, p, 255]).collect(),
            other => return Err(format!("PNG color type {other:?} is not read")),
        };
        Ok((info.width, info.height, rgba, "PNG"))
    } else if data.starts_with(&[0xff, 0xd8]) {
        let opts = zune_core::options::DecoderOptions::default().jpeg_set_out_colorspace(zune_core::colorspace::ColorSpace::RGBA);
        let mut d = zune_jpeg::JpegDecoder::new_with_options(zune_core::bytestream::ZCursor::new(data), opts);
        let px = d.decode().map_err(|e| e.to_string())?;
        let info = d.info().ok_or("the JPEG has no header")?;
        Ok((info.width as u32, info.height as u32, px, "JPEG"))
    } else if data.is_empty() {
        Err("no data".into())
    } else {
        Err("neither PNG nor JPEG (KTX2 and WebP are not read)".into())
    }
}

/// Any picture to a square of `size`: each new pixel is the mean of the old ones it covers.
pub fn resize(rgba: &[u8], w: usize, h: usize, size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        let (y0, y1) = (y * h / size, ((y + 1) * h / size).max(y * h / size + 1).min(h));
        for x in 0..size {
            let (x0, x1) = (x * w / size, ((x + 1) * w / size).max(x * w / size + 1).min(w));
            let mut sum = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    for c in 0..4 {
                        sum[c] += rgba[(yy * w + xx) * 4 + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

/// Any picture to `nw` x `nh`, each new pixel the mean of the old ones it covers.
pub fn resize_to(rgba: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1).min(h));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1).min(w));
            let mut sum = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    for c in 0..4 {
                        sum[c] += rgba[(yy * w + xx) * 4 + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

pub fn write_png(path: &str, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("cannot write {path}: {e}"))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    // Without alpha: the pictures are opaque and a third smaller this way.
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&rgb).map_err(|e| e.to_string())
}
