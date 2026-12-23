//! Decodificador GIF mínimo para los avatares e iconos animados (AlwaysAnimate).
//! Compone cada fotograma sobre el lienzo respetando transparencia y modo de descarte,
//! y devuelve los fotogramas ya compuestos en RGBA.

pub struct Anim {
    pub w: usize,
    pub h: usize,
    /// RGBA de cada fotograma compuesto.
    pub frames: Vec<Vec<u8>>,
    /// Duración de cada fotograma en milisegundos.
    pub delays: Vec<u32>,
}

/// Límite de fotogramas: un avatar largo a 128 px ya ocupa varios MB.
const MAX_FRAMES: usize = 240;

struct Cursor<'a> {
    b: &'a [u8],
    i: usize,
}

impl Cursor<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.i)?;
        self.i += 1;
        Some(v)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(self.u8()? as u16 | (self.u8()? as u16) << 8)
    }
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.i..self.i + n)?;
        self.i += n;
        Some(s)
    }
    /// Concatena los sub-bloques hasta el terminador (longitud 0).
    fn blocks(&mut self) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let n = self.u8()? as usize;
            if n == 0 {
                return Some(out);
            }
            out.extend_from_slice(self.take(n)?);
        }
    }
    fn skip_blocks(&mut self) -> Option<()> {
        loop {
            let n = self.u8()? as usize;
            if n == 0 {
                return Some(());
            }
            self.take(n)?;
        }
    }
}

fn palette(c: &mut Cursor, flags: u8) -> Option<Vec<[u8; 3]>> {
    let n = 2usize << (flags & 7);
    let raw = c.take(n * 3)?;
    Some(raw.chunks(3).map(|p| [p[0], p[1], p[2]]).collect())
}

/// Orden de filas de una imagen entrelazada.
fn interlaced_rows(h: usize) -> Vec<usize> {
    let mut rows = Vec::with_capacity(h);
    for (start, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
        rows.extend((start..h).step_by(step));
    }
    rows
}

pub fn decode(data: &[u8]) -> Option<Anim> {
    let mut c = Cursor { b: data, i: 0 };
    let sig = c.take(6)?;
    if &sig[..3] != b"GIF" {
        return None;
    }
    let w = c.u16()? as usize;
    let h = c.u16()? as usize;
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let flags = c.u8()?;
    c.u8()?; // color de fondo (los navegadores lo tratan como transparente)
    c.u8()?; // relación de aspecto
    let global = if flags & 0x80 != 0 { Some(palette(&mut c, flags)?) } else { None };

    let mut canvas = vec![0u8; w * h * 4];
    let mut anim = Anim { w, h, frames: Vec::new(), delays: Vec::new() };
    let (mut delay, mut dispose, mut transparent) = (0u32, 0u8, None::<u8>);
    while anim.frames.len() < MAX_FRAMES {
        match c.u8() {
            Some(0x21) => {
                let label = c.u8()?;
                if label == 0xF9 {
                    let b = c.blocks()?;
                    if b.len() >= 4 {
                        dispose = (b[0] >> 2) & 7;
                        delay = (b[1] as u32 | (b[2] as u32) << 8) * 10;
                        transparent = (b[0] & 1 != 0).then_some(b[3]);
                    }
                } else {
                    c.skip_blocks()?;
                }
            }
            Some(0x2C) => {
                let (fx, fy) = (c.u16()? as usize, c.u16()? as usize);
                let (fw, fh) = (c.u16()? as usize, c.u16()? as usize);
                let f = c.u8()?;
                let local = if f & 0x80 != 0 { Some(palette(&mut c, f)?) } else { None };
                let min = c.u8()?.clamp(2, 11);
                let data = c.blocks()?;
                let mut idx = Vec::with_capacity(fw * fh);
                // Algunos GIF traen basura tras el código de fin: se usa lo decodificado.
                let _ = weezl::decode::Decoder::new(weezl::BitOrder::Lsb, min).into_vec(&mut idx).decode(&data);
                let pal = local.as_ref().or(global.as_ref())?;
                let saved = (dispose == 3).then(|| canvas.clone());
                let rows: Vec<usize> = if f & 0x40 != 0 { interlaced_rows(fh) } else { (0..fh).collect() };
                for (src_row, &y) in rows.iter().enumerate() {
                    for x in 0..fw {
                        let Some(&ci) = idx.get(src_row * fw + x) else { break };
                        if Some(ci) == transparent {
                            continue;
                        }
                        let (cx, cy) = (fx + x, fy + y);
                        if cx >= w || cy >= h {
                            continue;
                        }
                        let p = pal.get(ci as usize).copied().unwrap_or([0, 0, 0]);
                        let o = (cy * w + cx) * 4;
                        canvas[o..o + 4].copy_from_slice(&[p[0], p[1], p[2], 255]);
                    }
                }
                anim.frames.push(canvas.clone());
                // Igual que los navegadores: retrasos de 0-10 ms se muestran a 100 ms.
                anim.delays.push(if delay <= 10 { 100 } else { delay });
                match dispose {
                    2 => {
                        for y in fy..(fy + fh).min(h) {
                            for x in fx..(fx + fw).min(w) {
                                let o = (y * w + x) * 4;
                                canvas[o..o + 4].copy_from_slice(&[0, 0, 0, 0]);
                            }
                        }
                    }
                    3 => {
                        if let Some(s) = saved {
                            canvas = s;
                        }
                    }
                    _ => {}
                }
                (delay, dispose, transparent) = (0, 0, None);
            }
            _ => break,
        }
    }
    (!anim.frames.is_empty()).then_some(anim)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIF 2x2 de dos fotogramas (rojo y luego azul), construido a mano.
    fn sample() -> Vec<u8> {
        let mut g = b"GIF89a".to_vec();
        g.extend_from_slice(&[2, 0, 2, 0, 0x80, 0, 0]); // 2x2, tabla global de 2 colores
        g.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
        for color in [0u8, 1] {
            g.extend_from_slice(&[0x21, 0xF9, 4, 0, 5, 0, 0, 0]); // 50 ms
            g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0]);
            let mut enc = weezl::encode::Encoder::new(weezl::BitOrder::Lsb, 2);
            let data = enc.encode(&[color; 4]).unwrap();
            g.push(2);
            g.push(data.len() as u8);
            g.extend_from_slice(&data);
            g.push(0);
        }
        g.push(0x3B);
        g
    }

    #[test]
    fn two_frames() {
        let a = decode(&sample()).expect("decodifica");
        assert_eq!((a.w, a.h, a.frames.len()), (2, 2, 2));
        assert_eq!(&a.frames[0][..4], &[255, 0, 0, 255]);
        assert_eq!(&a.frames[1][..4], &[0, 0, 255, 255]);
        assert_eq!(a.delays, vec![50, 50]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode(b"not a gif").is_none());
    }
}
