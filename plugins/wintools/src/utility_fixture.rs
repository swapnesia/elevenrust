//! Opt-in Windows GUI fixtures render only the supplied test window, never a monitor.
use crate::gui::*;
use windows_sys::Win32::Graphics::Gdi::*;
use std::ptr::null_mut;

/// The proof matrix runs one immutable DPI/theme/size per test process.
pub(crate) fn dimensions(default_width: i32, default_height: i32) -> (i32, i32) {
    let axis = |key, default| match std::env::var(key) {
        Ok(raw) => raw.parse::<i32>().ok().filter(|v| (280..=2400).contains(v))
            .unwrap_or_else(|| panic!("{key} must be 280..=2400 logical pixels")),
        Err(std::env::VarError::NotPresent) => default,
        Err(_) => panic!("invalid UTF-8 in {key}"),
    };
    (axis("ELEVENRUST_FIXTURE_WIDTH", default_width), axis("ELEVENRUST_FIXTURE_HEIGHT", default_height))
}

/// Regression guard for the three formerly sunken panes. A native vertical scroll
/// bar is allowed when required; a horizontal track or non-client edge is not.
pub(crate) fn assert_modern_surface(parent: HWND, controls: &[HWND]) {
    assert!(!controls.is_empty());
    let (width, height) = client(parent);
    unsafe {
        for &child in controls {
            assert_ne!(IsChild(parent, child), 0, "missing surface HWND");
            let id = GetDlgCtrlID(child);
            let style = GetWindowLongW(child, GWL_STYLE) as u32;
            let ex = GetWindowLongW(child, GWL_EXSTYLE) as u32;
            assert_ne!(style & WS_VISIBLE, 0, "surface {id} is hidden");
            assert_eq!(style & (WS_BORDER | WS_HSCROLL), 0, "surface {id}: native border or horizontal scrollbar");
            assert_eq!(ex & (WS_EX_CLIENTEDGE | WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME), 0, "surface {id}: sunken edge");
            let mut r: RECT = std::mem::zeroed();
            assert_ne!(GetWindowRect(child, &mut r), 0);
            let mut origin = POINT { x: r.left, y: r.top };
            assert_ne!(ScreenToClient(parent, &mut origin), 0);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            assert!(w > 0 && h > 0 && origin.x >= 0 && origin.y >= 0
                && origin.x + w <= width && origin.y + h <= height,
                "surface {id}: ({}, {}, {w}, {h}) outside {width}x{height}", origin.x, origin.y);
        }
    }
}

pub(crate) fn capture(h: HWND, check: impl FnOnce(i32,i32,&[u8])) {
    let (cx,cy)=client(h);
    unsafe {
        let dc=CreateCompatibleDC(null_mut());
        assert!(!dc.is_null());
        let mut bi:BITMAPINFO=std::mem::zeroed();
        bi.bmiHeader.biSize=size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth=cx;
        bi.bmiHeader.biHeight = -cy;
        bi.bmiHeader.biPlanes=1;
        bi.bmiHeader.biBitCount=32;
        let mut bits=null_mut();
        let image=CreateDIBSection(dc,&bi,DIB_RGB_COLORS,&mut bits,null_mut(),0);
        assert!(!image.is_null() && !bits.is_null());
        let old=SelectObject(dc,image);
        send(h, WM_ERASEBKGND,dc as usize,0);
        send(h, WM_PRINTCLIENT,dc as usize,PRF_CLIENT as isize);
        // Windows may skip hidden parent windows in WM_PRINT. The real child
        // controls print independently at their actual offsets in the hidden window.
        let first=GetWindow(h,GW_CHILD);
        let mut child=if first.is_null() { first } else { GetWindow(first,GW_HWNDLAST) };
        while !child.is_null() {
            let next=GetWindow(child,GW_HWNDPREV);
            if GetWindowLongW(child,GWL_STYLE) as u32 & WS_VISIBLE == 0 { child=next; continue; }
            let mut rr:RECT=std::mem::zeroed();
            GetWindowRect(child,&mut rr);
            let mut origin=POINT {x:rr.left,y:rr.top};
            ScreenToClient(h,&mut origin);
            let saved=SaveDC(dc);
            SetViewportOrgEx(dc,origin.x,origin.y,null_mut());
            IntersectClipRect(dc,0,0,rr.right-rr.left,rr.bottom-rr.top);
            send(child,WM_PRINT,dc as usize,(PRF_NONCLIENT|PRF_CLIENT|PRF_ERASEBKGND|PRF_CHILDREN) as isize);
            RestoreDC(dc,saved);
            child=next;
        }
        GdiFlush();
        let pixels=std::slice::from_raw_parts(bits.cast::<u8>(), (cx*cy*4) as usize);
        check(cx,cy,pixels);
        if let Some(path)=std::env::var_os("ELEVENRUST_FIXTURE_PPM") {
            use std::io::Write;
            println!("Native fixture: {cx}x{cy} client, system DPI {}", windows_sys::Win32::UI::HiDpi::GetDpiForSystem());
            // Explicit opt-in only; refuse to overwrite existing files.
            let mut f=std::io::BufWriter::new(std::fs::OpenOptions::new().write(true).create_new(true).open(path).unwrap());
            write!(f,"P6\n{cx} {cy}\n255\n").unwrap();
            for p in pixels.chunks_exact(4) {f.write_all(&[p[2],p[1],p[0]]).unwrap();}
            f.flush().unwrap();
        }
        SelectObject(dc,old);
        DeleteObject(image);
        DeleteDC(dc);
    }
}
