//! Native controls retain keyboard, selection, accessibility and scrolling.
//! Only the collapsed filters, event rows and framing use the workspace palette.
use super::{ctl_h, level, EVENTS, ROWS};
use crate::{anim::mix, draw, gui::*, theme::{self, layout::{EventLayout, Rect}}};
use std::{cell::RefCell, ptr::null};
use windows_sys::Win32::{Graphics::Gdi::*, UI::Shell::{DefSubclassProc, SetWindowSubclass}};
use winrust_common::style::pal;

pub(super) const ROW_H: i32 = 46;
const INLINE: u32 = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
fn rect(r: Rect) -> RECT { RECT { left:r.x,top:r.y,right:r.x+r.w,bottom:r.y+r.h } }
fn box_at(x:i32,y:i32,w:i32,h:i32)->RECT { RECT {left:x,top:y,right:x+w.max(0),bottom:y+h.max(0)} }
fn inset(r:Rect, x:i32, y:i32) -> Rect {
    let (dx,dy)=(x.min(r.w/2),y.min(r.h/2));
    Rect{x:r.x+dx,y:r.y+dy,w:r.w-dx*2,h:r.h-dy*2}
}
// Reuse font handles across a frame and across rows; rebuild if the user changes style or DPI.
struct Type { face: &'static str, scale:i32, body:draw::Font, strong:draw::Font, display:draw::Font, small:draw::Font, icon:draw::Font }
thread_local! { static TYPE: RefCell<Option<Type>> = const { RefCell::new(None) }; }
fn fonts(f: impl FnOnce(&Type)) {
    let face=theme::ui_face();
    let scale=px(96);
    TYPE.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|old|old.face!=face || old.scale!=scale) {
            *slot=Some(Type{face,scale, body:draw::Font::new(face,10,400), strong:draw::Font::new(face,10,600),
                display:draw::Font::new(face,13,600), small:draw::Font::new(face,9,400), icon:draw::Font::new(draw::ICONS,12,400)});
        }
        f(slot.as_ref().unwrap());
    });
}

struct Areas {
    channel:Rect, level:Rect, search:Rect, feed:Rect, detail:Rect,
    list:Rect, body:Rect, summary:Rect, toggle:Rect, copy:Rect,
}
impl Areas {
    fn new(cx:i32,cy:i32)->Self {
        let base=EventLayout::new(cx,cy,px);
        let plane=Rect{x:base.list.x,y:base.list.y,w:base.list.w,
            h:base.detail.y+base.detail.h-base.list.y};
        let gap=px(10);
        let (feed,detail)=if plane.w>=px(792) {
            plane.left(plane.w*59/100,gap)
        } else {
            let needed=(plane.h*28/100).clamp(px(76),px(168));
            plane.top((plane.h-needed-gap).max(0),gap)
        };
        let feed_inner=inset(feed,px(6),px(5));
        let (_,list)=feed_inner.top(px(25),px(1));
        let detail_inner=inset(detail,px(10),px(5));
        let (actions,below)=detail_inner.top(px(27),px(5));
        let (summary,body)=if plane.w>=px(792) && below.h>=px(135) {
            below.top(px(77),px(12))
        }else{(Rect::default(),below)};
        let (leading,copy)=actions.left((actions.w-px(82)).max(0),0);
        let (_,toggle)=leading.left((leading.w-px(60)).max(0),0);
        Self{channel:base.channel,level:base.level,search:base.search,feed,detail,list,body,summary,copy,toggle}
    }
}

pub(super) fn layout(h:HWND) {
    if ctl_h(0).is_null() {return;}
    let (cx,cy)=client(h);
    let a=Areas::new(cx,cy);
    for (handle,r,drop) in [(ctl_h(0),a.channel,400),(ctl_h(3),a.level,220)] {
        send(handle,CB_SETITEMHEIGHT,usize::MAX,(r.h-px(6)).max(1) as isize);
        place(handle,r.x,r.y,r.w,px(drop));
        send(handle,CB_SETDROPPEDWIDTH,r.w.max(px(210)) as usize,0);
    }
    let edit=Rect{x:a.search.x+px(32).min(a.search.w),y:a.search.y+(a.search.h-px(18)).max(0)/2,
        w:(a.search.w-px(40)).max(0),h:px(19).min(a.search.h)};
    for (n,r) in [(4,edit),(1,a.list),(2,a.body),(5,a.copy),(6,a.toggle)] {theme::place_rect(ctl_h(n),r);}
    detail_scroll();
    unsafe { InvalidateRect(h,null(),0); }
}

