//! Native calculator presentation. The readout remains an edit, the keypad buttons
//! remain real buttons, and the ledger is a string-backed, keyboard-accessible list.
use super::*;
use crate::{anim::mix, draw};
use draw::Font;
use windows_sys::Win32::Graphics::Gdi::{self as gdi, HDC, DT_SINGLELINE, DT_VCENTER, DT_END_ELLIPSIS, DT_RIGHT, DT_LEFT, DT_CENTER, DT_TOP, DT_WORDBREAK};
use winrust_common::style::{self, pal};

pub(super) const MODE_PICKER: usize = 14;
const ROW: i32 = 51;
type R = RECT;

struct Type {
    readout: Font,
    digit: Font,
    function: Font,
    body: Font,
    heading: Font,
    value: Font,
}
thread_local! {
    static HOT: Cell<isize> = const { Cell::new(0) };
    static TYPE: Type = Type {
        readout: Font::new("Segoe UI", 29, 600),
        digit: Font::new("Segoe UI", 15, 550),
        function: Font::new("Segoe UI", 11, 500),
        body: Font::new("Segoe UI", 10, 400),
        heading: Font::new("Segoe UI", 13, 600),
        value: Font::new("Segoe UI", 13, 600),
    };
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> R {
    R { left:x, top:y, right:x + w.max(0), bottom:y + h.max(0) }
}
fn width(r:R)->i32 { r.right-r.left }
fn move_to(id:usize, r:R) { place(item(id),r.left,r.top,width(r),r.bottom-r.top); }
fn redraw(h:HWND) { unsafe { gdi::InvalidateRect(h,std::ptr::null(),0); } }

pub(super) fn mode_name(mode:Mode)-> &'static str {
    use crate::utility_labels as labels;
    match mode {
        Mode::Standard => labels::standard(),
        Mode::Scientific => labels::scientific(),
        Mode::Programmer => labels::programmer(),
        Mode::Converter => labels::converter(),
    }
}
pub(super) fn key_label(key:&str)->&str {
    match key.trim() { "*" => "×", "/" => "÷", "-" => "−", "sqrt" => "√", "^" => "xʸ", "asin" => "sin⁻¹", "acos" => "cos⁻¹", "atan" => "tan⁻¹", k=>k }
}
pub(super) fn init_controls(h:HWND, edit:HWND, result:HWND) {
    TYPE.with(|f| {
        send(edit,WM_SETFONT,f.readout.0 as usize,1);
        send(result,WM_SETFONT,f.readout.0 as usize,1);
    });
    unsafe {windows_sys::Win32::UI::Shell::SetWindowSubclass(edit,Some(empty_readout),0x4345,0);}
    send(item(HISTORY), LB_SETITEMHEIGHT, 0, px(ROW) as isize);
    ctl(h,"BUTTON",mode_name(Mode::Standard),WS_TABSTOP | BS_OWNERDRAW as u32,0,MODE_PICKER);
    for id in std::iter::once(MODE_PICKER).chain(KEY0..KEY0+BASE.len()+MEMORY.len()) {
        watch_hover(item(id));
    }
}

pub(super) fn watch_hover(button: HWND) {
    unsafe { windows_sys::Win32::UI::Shell::SetWindowSubclass(button, Some(hover_hook), 0x4341, 0); }
}

