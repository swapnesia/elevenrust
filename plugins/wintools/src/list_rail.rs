//! Overflow for the owner-drawn Event Viewer and Calculator lists. Keep native
//! selection/accessibility; show a slim, draggable thumb only when entries overflow.
use crate::gui::*;
use crate::{anim::mix,draw};
use std::cell::Cell;
use windows_sys::Win32::{
    Graphics::Gdi::{self as gdi, HDC},
    UI::Shell::{DefSubclassProc, SetWindowSubclass},
};
use winrust_common::style::pal;

struct State {grab:Cell<Option<i32>>,wheel:Cell<i32>}
struct Rail {width:i32, top:i32, length:i32, travel:i32, max:i32, index:i32, visible:i32}
fn rail(h:HWND)->Option<Rail> {
    let (width,height)=client(h);
    let row=send(h,LB_GETITEMHEIGHT,0,0) as i32;
    if row<1 || height<px(12) {return None}
    let count=send(h,LB_GETCOUNT,0,0) as i32;
    let visible=(height/row).max(1);
    let max=count-visible;
    if max<=0 {return None}
    let track=(height-px(8)).max(1);
    let length=(i64::from(track)*i64::from(visible)/i64::from(count)) as i32;
    let length=length.max(px(14)).min(track);
    let travel=track-length;
    let index=(send(h,LB_GETTOPINDEX,0,0) as i32).clamp(0,max);
    let top=px(4)+(i64::from(travel)*i64::from(index)/i64::from(max)) as i32;
    Some(Rail{width,top,length,travel,max,index,visible})
}
fn scroll(h:HWND,index:i32,max:i32){
    send(h,LB_SETTOPINDEX,index.clamp(0,max) as usize,0);
    unsafe{gdi::InvalidateRect(h,std::ptr::null(),0);}
}
fn invalidate_strip(h: HWND) {
    let (width,height)=client(h);
    let r=RECT{left:(width-px(11)).max(0),top:0,right:width,bottom:height};
    unsafe {gdi::InvalidateRect(h,&r,1);}
}
fn thumb(h:HWND,dc:HDC,state:&State) {
    let Some(r)=rail(h)else{return};
    let p=pal();let size=px(if state.grab.get().is_some(){4}else{3}).max(2);
    let rect=RECT{left:r.width-px(3)-size,right:r.width-px(3),top:r.top,bottom:r.top+r.length};
    draw::round(dc,&rect,size,mix(p.bg,p.text,0.44),None);
}
pub(crate) fn install(list:HWND){
    let raw=Box::into_raw(Box::new(State{grab:Cell::new(None),wheel:Cell::new(0)}));
    unsafe{if SetWindowSubclass(list,Some(proc),0x434C,raw as usize)==0 {drop(Box::from_raw(raw));}}
}
unsafe extern "system" fn proc(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,data:usize)->LRESULT {
    if msg==WM_NCDESTROY {
        let result=unsafe{DefSubclassProc(h,msg,wp,lp)};
        unsafe{drop(Box::from_raw(data as *mut State));}
        return result
    }
    let state=unsafe{&*(data as *const State)};
    match msg {
        WM_PAINT | WM_PRINT | WM_PRINTCLIENT => {
            let result=unsafe{DefSubclassProc(h,msg,wp,lp)};
            if msg==WM_PAINT {
                unsafe {let dc=gdi::GetDC(h);if !dc.is_null(){thumb(h,dc,state);gdi::ReleaseDC(h,dc);}}
            }else if wp!=0 {thumb(h,wp as HDC,state)}
            return result
        }
        WM_VSCROLL => {
            if let Some(r)=rail(h){
                let index=match (wp&0xffff) as i32 {
                    SB_LINEUP=>r.index-1, SB_LINEDOWN=>r.index+1,
                    SB_PAGEUP=>r.index-r.visible, SB_PAGEDOWN=>r.index+r.visible,
                    SB_TOP=>0, SB_BOTTOM=>r.max, SB_THUMBTRACK|SB_THUMBPOSITION=>(wp>>16) as u16 as i32,
                    _=>return unsafe{DefSubclassProc(h,msg,wp,lp)}
                };
                scroll(h,index,r.max);return 0
            }
        }
        WM_MOUSEWHEEL => {
            if let Some(r)=rail(h){
                let delta=(wp>>16) as i16 as i32 + state.wheel.get();
                let steps=delta/120;state.wheel.set(delta%120);
                if steps!=0{
                    let mut rows=3u32;
                    unsafe{SystemParametersInfoW(SPI_GETWHEELSCROLLLINES,0,(&mut rows as *mut u32).cast(),0);}
                    let rows=if rows==u32::MAX{r.visible}else{rows.min(r.max as u32) as i32};
                    scroll(h,r.index.saturating_sub(steps.saturating_mul(rows)),r.max);
                }
                return 0
            }
        }
        WM_LBUTTONDOWN=>{
            let (x,y)=draw::point(lp);
            if let Some(r)=rail(h).filter(|r| x>=r.width-px(11)){
                unsafe{SetFocus(h);}
                if (r.top..r.top+r.length).contains(&y){
                    state.grab.set(Some(y-r.top));unsafe{SetCapture(h);}
                }else{scroll(h,r.index+if y<r.top{-r.visible}else{r.visible},r.max);}
                return 0
            }
        }
        WM_MOUSEMOVE if state.grab.get().is_some()=>{
            if let (Some(offset),Some(r))=(state.grab.get(),rail(h)){
                if r.travel>0{
                    let pos=(draw::point(lp).1-offset-px(4)).clamp(0,r.travel);
                    scroll(h,((i64::from(pos)*i64::from(r.max)+i64::from(r.travel/2))/i64::from(r.travel))as i32,r.max);
                }
            }return 0
        }
        WM_LBUTTONUP if state.grab.get().is_some()=>{
            state.grab.set(None);unsafe{ReleaseCapture();gdi::InvalidateRect(h,std::ptr::null(),0);}return 0
        }
        WM_KEYDOWN | LB_SETTOPINDEX | LB_SETCURSEL | LB_SETCARETINDEX => {
            let previous=send(h,LB_GETTOPINDEX,0,0);
            let result=unsafe{DefSubclassProc(h,msg,wp,lp)};
            if previous!=send(h,LB_GETTOPINDEX,0,0){invalidate_strip(h);}
            return result
        }
        LB_INSERTSTRING | LB_ADDSTRING | LB_DELETESTRING | LB_RESETCONTENT => {
            let result=unsafe{DefSubclassProc(h,msg,wp,lp)};
            invalidate_strip(h);return result
        }
        WM_CANCELMODE => {
            if state.grab.take().is_some() && unsafe{GetCapture()}==h {
                unsafe{ReleaseCapture();}
            }
        }
        WM_CAPTURECHANGED=>{state.grab.set(None);}
        _=>{}
    }
    unsafe{DefSubclassProc(h,msg,wp,lp)}
}