pub(super) fn detail_scroll() {
    let edit=ctl_h(2);
    if edit.is_null(){return;}
    let lines=send(edit,EM_GETLINECOUNT,0,0);
    let (_,height)=client(edit);
    let line=unsafe {
        let dc=GetDC(edit);
        let old=SelectObject(dc,theme::ui_font());
        let mut tm:TEXTMETRICW=std::mem::zeroed();
        GetTextMetricsW(dc,&mut tm); SelectObject(dc,old); ReleaseDC(edit,dc);
        tm.tmHeight.max(1)
    };
    let on=lines>(height/line).max(1) as isize;
    unsafe { ShowScrollBar(edit,SB_VERT,on as i32); }
}

pub(super) fn refresh_panels(h:HWND) {
    if h.is_null(){return;}
    let list=ctl_h(1);
    let empty=ROWS.with_borrow(|rows|rows.is_empty());
    unsafe {
        ShowWindow(list, if empty {SW_HIDE} else {SW_SHOWNA});
        InvalidateRect(h,null(),0);
        InvalidateRect(list,null(),1);
    }
}

pub(super) fn paint(h:HWND) {
    unsafe {
        let mut ps:PAINTSTRUCT=std::mem::zeroed();
        let dc=BeginPaint(h,&mut ps); render(h,dc); EndPaint(h,&ps);
    }
}

pub(super) fn render(h:HWND,dc:HDC) {
    use crate::utility_labels as l;
    let p=pal(); let (cx,cy)=client(h); let a=Areas::new(cx,cy);
    draw::fill(dc,&box_at(0,0,cx,cy),p.bg);
    theme::print_heading(h,dc,"\u{E9D9}");
    draw::round(dc,&rect(a.search),px(12),p.card(),Some(if unsafe { GetFocus() }==ctl_h(4){p.accent}else{p.line}));
    draw::glyph(dc,"\u{E721}",box_at(a.search.x+px(4),a.search.y,px(24),a.search.h),p.dim,10);
    for r in [a.feed,a.detail] { if r.h>0 { draw::round(dc,&rect(r),px(18),p.card(),Some(mix(p.bg,p.line,0.6))); } }
    let n=ROWS.with_borrow(|rows|rows.len());
    fonts(|f| {
        let pos=box_at(a.feed.x+px(14),a.feed.y+px(4),a.feed.w-px(80),px(24));
        draw::text(dc,l::activity(),pos,p.text,&f.strong,INLINE);
        draw::text(dc,&n.to_string(),box_at(a.feed.x+a.feed.w-px(64),a.feed.y+px(4),px(50),px(24)),p.dim,&f.small,INLINE|DT_RIGHT);
        let pos=box_at(a.detail.x+px(14),a.detail.y+px(5),a.toggle.x-a.detail.x-px(16),px(26));
        draw::text(dc,l::event_details(),pos,p.text,&f.strong,INLINE);
        if a.summary.h>0 && let Some(idx)=super::selection() {
            EVENTS.with_borrow(|items| {
                let Some(ev)=items.get(idx) else {return;};
                let r=a.summary;
                let pad=px(3); let x=r.x+pad; let width=r.w-2*pad;
                let (color,glyph)=severity(&ev.severity);
                let tag=box_at(x,r.y+px(5),px(30),px(30));
                draw::round(dc,&tag,px(14),mix(p.card(),color,0.13),None);
                draw::text(dc,glyph,tag,color,&f.icon,INLINE|DT_CENTER);
                draw::text(dc,&ev.provider,box_at(x+px(40),r.y+px(4),width-px(40),px(32)),p.text,&f.display,INLINE);
                let line=format!("{}  ·  #{}  ·  {}",level(&ev.severity),ev.id,ev.when);
                draw::text(dc,&line,box_at(x,r.y+px(40),width,px(26)),p.dim,&f.small,INLINE);
                draw::fill(dc,&box_at(x,r.y+r.h-1,width,1),mix(p.card(),p.line,0.62));
            });
        }
        if n==0 {
            draw::text(dc,l::no_matching_events(),rect(a.list),p.dim,&f.body,INLINE|DT_CENTER);
        }
    });
}

