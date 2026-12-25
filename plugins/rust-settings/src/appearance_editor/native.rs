//! The controls keep the standard Windows BUTTON accessibility provider; the parent
//! receives BN_CLICKED for mouse, keyboard, and an assistive technology's default action.
use super::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc,SetWindowSubclass,RemoveWindowSubclass};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent,TRACKMOUSEEVENT,TME_LEAVE};

#[derive(Clone,Copy,PartialEq,Eq)]
struct Placement { x:i32,y:i32,w:i32,h:i32,clip_top:i32,clip_bottom:i32 }
thread_local! {
    static PREVIOUS: RefCell<[Option<Placement>;COUNT]> = const {RefCell::new([None;COUNT])};
    static GENERATION: Cell<Option<(ChoiceState,winrust_common::Lang,i32,u32,u32)>> = const {Cell::new(None)};
    static WANTED: Cell<Option<usize>> = const {Cell::new(None)};
    static HOT: Cell<isize> = const {Cell::new(0)};
}

pub(crate) unsafe fn focus(parent:HWND,id:usize) {
    if id>=COUNT{return}
    WANTED.set(Some(id));
    let child=unsafe{GetDlgItem(parent,BASE+id as i32)};
    if !child.is_null() && unsafe{IsWindowVisible(child)}!=0 {unsafe{SetFocus(child);}WANTED.set(None);}
}

unsafe fn command_id(parent:HWND,wp:WPARAM,lp:LPARAM)->Option<usize> {
    let id=((wp&0xffff) as i32)-BASE;
    if wp>>16!=BN_CLICKED as usize || !(0..COUNT as i32).contains(&id) || lp==0 ||
        unsafe{GetDlgItem(parent,BASE+id)}!=lp as HWND {return None}
    if !APP.with_borrow(|a|!a.home && a.page==PERSONAL_PAGE && a.pick.is_none() && a.prompt.is_none()) {return None}
    Some(id as usize)
}
pub(crate) unsafe fn command(parent:HWND,wp:WPARAM,lp:LPARAM)->bool {
    unsafe{dispatch(parent,wp,lp,|w,id|activate(w,id))}
}
pub(super) unsafe fn dispatch(parent:HWND,wp:WPARAM,lp:LPARAM,run:impl FnOnce(HWND,usize))->bool {
    let Some(id)=(unsafe{command_id(parent,wp,lp)}) else {return false};
    gallery::set_appearance_focus(id);
    run(parent,id);
    true
}

unsafe extern "system" fn proc(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,uid:usize,id:usize)->LRESULT {
    unsafe {
        match msg {
            WM_PAINT | WM_PRINTCLIENT => {
                let mut ps:PAINTSTRUCT=std::mem::zeroed();
                let dc=if msg==WM_PAINT {BeginPaint(hwnd,&mut ps)} else {wp as HDC};
                if !dc.is_null() {
                    let mut r:RECT=std::mem::zeroed(); GetClientRect(hwnd,&mut r);
                    let (dpi,fonts)=APP.with_borrow(|a|(a.dpi,[a.fonts[0],a.fonts[3],a.fonts[5]]));
                    paint_choice(dc,r,id,dpi,fonts,&theme(),ChoiceState::read(),GetFocus()==hwnd,HOT.get()==hwnd as isize);
                }
                if msg==WM_PAINT {EndPaint(hwnd,&ps);}
                return 0
            }
            WM_ERASEBKGND=>return 1,
            WM_SETFOCUS=>{gallery::set_appearance_focus(id);InvalidateRect(hwnd,null(),0);}
            WM_KILLFOCUS=>{InvalidateRect(hwnd,null(),0);}
            WM_MOUSEMOVE if HOT.get()!=hwnd as isize=>{
                let old=HOT.replace(hwnd as isize); if old!=0 {InvalidateRect(old as HWND,null(),0);}
                let mut ev=TRACKMOUSEEVENT{cbSize:size_of::<TRACKMOUSEEVENT>() as _,dwFlags:TME_LEAVE,hwndTrack:hwnd,dwHoverTime:0};
                TrackMouseEvent(&mut ev);InvalidateRect(hwnd,null(),0);
            }
            0x02A3 /* WM_MOUSELEAVE */=>{if HOT.get()==hwnd as isize {HOT.set(0);InvalidateRect(hwnd,null(),0);}}
            WM_KEYDOWN if GetKeyState(VK_CONTROL as i32)<0 && shortcut(GetParent(hwnd),wp as u16)=>return 0,
            WM_KEYDOWN if matches!(wp as u16,VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_ESCAPE | VK_RETURN | VK_SPACE)=>{
                if gallery::key(GetParent(hwnd),wp as u16) {return 0}
                if wp as u16==VK_ESCAPE {SetFocus(GetParent(hwnd));return SendMessageW(GetParent(hwnd),msg,wp,lp);}
            }
            WM_KEYUP if matches!(wp as u16,VK_RETURN | VK_SPACE)=>return 0,
            WM_NCDESTROY=>{RemoveWindowSubclass(hwnd,Some(proc),uid);if HOT.get()==hwnd as isize {HOT.set(0);}}
            _=>{}
        }
        DefSubclassProc(hwnd,msg,wp,lp)
    }
}

