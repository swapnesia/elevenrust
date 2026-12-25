use super::*;
mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/support/theme_fixture.rs")); }

#[test]
#[ignore = "native GDI Settings proof; use scripts/qa-theme-matrix.ps1"]
fn applied_settings_painter_matrix() {
    use windows_sys::Win32::Graphics::GdiPlus::{GdiplusShutdown,GdiplusStartup,GdiplusStartupInput};
    let _ = fixture::root();
    unsafe {
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() };
        assert_eq!(GdiplusStartup(&mut token,&input,null_mut()),0);
        for dpi in [96,144,192] {
            let p = |n:i32| n*dpi/96;
            let t = theme();
            APP.with_borrow_mut(|a| {
                // Force a fresh set of fonts in the simulated new-DPI context.
                for f in a.fonts.into_iter().filter(|f| *f != 0) { DeleteObject(f as _); }
                *a = App { dpi, home:true, focus:Some(1), pages:pages(), ..App::default() };
            });
            refresh_fonts();
            let (w,h) = (p(880),p(470));
            fixture::proof("settings-home",dpi,w,h,|dc| {
                shape(dc,RECT{left:0,top:0,right:w,bottom:h},t.bg,0);
                APP.with_borrow(|a| paint_home(dc,a,&t,w,h));
                GdiFlush();
                let tiles = home::tiles(PAGE_KEYS.len(),w,dpi);
                let first = &tiles[0];
                assert_eq!(GetPixel(dc,p(1),p(2)),t.bg);
                assert_eq!(GetPixel(dc,first.right-p(50),first.bottom-p(7)),t.card,"native card fill at {dpi}dpi");
                assert_ne!(t.card,t.bg,"separate panel layer");
                assert!(fixture::contrast(t.fg,t.card)>=4.5 && fixture::contrast(t.dim,t.bg)>=4.5,"body and secondary type");
                assert!(fixture::contrast(readable_accent(&t),mix(t.card,t.accent,0.14))>=3.0,"home icon");
            });
            let st = winrust_common::style::editor_appearance();
            let raw = winrust_common::style::effective_accent();
            assert_eq!(st.accent,Some(raw),"cold start must retain the exact saved color");
            let light = winrust_common::style::style().light();
            let state = appearance_editor::ChoiceState {light,saved:st.accent,raw};
            let (aw,ah)=(p(620),p(300));
            fixture::proof("appearance-controls",dpi,aw,ah,|dc|{
                shape(dc,RECT {left:0,top:0,right:aw,bottom:ah},t.card,0);
                let fonts = APP.with_borrow(|a| [a.fonts[0],a.fonts[3],a.fonts[2]]);
                let x=p(14); let edge=aw-x; let top=p(23);
                text(dc,fonts[0],t!("Цветовой режим","Color mode"),RECT{left:x+p(12),right:edge,top:0,bottom:top},t.fg,DT_LEFT);
                let y=top+p(2*ROW_H);
                text(dc,fonts[0],t!("Цвет акцента","Accent color"),RECT{left:x+p(12),right:edge,top:y,bottom:y+p(ROW_H)},t.fg,DT_LEFT);
                let mut seen: Vec<RECT>=vec![];
                for id in 0..12 {
                    let r=appearance_editor::layout(id,x,edge,top,dpi);
                    assert!(r.left>=x && r.right<=edge && r.bottom<=ah && r.right>r.left && r.bottom>r.top);
                    assert!(seen.iter().all(|k| r.left>=k.right || r.right<=k.left || r.top>=k.bottom || r.bottom<=k.top),"overlapping hit boxes {id}");
                    seen.push(r);
                    appearance_editor::paint_choice(dc,r,id,dpi,fonts,&t,state,false,false);
                }
                GdiFlush();
                // The selected mode has a high-contrast outer ring; exact raw custom colors stay visible inside the chip.
                let selected=seen[usize::from(!light)];
                assert_eq!(GetPixel(dc,(selected.left+selected.right)/2,selected.top),t.accent,"selected mode ring");
                let unselected=seen[usize::from(light)];
                assert_ne!(GetPixel(dc,(unselected.left+unselected.right)/2,unselected.top),t.accent);
                let (rr,x,y)=if raw==winrust_common::style::rgb(0,120,212) {
                    // Away from the opaque check badge in the middle of the preset.
                    let r=seen[2]; (r,r.left+p(9),(r.bottom+r.top)/2)
                } else {
                    let r=seen[11]; (r,r.left+p(8)+p(15)/2,(r.bottom+r.top)/2)
                };
                assert!(x>rr.left && x<rr.right && y>rr.top && y<rr.bottom);
                assert_eq!(GetPixel(dc,x,y),raw,"exact raw color in the selected native control at {dpi}dpi");
            });
        }
        GdiplusShutdown(token);
    }
}
