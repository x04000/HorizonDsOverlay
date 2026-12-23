//! PNG y APNG para los avatares estáticos y los marcos de perfil (las decoraciones de avatar
//! de Discord son APNG). El crate `png` entrega cada subfotograma tal cual: aquí se compone
//! sobre el lienzo con su modo de mezcla y de descarte, igual que hace `gif.rs` con los GIF.

use crate::gif::Anim;
use png::{BlendOp, ColorType, DisposeOp, Transformations};

const MAX_FRAMES: usize = 240;
const MAX_SIDE: usize = 1024;

/// GIF o PNG/APNG según la firma del archivo.
pub fn decode_any(bytes: &[u8]) -> Option<Anim> {
    if bytes.starts_with(b"GIF8") {
        crate::gif::decode(bytes)
    } else if bytes.starts_with(b"\x89PNG") {
        decode(bytes)
    } else {
        None
    }
}

pub fn decode(bytes: &[u8]) -> Option<Anim> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(Transformations::EXPAND | Transformations::STRIP_16 | Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = {
        let i = reader.info();
        (i.width as usize, i.height as usize)
    };
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    let animated = reader.info().animation_control.is_some();
    // Sin fcTL antes del IDAT, la imagen por defecto no forma parte de la animación.
    let mut skip_default = animated && reader.info().frame_control.is_none();
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let mut canvas = vec![0u8; w * h * 4];
    let mut out = Anim { w, h, frames: Vec::new(), delays: Vec::new() };

    while out.frames.len() < MAX_FRAMES {
        let info = match reader.next_frame(&mut buf) {
            Ok(i) => i,
            Err(_) => break,
        };
        let sub = to_rgba(&buf, &info)?;
        if skip_default {
            skip_default = false;
            continue;
        }
        let fc = reader.info().frame_control.filter(|_| animated);
        let (fx, fy, fw, fh) = match fc {
            Some(f) => (f.x_offset as usize, f.y_offset as usize, f.width as usize, f.height as usize),
            None => (0, 0, w, h),
        };
        if fx + fw > w || fy + fh > h || sub.len() < fw * fh * 4 {
            return None;
        }
        let blend = fc.map_or(BlendOp::Source, |f| f.blend_op);
        // En el primer fotograma, «volver al anterior» equivale a borrar.
        let dispose = match fc.map_or(DisposeOp::None, |f| f.dispose_op) {
            DisposeOp::Previous if out.frames.is_empty() => DisposeOp::Background,
            d => d,
        };
        let saved = matches!(dispose, DisposeOp::Previous).then(|| canvas.clone());
        for y in 0..fh {
            for x in 0..fw {
                let s = (y * fw + x) * 4;
                let d = ((fy + y) * w + fx + x) * 4;
                match blend {
                    BlendOp::Source => canvas[d..d + 4].copy_from_slice(&sub[s..s + 4]),
                    BlendOp::Over => over(&mut canvas[d..d + 4], &sub[s..s + 4]),
                }
            }
        }
        out.frames.push(canvas.clone());
        out.delays.push(match fc {
            Some(f) => {
                let den = if f.delay_den == 0 { 100 } else { f.delay_den as u32 };
                // Retardos de 0 o casi 0: los navegadores los tratan como ~100 ms.
                let ms = f.delay_num as u32 * 1000 / den;
                if ms <= 10 { 100 } else { ms }
            }
            None => 1000,
        });
        match dispose {
            DisposeOp::Background => {
                for y in 0..fh {
                    let d = ((fy + y) * w + fx) * 4;
                    canvas[d..d + fw * 4].fill(0);
                }
            }
            DisposeOp::Previous => canvas = saved.unwrap_or(canvas),
            DisposeOp::None => {}
        }
        if !animated {
            break;
        }
    }
    (!out.frames.is_empty()).then_some(out)
}

/// Convierte la salida del decodificador (RGBA o gris con alfa, 8 bits) a RGBA.
fn to_rgba(buf: &[u8], info: &png::OutputInfo) -> Option<Vec<u8>> {
    let (w, h) = (info.width as usize, info.height as usize);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let line = buf.get(y * info.line_size..y * info.line_size + info.line_size)?;
        match info.color_type {
            ColorType::Rgba => out.extend_from_slice(&line[..w * 4]),
            ColorType::Rgb => line[..w * 3].chunks(3).for_each(|p| out.extend_from_slice(&[p[0], p[1], p[2], 255])),
            ColorType::GrayscaleAlpha => line[..w * 2].chunks(2).for_each(|p| out.extend_from_slice(&[p[0], p[0], p[0], p[1]])),
            ColorType::Grayscale => line[..w].iter().for_each(|&g| out.extend_from_slice(&[g, g, g, 255])),
            ColorType::Indexed => return None,
        }
    }
    Some(out)
}

/// Mezcla «encima» con alfa sin premultiplicar.
fn over(dst: &mut [u8], src: &[u8]) {
    let sa = src[3] as u32;
    if sa == 255 {
        dst.copy_from_slice(src);
        return;
    }
    if sa == 0 {
        return;
    }
    let da = dst[3] as u32;
    let oa = sa + da * (255 - sa) / 255;
    for c in 0..3 {
        let v = (src[c] as u32 * sa + dst[c] as u32 * da * (255 - sa) / 255) / oa.max(1);
        dst[c] = v.min(255) as u8;
    }
    dst[3] = oa.min(255) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PNG estático de 2x1 hecho con el propio codificador del crate.
    fn tiny_png(animated: bool) -> Vec<u8> {
        let mut v = Vec::new();
        {
            let mut e = png::Encoder::new(&mut v, 2, 1);
            e.set_color(ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            if animated {
                e.set_animated(2, 0).unwrap();
                e.set_frame_delay(1, 10).unwrap();
            }
            let mut w = e.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
            if animated {
                w.write_image_data(&[0, 0, 255, 255, 0, 255, 0, 128]).unwrap();
            }
            w.finish().unwrap();
        }
        v
    }

    #[test]
    fn still() {
        let a = decode_any(&tiny_png(false)).unwrap();
        assert_eq!((a.w, a.h, a.frames.len()), (2, 1, 1));
        assert_eq!(&a.frames[0][..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn animated() {
        let a = decode_any(&tiny_png(true)).unwrap();
        assert_eq!(a.frames.len(), 2);
        assert_eq!(a.delays, vec![100, 100]);
        assert_eq!(&a.frames[1][..4], &[0, 0, 255, 255]);
    }

    /// Con un archivo real: `HZ_TEST_PNG=ruta cargo test apng -- --ignored`.
    #[test]
    #[ignore]
    fn real_file() {
        let path = std::env::var("HZ_TEST_PNG").unwrap();
        let t = std::time::Instant::now();
        let a = decode_any(&std::fs::read(path).unwrap()).unwrap();
        let opaque = a.frames.iter().map(|f| f.chunks(4).filter(|p| p[3] > 0).count()).collect::<Vec<_>>();
        println!("{}x{} frames {} total {} ms, decoded in {:?}, opaque px per frame {:?}", a.w, a.h, a.frames.len(), a.delays.iter().sum::<u32>(), t.elapsed(), &opaque[..opaque.len().min(8)]);
    }

    #[test]
    fn garbage() {
        assert!(decode_any(b"nope").is_none());
    }
}
