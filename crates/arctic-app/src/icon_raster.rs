// Dependency-free app icon rasterizer. Shared by the app (window icon) and
// `build.rs` (the .exe icon) via `include!`, so it must not use crates.
//
/// Supersampling grid per axis (SS × SS samples per pixel).
const SS: u32 = 4;

/// RGBA (unpremultiplied) icon, `size`×`size`.
// Owner-approved Morrow SVG geometry (96-unit viewBox).
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    const MARK: &[(f32, f32)] = &[
        (8.0, 88.0),
        (8.0, 32.0),
        (28.0, 32.0),
        (28.0, 46.0),
        (38.0, 46.0),
        (38.0, 60.0),
        (58.0, 60.0),
        (58.0, 46.0),
        (68.0, 46.0),
        (68.0, 32.0),
        (88.0, 32.0),
        (88.0, 88.0),
        (68.0, 88.0),
        (68.0, 68.0),
        (58.0, 68.0),
        (58.0, 76.0),
        (38.0, 76.0),
        (38.0, 68.0),
        (28.0, 68.0),
        (28.0, 88.0),
    ];
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0u32; 3];
            let mut hits = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = 96.0 * (x as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let v = 96.0 * (y as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    let du = u - u.clamp(20.0, 76.0);
                    let dv = v - v.clamp(20.0, 76.0);
                    if du * du + dv * dv > 400.0 {
                        continue;
                    }
                    let (a, b) = ((u - 9.6) / 0.8, (v - 9.6) / 0.8);
                    let color = if (38.0..58.0).contains(&a) && (18.0..38.0).contains(&b) {
                        [255, 194, 26]
                    } else if point_in_polygon(a, b, MARK) {
                        [237, 241, 247]
                    } else {
                        [43, 69, 212]
                    };
                    for i in 0..3 {
                        sum[i] += color[i];
                    }
                    hits += 1;
                }
            }
            if hits == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                rgba.extend_from_slice(&[
                    (sum[0] / hits) as u8,
                    (sum[1] / hits) as u8,
                    (sum[2] / hits) as u8,
                    (hits * 255 / (SS * SS)) as u8,
                ]);
            }
        }
    }
    rgba
}

/// Even-odd ray casting; works for concave polygons like the M.
fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Windows .ico with the encoded frames at the given sizes.
#[allow(dead_code)]
pub fn ico_bytes(sizes: &[u32], encode: impl FnMut(u32) -> Vec<u8>) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().copied().map(encode).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, image) in sizes.iter().zip(&images) {
        let dim = if size >= 256 { 0 } else { size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(image.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    for image in images {
        out.extend_from_slice(&image);
    }
    out
}

/// BITMAPINFOHEADER + bottom-up BGRA pixels + (empty) AND mask.
#[allow(dead_code)]
pub fn bmp_entry(size: u32) -> Vec<u8> {
    let rgba = app_icon_rgba(size);
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(size as i32 * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    out.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
    out
}
