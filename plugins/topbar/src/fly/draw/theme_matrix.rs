use super::*;
use windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown;
mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/support/theme_fixture.rs")); }

#[test]
#[ignore = "native GDI Start proof; use scripts/qa-theme-matrix.ps1"]
fn applied_start_painter_matrix() {
    let _ = fixture::root();
    unsafe {
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..zeroed() };
        assert_eq!(GdiplusStartup(&mut token,&input,null_mut()),0);
        // Inject a deterministic catalogue and stock handles before layout/painting. No scanning, launching or icon worker.
        let stock = LoadIconW(null_mut(),IDI_APPLICATION);
        assert!(!stock.is_null());
        let mut apps = lock_apps();
        for name in ["Calculator","Files","Notebook","Photos","Settings"] {
            let path = wide(&format!("{name}-fixture.exe"));
            ICONS.with_borrow_mut(|icons| icons.insert(path.clone(),stock));
            apps.push(AppEntry::new(name.into(),path,false));
        }
        drop(apps);
        for dpi in [96,144,192] {
            SCALE.set(dpi as f32/96.);
            BAR_ROOM.set(sc(600)); BAR_WIDTH.set(sc(560));
            let (w,h) = (start_w(),start_h());
            let (face,icons) = (wide(ui_face()),wide(i18n::style::icon_face()));
            let fonts = [fly_font(&face,13,400), fly_font(&face,12,400), fly_font(&icons,16,400),
                fly_font(&face,13,600), fly_font(&face,15,600), fly_font(&face,12,600)];
            assert!(fonts.iter().all(|f| !f.is_null()));
            let [body,small,glyph,semi,title,label] = fonts;
            let p = pal();
            fixture::proof("start",dpi,sc(w),sc(h),|dc| {
                fill(dc,r(0,0,w,h),p.bg,0);
                paint_start(dc,Kind::Start,w,h,body,small,glyph,semi,title,label);
                GdiFlush();
                let header = start_header();
                assert_eq!(GetPixel(dc,sc(w-100),sc(header.search_bottom)-sc(1)),p.accent,"production input stripe at {dpi}dpi");
                assert_eq!(GetPixel(dc,sc(w-100),sc(header.search_top+5)),i18n::style::input(),"native Start input layer");
                assert!(fixture::contrast(p.text,p.bg)>=4.5 && fixture::contrast(p.dim,card())>=4.5);
                assert!(fixture::contrast(p.accent,card())>=3.0);
            });
            for font in fonts { DeleteObject(font as _); }
        }
        GdiplusShutdown(token);
    }
}
