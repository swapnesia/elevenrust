//! Opt-in Windows GUI fixtures render only the supplied test window, never a monitor.
use crate::gui::*;
use windows_sys::Win32::Graphics::Gdi::*;
use std::ptr::null_mut;

pub(crate) fn capture(h: HWND, check: impl FnOnce(i32,i32,&[u8])) {
    let (cx,cy)=client(h);
    unsafe {
        let dc=CreateCompatibleDC(null_mut());
        assert!(!dc.is_null());
        let mut bi:BITMAPINFO=std::mem::zeroed();
        bi.bmiHeader.biSize=size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth=cx;
        bi.bmiHeader.biHeight=-cy;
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
        let mut child=GetWindow(h,GW_CHILD);
        while !child.is_null() {
            let next=GetWindow(child,GW_HWNDNEXT);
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
