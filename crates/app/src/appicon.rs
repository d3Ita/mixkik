//! Icône d'une appli, lue dans son exécutable (comme l'Explorateur).

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
};

/// Taille de l'icône extraite, en pixels.
pub const SIZE: u32 = 64;

/// Icône d'un exécutable en RGBA (`SIZE` × `SIZE`), ou `None` s'il n'en a pas.
#[must_use]
pub fn load(exe_path: &str) -> Option<Vec<u8>> {
    let mut path = [0u16; 260];
    let wide: Vec<u16> = exe_path.encode_utf16().collect();
    if wide.len() >= path.len() {
        return None;
    }
    path[..wide.len()].copy_from_slice(&wide);

    let mut icons = [HICON::default()];
    // SAFETY: chemin terminé par zéro ; un seul HICON demandé, détruit plus bas.
    let count = unsafe {
        PrivateExtractIconsW(
            &path,
            0,
            SIZE as i32,
            SIZE as i32,
            Some(&mut icons),
            None,
            0,
        )
    };
    if count == 0 || count == u32::MAX || icons[0].is_invalid() {
        return None;
    }
    let icon = icons[0];
    let pixels = icon_pixels(icon);
    // SAFETY: icône créée par PrivateExtractIconsW ci-dessus.
    unsafe {
        let _ = DestroyIcon(icon);
    }
    pixels
}

fn icon_pixels(icon: HICON) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    // SAFETY: `icon` est valide ; les bitmaps rendus sont libérés plus bas.
    unsafe { GetIconInfo(icon, &raw mut info) }.ok()?;
    let color = read_bitmap(info.hbmColor);
    let mask = read_bitmap(info.hbmMask);
    // SAFETY: bitmaps créés par GetIconInfo, à libérer par l'appelant.
    unsafe {
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
    }
    let mut bgra = color?;
    // Anciennes icônes sans transparence : on se sert du masque.
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let mask = mask?;
        for (p, m) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.as_chunks::<4>().0)
        {
            p[3] = if m[0] == 0 { 255 } else { 0 };
        }
    }
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(bgra)
}

/// Lit un bitmap `SIZE` × `SIZE` en BGRA 32 bits, de haut en bas.
fn read_bitmap(bitmap: HBITMAP) -> Option<Vec<u8>> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            biHeight: -(SIZE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: tampon de la taille décrite par l'en-tête ; DC libéré ensuite.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            SIZE,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        lines
    };
    (lines > 0).then_some(pixels)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_an_icon_from_explorer() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let rgba = super::load(&format!(r"{windir}\explorer.exe")).expect("icône");
        assert_eq!(rgba.len(), (super::SIZE * super::SIZE * 4) as usize);
        assert!(
            rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
            "icône vide"
        );
    }

    #[test]
    fn missing_file_has_no_icon() {
        assert!(super::load(r"C:\nexiste\pas.exe").is_none());
    }
}