// An empty reading is a theme-contrasted zero, without inserting a character
// into the editable expression or changing native selection/clipboard semantics.
unsafe extern "system" fn empty_readout(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT{
    let result=unsafe{windows_sys::Win32::UI::Shell::DefSubclassProc(h,msg,wp,lp)};
    if matches!(msg,WM_PAINT|WM_PRINT|WM_PRINTCLIENT) && unsafe{GetWindowTextLengthW(h)}==0 {
        let dc=if msg==WM_PAINT{unsafe{gdi::GetDC(h)}}else{wp as HDC};
        if !dc.is_null(){
            let (width,height)=client(h);
            let p=pal();
            TYPE.with(|f|draw::text(dc,"0",rect(0,0,width-px(5),height),mix(p.text,p.bg,0.25),&f.readout,DT_SINGLELINE|DT_RIGHT|DT_VCENTER));
            if msg==WM_PAINT{unsafe{gdi::ReleaseDC(h,dc);}}
        }
    }
    result
}

unsafe extern "system" fn hover_hook(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT {
    match msg {
        WM_MOUSEMOVE if HOT.get()!=h as isize => { HOT.set(h as isize);draw::track_leave(h);redraw(h); }
        WM_MOUSELEAVE if HOT.get()==h as isize => {HOT.set(0);redraw(h);}
        WM_NCDESTROY if HOT.get()==h as isize => HOT.set(0),
        _ => {}
    }
    unsafe{windows_sys::Win32::UI::Shell::DefSubclassProc(h,msg,wp,lp)}
}

/// At large sizes the ledger is a dedicated right rail. A compact window
/// keeps history visible below the keypad; both layouts use the same native list.
struct Geometry { mode:R, expression:R, field:R, bases:R, keys:R, ledger:R, list:R, wide:bool }
fn geometry(h:HWND)->Geometry {
    let (cx,cy)=client(h);
    geometry_for(cx, cy, MODE.get(), px)
}

fn geometry_for(cx:i32,cy:i32,mode:Mode,px:impl Fn(i32)->i32)->Geometry {
    let wide=cx>=px(620);
    let compact=cy<px(515);
    let margin=px(if compact {10} else {17});
    let gutter=px(if wide {22} else {10});
    let keys_on=mode!=Mode::Converter;
    let side=if wide&&keys_on {(cx*31/100).clamp(px(202),px(345))}else{0};
    let work=(cx-2*margin-if side>0{side+gutter}else{0}).max(1);
    let header_h=px(33);
    let mode_w=(work*55/100).min(px(218));
    let pick=rect(margin,margin,mode_w,header_h);
    let expression=rect(pick.right+px(6),margin,(work-mode_w-px(6)).max(0),header_h);
    let field=rect(margin,margin+header_h+px(1),work,px(49));
    let bases_h=if mode==Mode::Programmer { px(if compact {64}else{74}) }else{0};
    let bases=rect(margin,field.bottom,work,bases_h);
    let start=bases.bottom+px(7);
    let ledger=if wide {
        rect(margin+work+gutter,margin,side,cy-2*margin)
    }else{
        // Do not leave half of a calculation on the bottom edge when docking
        // beneath the keys. Borrow only space that still leaves a usable keypad.
        let head=px(32);
        let row=px(ROW).max(1);
        let preferred=((cy/4-head+row/2)/row).clamp(1,3);
        let room=((cy-margin-start-gutter-px(190)-head)/row).max(1);
        let height=head+row*preferred.min(room);
        rect(margin,cy-margin-height,work,height)
    };
    let list=rect(ledger.left,ledger.top+px(32),width(ledger),ledger.bottom-ledger.top-px(32));
    let bottom=if wide{cy-margin}else{ledger.top-gutter};
    Geometry {mode:pick,expression,field,bases,keys:rect(margin,start,work,bottom-start),ledger,list,wide}
}

pub(super) fn layout(h:HWND) {
    let g=geometry(h);
    move_to(MODE_PICKER,g.mode);move_to(FIELD,g.field); move_to(BASES,g.bases);
    let k=g.keys;let kw=width(k);
    if MODE.get()==Mode::Converter {
        let y=k.top+px(2);
        move_to(CAT,rect(k.left,y,kw,px(215)));
        move_to(FROM,rect(k.left,y+px(44),(kw-px(12))/2,px(200)));
        move_to(TO,rect(k.left+(kw+px(12))/2,y+px(44),(kw-px(12))/2,px(200)));
        move_to(RESULT,rect(k.left,y+px(96),kw,px(53)));
        redraw(h);
        return
    }
    let scientific=matches!(MODE.get(),Mode::Scientific|Mode::Programmer);
    let avail=(k.bottom-k.top).max(1);
    let gap=px(if avail<px(285){3}else{5});
    let memory_h=(avail/10).clamp(px(20),px(32));
    let extra_h=if scientific {(avail/10).clamp(px(22),px(37))}else{0};
    let place_row=|id,n,col,cols,y,ht| {
        let left=k.left+(kw+gap)*col/cols;
        let right=k.left+(kw+gap)*(col+1)/cols-gap;
        move_to(id+n,rect(left,y,right-left,ht));
    };
    for i in 0..4 {
        place_row(KEY0+BASE.len(),i,i as i32,4,k.top,memory_h);
    }
    let mut y=k.top+memory_h+gap;
    if scientific {
        for i in 0..12 {
            place_row(EXTRA0,i,i as i32%6,6,y+(i as i32/6)*(extra_h+gap),extra_h);
        }
        y+=2*(extra_h+gap);
    }
    // Share integer remainders across cells so the final row is aligned exactly.
    let space=(k.bottom-y+gap).max(0);
    for i in 0..24 {
        let row=i as i32/4;
        let t=y+row*space/6;
        place_row(KEY0,i,i as i32%4,4,t,y+(row+1)*space/6-t-gap);
    }
    move_to(HISTORY,g.list);
    redraw(h);
}

pub(super) fn panel(h:HWND,dc:HDC) {
    let g=geometry(h);
    let p=pal();
    let (cx,cy)=client(h);
    draw::fill(dc,&rect(0,0,cx,cy),p.bg);
    let text_format=DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    TYPE.with(|f|{
        LAST.with_borrow(|s| draw::text(dc,s,g.expression,mix(p.text,p.bg,0.28),&f.body,text_format|DT_RIGHT));
        if MODE.get()==Mode::Converter {return}
        let l=g.ledger;
        if g.wide{
            draw::fill(dc,&rect(l.left-px(11),l.top,1,l.bottom-l.top),mix(p.bg,p.text,0.16));
        }else{
            draw::fill(dc,&rect(l.left,l.top-px(1),width(l),1),mix(p.bg,p.text,0.16));
        }
        let head=rect(l.left,l.top,width(l)-px(40),px(31));
        draw::glyph(dc,"\u{E81C}",rect(head.left,head.top,px(18),px(31)),mix(p.text,p.accent,0.20),12);
        draw::text(dc,crate::utility_labels::history(),R{left:head.left+px(26),..head},p.text,&f.heading,text_format|DT_LEFT);
        let count=LINES.with_borrow(Vec::len);
        if count>0 {
            draw::text(dc,&count.to_string(),rect(l.right-px(44),l.top,px(42),px(31)),mix(p.text,p.bg,0.25),&f.body,text_format|DT_RIGHT);
        }else{
            draw::text(dc,crate::utility_labels::no_calculations_yet(),g.list,mix(p.text,p.bg,0.25),&f.body,DT_LEFT|DT_TOP|DT_WORDBREAK);
        }
    });
}
pub(super) fn paint(h:HWND){unsafe {
    let mut ps:gdi::PAINTSTRUCT=std::mem::zeroed();let dc=gdi::BeginPaint(h,&mut ps);
    panel(h,dc);gdi::EndPaint(h,&ps);
}}
pub(super) fn draw_item(d:&DRAWITEMSTRUCT)->bool {
    let id=d.CtlID as usize;let p=pal();
    if d.CtlType==ODT_LISTBOX && id==HISTORY {
        let r=d.rcItem;
        let picked=d.itemState&ODS_SELECTED!=0;
        draw::fill(d.hDC,&r,p.bg);
        if d.itemID==u32::MAX{return true}
        let count=LINES.with_borrow(Vec::len);
        let Some(index)=count.checked_sub(d.itemID as usize+1) else {return true};
        let inset=px(9);
        let top=r.top+px(3);let bottom=r.bottom-px(3);
        if picked{
            draw::round(d.hDC,&R{top,bottom,..r},px(14),mix(p.bg,p.accent,0.19),None);
            draw::round(d.hDC,&rect(r.left+px(1),top+px(7),px(3),(bottom-top-px(14)).max(2)),px(3),p.accent,None);
        }else{
            draw::fill(d.hDC,&rect(r.left+inset,r.bottom-1,width(r)-inset*2,1),mix(p.bg,p.text,0.10));
        }
        let space=R{left:r.left+inset,right:r.right-inset,top,bottom};
        TYPE.with(|f|LINES.with_borrow(|rows|if let Some((expr,val))=rows.get(index) {
            draw::text(d.hDC,expr,R{bottom:top+px(18),..space},mix(p.text,p.bg,0.26),&f.body,DT_SINGLELINE|DT_LEFT|DT_VCENTER|DT_END_ELLIPSIS);
            draw::text(d.hDC,val,R{top:top+px(18),..space},p.text,&f.value,DT_SINGLELINE|DT_LEFT|DT_VCENTER|DT_END_ELLIPSIS);
        }));
        if (d.itemState & (ODS_FOCUS|ODS_NOFOCUSRECT))==ODS_FOCUS { unsafe{gdi::DrawFocusRect(d.hDC,&R{top,bottom,..r});} }
        return true
    }
    if d.CtlType!=ODT_BUTTON || !(id==MODE_PICKER||(KEY0..KEY0+BASE.len()+MEMORY.len()).contains(&id)||(EXTRA0..EXTRA0+12).contains(&id)) {return false}
    let r=d.rcItem;let pressed=d.itemState&ODS_SELECTED!=0;
    let focused=(d.itemState&(ODS_FOCUS|ODS_NOFOCUSRECT))==ODS_FOCUS;
    let light=style::style().light();
    let n=id.checked_sub(KEY0);
    let eq=n==Some(23);
    let digit=n.is_some_and(|i| matches!(i,8..=10|12..=14|16..=18|20..=22));
    let mem=n.is_some_and(|i| (BASE.len()..BASE.len()+4).contains(&i));
    let math=id>=EXTRA0;
    // Raised digits / quiet scientific & memory keys / lightly tinted operators.
    let base=if eq {p.accent}
       else if id==MODE_PICKER||mem{p.bg}
       else if digit{mix(p.bg,0xff_ffff,if light{0.83}else{0.11})}
       else if math{mix(p.bg,p.text,if light{0.047}else{0.050})}
       else{mix(p.bg,p.accent,if light{0.085}else{0.115})};
    let ink=if eq{draw::on(p.accent)} else {p.text};
    let hover=crate::anim::hover(d.hwndItem,HOT.get()==d.hwndItem as isize);
    let color=mix(base,ink,if pressed {0.13}else{hover*0.064});
    draw::fill(d.hDC,&r,p.bg);
    let edge=if focused {Some(p.accent)}else if digit {Some(mix(p.bg,p.text,0.115))}else{None};
    draw::round(d.hDC,&r,px(14),color,edge);
    TYPE.with(|f|{
        if id==MODE_PICKER{
            let badge=rect(r.left,r.top+px(2),px(30),r.bottom-r.top-px(4));
            draw::round(d.hDC,&badge,px(13),mix(p.bg,p.accent,0.17),None);
            draw::glyph(d.hDC,"\u{E8EF}",badge,mix(p.text,p.accent,0.20),13);
            let area=R{left:badge.right+px(8),right:r.right-px(19),..r};
            draw::text(d.hDC,mode_name(MODE.get()),area,ink,&f.heading,DT_LEFT|DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
            draw::glyph(d.hDC,"\u{E70D}",rect(r.right-px(17),r.top,px(15),r.bottom-r.top),ink,8);
        }else{
            let key=if math { if MODE.get()==Mode::Programmer {PROG[id-EXTRA0]}else{SCI[id-EXTRA0]} }
                else if mem {MEMORY[id-KEY0-BASE.len()]}else{BASE[id-KEY0]};
            draw::text(d.hDC,key_label(key),r,if mem{mix(p.text,p.bg,0.20)}else{ink},if digit||eq{&f.digit}else{&f.function},DT_CENTER|DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
        }
    });
    if focused{unsafe{gdi::DrawFocusRect(d.hDC,&R{left:r.left+px(3),top:r.top+px(3),right:r.right-px(3),bottom:r.bottom-px(3)});}}
    true
}
pub(super) fn show_mode_menu(h:HWND) {unsafe{
    let mut r:R=std::mem::zeroed(); GetWindowRect(item(MODE_PICKER),&mut r);
    let menu=CreatePopupMenu();
    if menu.is_null(){return}
    for (i,m) in [Mode::Standard,Mode::Scientific,Mode::Programmer,Mode::Converter].into_iter().enumerate(){
        let row=format!("{}\tCtrl+{}",mode_name(m),i+1);
        AppendMenuW(menu,MF_STRING|if MODE.get()==m{MF_CHECKED}else{0},10+i,w(&row).as_ptr());
    }
    let cmd=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_NONOTIFY,r.left,r.bottom+px(2),0,h,std::ptr::null());
    DestroyMenu(menu);
    if (10..=13).contains(&cmd){send(h,WM_COMMAND,cmd as usize,0);}
}}
pub(super) fn measure(m:&mut MEASUREITEMSTRUCT)->bool{
    if m.CtlType!=ODT_LISTBOX||m.CtlID as usize!=HISTORY{return false}
    m.itemHeight=px(ROW) as u32;true
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn responsive_workspaces_keep_the_readout_and_history_accessible_across_dpi() {
        for dpi in [96,120,144,192] {
            let scale=|v| v*dpi/96;
            for width in [334,384,619,620,688,880,1280] {
                for mode in [Mode::Standard,Mode::Scientific,Mode::Programmer,Mode::Converter] {
                    let min_height=match mode {Mode::Converter=>275,Mode::Programmer=>483,_=>416};
                    for height in [min_height,514,515,640,900] {
                        let (cx,cy)=(scale(width),scale(height));
                        let g=geometry_for(cx,cy,mode,scale);
                        let inside=|r:R| r.left>=0 && r.top>=0 && r.right<=cx && r.bottom<=cy &&
                            r.right>=r.left && r.bottom>=r.top;
                        assert!(inside(g.mode) && inside(g.expression) && inside(g.field) && inside(g.bases));
                        assert!(g.mode.right<=g.expression.left && g.mode.bottom<=g.field.top);
                        assert!(g.field.bottom<=g.keys.top && g.bases.bottom<=g.keys.top);
                        assert_eq!(g.wide,width>=620);
                        if mode==Mode::Converter {
                            // The three combo fields and converted result replace the keypad and history.
                            assert!(g.field.right-g.field.left>=scale(width-34));
                            assert!(g.keys.top+scale(149)<=cy);
                        } else {
                            assert!(inside(g.keys) && inside(g.ledger) && inside(g.list));
                            assert!(g.keys.right-g.keys.left>=scale(280));
                            assert!(g.keys.bottom-g.keys.top>=scale(190));
                            assert!(g.list.top>=g.ledger.top && g.list.bottom<=g.ledger.bottom);
                            assert!(g.list.right-g.list.left>=scale(160) && g.list.bottom-g.list.top>=scale(32));
                            if g.wide {assert!(g.keys.right<g.ledger.left);}
                            else {
                                assert!(g.keys.bottom<g.ledger.top);
                                assert_eq!((g.list.bottom-g.list.top)%scale(ROW),0);
                            }
                        }
                    }
                }
            }
        }
    }
}