pub(crate) unsafe fn sync_controls(parent:HWND,width:i32,height:i32,scroll:i32) {
    let page=APP.with_borrow(|a|{
        if a.home || a.page!=PERSONAL_PAGE || a.pending!=0 || a.prompt.is_some() || a.pick.is_some() {return None}
        let first=a.pages.get(a.page)?.rows.iter().position(|r|matches!(r,Row::AppearanceControls(0)))?;
        // Messages are painted on the parent; do not cover the feedback bar with a child.
        let bottom=if a.msg.is_some(){bar(width,height,a.dpi).0.top}else{height};
        Some((a.dpi,(ROWS_TOP+ROW_H*first as i32)*a.dpi/96-scroll,bottom))
    });
    if page.is_none() && GENERATION.get().is_none() {return}
    let visual=page.map(|(dpi,_,_)| {
        let s=ChoiceState::read(); let t=theme();
        (s,winrust_common::lang(),dpi,t.bg,t.fg)
    });
    let changed=GENERATION.replace(visual)!=visual;
    if page.is_none() {WANTED.set(None);}
    for id in 0..COUNT {
        let placement=page.and_then(|(dpi,top,bottom)|{
            let (left,right)=col(width,dpi);
            let r=layout(id,left,right,top,dpi);
            let y0=r.top.max((ROWS_TOP-8)*dpi/96);
            let y1=r.bottom.min(bottom);
            (r.right>r.left && y1>y0).then_some(Placement{x:r.left,y:r.top,w:r.right-r.left,h:r.bottom-r.top,clip_top:y0-r.top,clip_bottom:y1-r.top})
        });
        let was=PREVIOUS.with_borrow_mut(|old|std::mem::replace(&mut old[id],placement));
        let mut child=unsafe{GetDlgItem(parent,BASE+id as i32)};
        let Some(place)=placement else {
            if !child.is_null() && was.is_some(){unsafe{ShowWindow(child,SW_HIDE);}}
            continue
        };
        let Some((s,..))=visual else{continue};
        let new=child.is_null();
        unsafe {
            if new {
                let style=WS_CHILD|WS_TABSTOP|BS_RADIOBUTTON as u32|if id==0 || id==2{WS_GROUP}else{0};
                child=CreateWindowExW(0,wide("BUTTON").as_ptr(),wide(&caption(id,s)).as_ptr(),style,
                    place.x,place.y,place.w,place.h,parent,(BASE+id as i32) as isize as _,GetModuleHandleW(null()),null());
                if child.is_null(){continue}
                SetWindowSubclass(child,Some(proc),1,id);
            }
            if new || changed {
                if !new {SetWindowTextW(child,wide(&caption(id,s)).as_ptr());}
                SendMessageW(child,BM_SETCHECK,usize::from(s.checked(id)),0);
                InvalidateRect(child,null(),0);
            }
            if new || was!=Some(place) {
                let clip_changed=was.is_none_or(|w|(w.w,w.h,w.clip_top,w.clip_bottom)!=(place.w,place.h,place.clip_top,place.clip_bottom));
                if clip_changed {
                    let clipped=place.clip_top!=0 || place.clip_bottom!=place.h;
                    let region=if clipped {CreateRectRgn(0,place.clip_top,place.w,place.clip_bottom)} else {null_mut()};
                    // Ownership transfers to Windows on success.
                    if SetWindowRgn(child,region,0)==0 && !region.is_null(){DeleteObject(region);}
                }
                SetWindowPos(child,null_mut(),place.x,place.y,place.w,place.h,SWP_NOZORDER|SWP_NOACTIVATE|SWP_SHOWWINDOW);
                InvalidateRect(child,null(),0);
            }
            if WANTED.get()==Some(id) {WANTED.set(None);SetFocus(child);}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {static APPLY:Cell<Appearance>=const{Cell::new(Appearance{mode:AppearanceMode::Dark,accent:Some(0)})};}
    unsafe extern "system" fn fixture(parent:HWND,msg:u32,wp:WPARAM,lp:LPARAM,uid:usize,_:usize)->LRESULT {
        unsafe{
            if msg==WM_NCDESTROY {RemoveWindowSubclass(parent,Some(fixture),uid);}
            if msg==WM_COMMAND {
                if let Some(id)=command_id(parent,wp,lp) {
                    commit(APPLY.get(),id,None,|v|APPLY.set(v));
                    return 0;
                }
            }
            DefSubclassProc(parent,msg,wp,lp)
        }
    }
    #[test]
    fn native_buttons_expose_names_checked_state_and_deliver_default_action_without_apply() {
        unsafe {
            let parent=CreateWindowExW(0,wide("STATIC").as_ptr(),null(),0,0,0,820,640,null_mut(),null_mut(),null_mut(),null());
            assert!(!parent.is_null());assert_ne!(SetWindowSubclass(parent,Some(fixture),1,0),0);
            let mut page=pages();
            page[PERSONAL_PAGE].rows=rows();
            let old=APP.replace(App{pages:page,page:PERSONAL_PAGE,home:false,dpi:96,..Default::default()});
            sync_controls(parent,820,640,0);
            let b=|i:i32|GetDlgItem(parent,BASE+i);
            let checked=|i|SendMessageW(b(i),BM_GETCHECK,0,0)!=0;
            assert_eq!((0..2).filter(|&i|checked(i)).count(),1);
            assert_eq!((2..12).filter(|&i|checked(i)).count(),1);
            for i in 0..12 {
                assert!(!b(i).is_null());assert!(GetWindowTextLengthW(b(i))>0);
                assert_eq!(GetWindowLongW(b(i),GWL_STYLE) & BS_TYPEMASK,BS_RADIOBUTTON);
            }
            // BM_CLICK is also the BUTTON accessibility provider's default action.
            // The writer is deliberately in-memory; don't broadcast or change this desktop.
            SendMessageW(b(0),BM_CLICK,0,0);
            assert_eq!(APPLY.get(),Appearance{mode:AppearanceMode::Light,accent:Some(0)});
            SendMessageW(b(5),BM_CLICK,0,0);
            assert_eq!(APPLY.get(),Appearance{mode:AppearanceMode::Light,accent:Some(COLORS[3])});
            APP.with_borrow_mut(|a| a.home=true);sync_controls(parent,820,640,0);
            assert!((0..12).all(|id| GetWindowLongW(b(id),GWL_STYLE) as u32 & WS_VISIBLE==0));
            assert_eq!(command_id(parent,(BASE+5) as usize,b(5) as LPARAM),None);
            DestroyWindow(parent);APP.set(old);
        }
    }
}