fn severity(key:&str)->(u32,&'static str){
    let p=pal();
    let (raw,glyph)=match key {
        "1" | "2" => (0x4144dd,"\u{EA39}"), "3"=>(0x1184c6,"\u{E7BA}"),
        "5"=>(p.dim,"\u{E8A5}"), _=>(p.accent,"\u{E946}"),
    };
    (p.readable(raw),glyph)
}

pub(super) fn row(d:&DRAWITEMSTRUCT) {
    let p=pal(); let dc=d.hDC; let r=d.rcItem;
    draw::fill(dc,&r,p.card());
    let Some(index)=ROWS.with_borrow(|v|v.get(d.itemID as usize).copied()) else {return;};
    EVENTS.with_borrow(|items|{
        let Some(e)=items.get(index) else {return;};
        let selected=d.itemState & ODS_SELECTED !=0;
        let line=RECT{top:r.top+px(1),bottom:r.bottom-px(1),..r};
        let back=if selected {mix(p.card(),p.accent,0.14)} else {p.card()};
        if selected { draw::round(dc,&line,px(12),back,None); }
        let (ink,glyph)=severity(&e.severity);
        let size=px(29); let icon=box_at(r.left+px(8),(r.top+r.bottom-size)/2,size,size);
        draw::round(dc,&icon,px(12),mix(back,ink,0.13),None);
        let (time,date)=e.when.rsplit_once(' ').map(|(date,clock)|(clock,date)).unwrap_or((&e.when,""));
        let timespace=if r.right-r.left>px(290){px(87)}else{px(64)};
        let x=r.left+px(46); let w=r.right-timespace-px(20)-x;
        let meta=format!("{}  ·  #{}",level(&e.severity),e.id);
        let source=if e.provider.is_empty(){&e.id}else{&e.provider};
        fonts(|f| {
            draw::text(dc,glyph,icon,ink,&f.icon,INLINE|DT_CENTER);
            draw::text(dc,source,box_at(x,r.top+px(3),w,px(21)),p.text,&f.strong,INLINE);
            draw::text(dc,&meta,box_at(x,r.top+px(23),w,px(19)),p.dim,&f.small,INLINE);
            let col=r.right-timespace-px(16);
            draw::text(dc,time,box_at(col,r.top+px(3),timespace,px(21)),p.text,&f.body,INLINE|DT_RIGHT);
            draw::text(dc,date,box_at(col,r.top+px(23),timespace,px(19)),p.dim,&f.small,INLINE|DT_RIGHT);
        });
        if d.itemState & ODS_FOCUS!=0 && d.itemState & ODS_NOFOCUSRECT==0 {
            unsafe{DrawFocusRect(dc,&line);}
        }
    });
}

fn outline_control(h:HWND,dc:HDC,combo:bool) {
    let (cx,cy)=client(h); let p=pal(); let r=box_at(0,0,cx,cy);
    let focus=unsafe{GetFocus()}==h;
    let enabled=unsafe{IsWindowEnabled(h)}!=0;
    let back=if combo {p.bg}else{p.card()};
    draw::fill(dc,&r,back);
    let rect=if combo{r}else{ RECT{left:px(2),top:px(1),right:cx-px(2),bottom:cy-px(1)} };
    let hot=if combo { send(h,CB_GETDROPPEDSTATE,0,0)!=0 }else{send(h,BM_GETSTATE,0,0)&(BST_PUSHED as isize)!=0};
    draw::round(dc,&rect,px(12),if hot{p.active}else if combo{p.card()}else{mix(p.card(),p.text,0.045)},
        Some(if focus{p.accent}else{p.line}));
    let s=text(h);
    fonts(|f|{
        if combo{
            draw::text(dc,&s,box_at(px(12),0,cx-px(45),cy),p.text,&f.body,INLINE);
            draw::text(dc,"\u{E70D}",box_at(cx-px(30),0,px(24),cy),p.dim,&f.icon,INLINE|DT_CENTER);
        }else{
            draw::text(dc,&s,r,if enabled{p.text}else{p.dim},&f.small,INLINE|DT_CENTER);
        }
    });
}

