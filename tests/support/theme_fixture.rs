// Shared by ignored, explicit native-painter proofs. Does not open a window or sample the desktop.
use std::{env, fs, path::PathBuf};
use windows_sys::Win32::Graphics::Gdi::*;

pub fn root() -> PathBuf {
    let p = PathBuf::from(env::var_os("ELEVENRUST_THEME_QA").expect("set an isolated proof directory")).canonicalize().unwrap();
    assert_eq!(fs::read(p.join("fixture-marker")).unwrap(), b"ElevenRust native theme proof");
    for name in ["ProgramData", "APPDATA", "LOCALAPPDATA"] {
        let d = PathBuf::from(env::var_os(name).expect("missing fixture variable")).canonicalize().unwrap();
        assert!(d != p && d.starts_with(&p), "{name} must point inside the synthetic profile");
    }
    assert!(env::var_os("WINRUST_STYLE").is_none(), "exercise the applied resolver, not a preview override");
    p
}

pub fn contrast(a: u32, b: u32) -> f64 {
    let lum = |c: u32| {
        let ch = |s: u32| {
            let x = ((c >> s) & 255) as f64 / 255.;
            if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(0) + 0.7152 * ch(8) + 0.0722 * ch(16)
    };
    let (a,b) = (lum(a),lum(b));
    (a.max(b)+0.05)/(a.min(b)+0.05)
}

pub fn proof(surface: &str, dpi: i32, w: i32, h: i32, paint: impl FnOnce(HDC)) {
    let path = root().join(format!("{surface}-{dpi}.bmp"));
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut bits,std::ptr::null_mut(),0);
        assert!(!dc.is_null() && !bmp.is_null() && !bits.is_null());
        let prev = SelectObject(dc,bmp as _);
        SetBkMode(dc,TRANSPARENT as i32);
        paint(dc);
        GdiFlush();
        let data = std::slice::from_raw_parts(bits.cast::<u8>(), (w*h*4) as usize);
        let mut bytes = b"BM".to_vec();
        bytes.extend_from_slice(&(54+data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&[0;4]); bytes.extend_from_slice(&54u32.to_le_bytes());
        bytes.extend_from_slice(std::slice::from_raw_parts((&info.bmiHeader as *const BITMAPINFOHEADER).cast(),40));
        bytes.extend_from_slice(data);
        fs::write(path,bytes).unwrap();
        SelectObject(dc,prev); DeleteObject(bmp as _); DeleteDC(dc);
    }
}
