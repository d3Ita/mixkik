//! Icône de l'application, dessinée par le code (pas de fichier image à embarquer).

/// Image RGBA carrée de `size` pixels : trois faders sur fond sombre arrondi.
#[must_use]
pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let radius = s * 0.22;
    let bars = [
        (0.27, 0.62, [46, 204, 113]),
        (0.50, 0.30, [241, 196, 15]),
        (0.73, 0.48, [52, 152, 219]),
    ];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Carré arrondi.
            let dx = (radius - fx).max(fx - (s - radius)).max(0.0);
            let dy = (radius - fy).max(fy - (s - radius)).max(0.0);
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let mut color = [32u8, 34, 40];
            for (cx, top, c) in bars {
                let half = s * 0.065;
                if (fx - cx * s).abs() < half && fy > top * s && fy < s * 0.84 {
                    color = c;
                }
                // Bouton du fader.
                if (fx - cx * s).abs() < s * 0.12 && (fy - top * s).abs() < s * 0.05 {
                    color = [236, 240, 241];
                }
            }
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
    px
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_has_expected_size_and_transparent_corners() {
        let px = super::rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        assert_eq!(px[3], 0, "coin transparent");
        let center = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(px[center + 3], 255);
    }
}