pub(super) fn attach(h:HWND) {
    unsafe {
        SetWindowSubclass(h,Some(colours),36,0);
        for n in [0,3,4,1,6,5,2] { SetWindowSubclass(ctl_h(n),Some(keys),37,n); }
    }
}

unsafe extern "system" fn colours(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT {
    if matches!(msg,WM_CTLCOLOREDIT|WM_CTLCOLORSTATIC|WM_CTLCOLORLISTBOX)
            && [1,2,4].iter().any(|&n| ctl_h(n)==lp as HWND) {
        let dc=wp as HDC;let p=pal();unsafe{
            SetTextColor(dc,p.text);SetBkColor(dc,p.card());SetDCBrushColor(dc,p.card());
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
    }
    unsafe{DefSubclassProc(h,msg,wp,lp)}
}

fn advance(h:HWND,back:bool) {
    let order=[0,3,4,1,6,5,2];
    let start=order.iter().position(|&n|ctl_h(n)==h).unwrap_or(0);
    for step in 1..=order.len(){
        let index=if back {start+order.len()-step}else{start+step};
        let dest=ctl_h(order[index%order.len()]);
        if unsafe{GetWindowLongW(dest,GWL_STYLE)} as u32 & WS_VISIBLE !=0 && unsafe{IsWindowEnabled(dest)}!=0{
            unsafe{SetFocus(dest);}break;
        }
    }
}

unsafe extern "system" fn keys(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,n:usize)->LRESULT {
    let drawn=matches!(n,0|3|5|6);
    match msg{
        // Keep the native accessible cue and native Edit painting/caret. The
        // themed Windows cue itself can be unreadably dim in dark palettes.
        WM_PAINT | WM_PRINT | WM_PRINTCLIENT if n==4 && unsafe{GetWindowTextLengthW(h)}==0 && unsafe{GetFocus()}!=h => {
            let result=unsafe{DefSubclassProc(h,msg,wp,lp)};
            let dc=if msg==WM_PAINT {unsafe{GetDC(h)}}else{wp as HDC};
            if !dc.is_null() {
                let (cx,cy)=client(h); let r=box_at(0,0,cx,cy);let p=pal();
                draw::fill(dc,&r,p.card());
                fonts(|f| draw::text(dc,crate::utility_labels::search_events_hint(),r,p.dim,&f.small,INLINE));
                if msg==WM_PAINT {unsafe{ReleaseDC(h,dc);}}
            }
            return result;
        }
        WM_KEYDOWN if wp==VK_TAB as usize => {
            if matches!(n,0|3) {send(h,CB_SHOWDROPDOWN,0,0);}
            advance(h,unsafe{GetKeyState(VK_SHIFT as i32)}<0); return 0;
        }
        WM_CHAR if wp==VK_TAB as usize=>return 0,
        WM_KEYDOWN if matches!(n,5|6) && wp==VK_RETURN as usize=>{
            send(h,BM_CLICK,0,0); return 0;
        }
        WM_CHAR if matches!(n,5|6) && wp==VK_RETURN as usize=>return 0,
        WM_KEYDOWN if n==2 && wp==0x41 && unsafe{GetKeyState(VK_CONTROL as i32)}<0=>{
            send(h,EM_SETSEL,0,-1);return 0;
        }
        WM_CHAR if n==2 && wp==1 =>return 0,
        WM_PAINT if drawn=>{
            let mut ps:PAINTSTRUCT=unsafe{std::mem::zeroed()}; let dc=unsafe{BeginPaint(h,&mut ps)};
            outline_control(h,dc,matches!(n,0|3));unsafe{EndPaint(h,&ps);}return 0;
        }
        WM_PRINTCLIENT | WM_PRINT if drawn=> {outline_control(h,wp as HDC,matches!(n,0|3));return 0;}
        WM_SETFOCUS|WM_KILLFOCUS=>{
            let result=unsafe{DefSubclassProc(h,msg,wp,lp)};
            unsafe{InvalidateRect(h,null(),0);if n==4{InvalidateRect(GetParent(h),null(),0);}} return result;
        }
        _=>{}
    }
    unsafe{DefSubclassProc(h,msg,wp,lp)}
}
