//! Appearance controls for the Personalization page. Real Win32 radio buttons retain their
//! accessible name, checked state and default action; only their faces are project-drawn.
use super::*;
use std::cell::Cell;
use winrust_common::style::{self as st, Appearance, AppearanceMode};

const COLORS: [u32;8] = [
    st::rgb(0,120,212), st::rgb(75,84,210), st::rgb(137,72,202), st::rgb(189,63,130),
    st::rgb(202,83,56), st::rgb(194,129,35), st::rgb(46,137,90), st::rgb(0,134,142)
];
const SYSTEM: usize = 10;
const CUSTOM: usize = 11;
const COUNT: usize = 12;
const BASE: i32 = 0x3210;

pub(super) fn rows() -> Vec<Row> {
    vec![
        Row::Header(t!("Цветовой режим", "Color mode", ja:"カラーモード", pt:"Modo de cor", zh:"颜色模式", es:"Modo de color", de:"Farbmodus", fr:"Mode de couleur", tr:"Renk modu", tw:"色彩模式", ko:"색 모드", cs:"Barevný režim").into()),
        Row::AppearanceControls(0), Row::AppearanceControls(1),
        Row::Header(accent_label().into()),
        Row::AppearanceControls(2), Row::AppearanceControls(3)
    ]
}

fn accent_label() -> &'static str {
    t!("Цвет акцента","Accent color",ja:"アクセント カラー",pt:"Cor de destaque",zh:"强调色",es:"Color de énfasis",de:"Akzentfarbe",fr:"Couleur d’accentuation",tr:"Vurgu rengi",tw:"輔色",ko:"강조 색",cs:"Barva zvýraznění")
}

fn label(id:usize) -> &'static str {
    match id {
        0 => t!("Светлый","Light",ja:"ライト",pt:"Claro",zh:"浅色",es:"Claro",de:"Hell",fr:"Clair",tr:"Açık",tw:"淺色",ko:"밝게",cs:"Světlý", ar: "فاتح", uk: "Світлий", pl: "Jasny"),
        1 => t!("Тёмный","Dark",ja:"ダーク",pt:"Escuro",zh:"深色",es:"Oscuro",de:"Dunkel",fr:"Sombre",tr:"Koyu",tw:"深色",ko:"어둡게",cs:"Tmavý", ar: "داكن", uk: "Темний", pl: "Ciemny"),
        2 => t!("Синий","Blue",ja:"ブルー",pt:"Azul",zh:"蓝色",es:"Azul",de:"Blau",fr:"Bleu",tr:"Mavi",tw:"藍色",ko:"파랑",cs:"Modrá"),
        3 => t!("Индиго","Indigo",ja:"インディゴ",pt:"Índigo",zh:"靛蓝",es:"Índigo",de:"Indigo",fr:"Indigo",tr:"Çivit",tw:"靛藍",ko:"남색",cs:"Indigová"),
        4 => t!("Фиолетовый","Violet",ja:"バイオレット",pt:"Violeta",zh:"紫色",es:"Violeta",de:"Violett",fr:"Violet",tr:"Mor",tw:"紫色",ko:"보라",cs:"Fialová"),
        5 => t!("Ягодный","Berry",ja:"ベリー",pt:"Framboesa",zh:"莓红",es:"Frambuesa",de:"Beere",fr:"Framboise",tr:"Böğürtlen",tw:"莓紅",ko:"베리",cs:"Malinová"),
        6 => t!("Коралловый","Coral",ja:"コーラル",pt:"Coral",zh:"珊瑚色",es:"Coral",de:"Koralle",fr:"Corail",tr:"Mercan",tw:"珊瑚色",ko:"산호색",cs:"Korálová"),
        7 => t!("Янтарный","Amber",ja:"アンバー",pt:"Âmbar",zh:"琥珀色",es:"Ámbar",de:"Bernstein",fr:"Ambre",tr:"Kehribar",tw:"琥珀色",ko:"호박색",cs:"Jantarová"),
        8 => t!("Зелёный","Green",ja:"グリーン",pt:"Verde",zh:"绿色",es:"Verde",de:"Grün",fr:"Vert",tr:"Yeşil",tw:"綠色",ko:"초록",cs:"Zelená"),
        9 => t!("Бирюзовый","Teal",ja:"ティール",pt:"Verde-azulado",zh:"青绿",es:"Verde azulado",de:"Petrol",fr:"Bleu sarcelle",tr:"Deniz yeşili",tw:"藍綠色",ko:"청록",cs:"Tyrkysová"),
        SYSTEM => t!("Цвет Windows","Windows color",ja:"Windows の色",pt:"Cor do Windows",zh:"Windows 颜色",es:"Color de Windows",de:"Windows-Farbe",fr:"Couleur Windows",tr:"Windows rengi",tw:"Windows 色彩",ko:"Windows 색",cs:"Barva Windows"),
        CUSTOM => t!("Другой цвет…","Custom color…",ja:"色を選ぶ…",pt:"Outra cor…",zh:"自定义颜色…",es:"Otro color…",de:"Eigene Farbe…",fr:"Autre couleur…",tr:"Özel renk…",tw:"自訂色彩…",ko:"사용자 지정 색…",cs:"Vlastní barva…"),
        _ => accent_label(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ChoiceState { pub light: bool, pub saved: Option<u32>, pub raw: u32 }
impl ChoiceState {
    fn read() -> Self {
        Self { light:st::style().light(), saved:st::editor_appearance().accent, raw:st::effective_accent() }
    }
    fn checked(self, id: usize) -> bool {
        match id {0=>self.light,1=>!self.light,2..SYSTEM=>self.saved==Some(COLORS[id-2]),
            SYSTEM=>self.saved.is_none(),CUSTOM=>self.saved.is_some_and(|v| !COLORS.contains(&v)),_=>false}
    }
}

fn next(current:Appearance, id:usize, picked:Option<u32>) -> Option<Appearance> {
    match id {
        0 | 1 => Some(Appearance {mode:if id==0 {AppearanceMode::Light} else {AppearanceMode::Dark}, ..current}),
        2..SYSTEM => Some(Appearance {accent:Some(COLORS[id-2]), ..current}),
        SYSTEM => Some(Appearance{accent:None, ..current}),
        CUSTOM => Some(Appearance{accent:Some(picked?), ..current}),
        _ => None,
    }
}
unsafe fn pick(hwnd:HWND, color:u32) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut custom = [0xffffff;16];
    let mut cc = CHOOSECOLORW { lStructSize:size_of::<CHOOSECOLORW>() as u32, hwndOwner:hwnd, rgbResult:color,
        lpCustColors:custom.as_mut_ptr(), Flags:CC_FULLOPEN|CC_RGBINIT,..Default::default()};
    (unsafe {ChooseColorW(&mut cc)} != 0).then_some(cc.rgbResult)
}
pub(super) unsafe fn activate(hwnd:HWND,id:usize) {
    unsafe { activate_with(hwnd,id,st::try_set_appearance) }
}
unsafe fn activate_with(hwnd:HWND,id:usize,publish:impl FnOnce(Appearance)->std::io::Result<()>) {
    let current=st::editor_appearance();
    let picked=if id==CUSTOM {unsafe{pick(hwnd,st::effective_accent())}} else {None};
    if let Some(result)=commit(current,id,picked,publish) {
        match result {
            Ok(())=> {draw::invalidate_appearance();unsafe{InvalidateRect(hwnd,null(),0);}},
            Err(e)=>note(tf!("Не удалось сохранить оформление: {}","Could not save appearance: {}", ja:"外観を保存できませんでした: {}", pt:"Não foi possível salvar a aparência: {}", zh:"无法保存外观：{}", es:"No se pudo guardar la apariencia: {}", de:"Darstellung konnte nicht gespeichert werden: {}", fr:"Impossible d’enregistrer l’apparence : {}", tr:"Görünüm kaydedilemedi: {}", tw:"無法儲存外觀：{}", ko:"모양을 저장할 수 없습니다: {}", cs:"Vzhled se nepodařilo uložit: {}", e)),
        }
    }
}

/// The window's click path saves the new choice immediately; cancelled/custom and unchanged choices never write.
fn commit<T>(current:Appearance,id:usize,picked:Option<u32>,publish:impl FnOnce(Appearance)->T) -> Option<T> {
    next(current,id,picked).filter(|v| *v!=current).map(publish)
}

/// Rectangle in the scrolling content column; top is the top of the first mode slot.
pub(super) fn layout(id:usize,left:i32,right:i32,top:i32,dpi:i32)->RECT {
    let p=|v:i32|v*dpi.max(1)/96;
    let (n,idx,row,span) = match id {0|1=>(2,id,0,2),2..SYSTEM=>(8,id-2,3,1),_=>(2,id-SYSTEM,4,1)};
    let gap=if n==8 {p(6)} else {p(10)};
    let l=left+p(12); let w=(right-left-2*p(12)-(n-1)*gap).max(0);
    let i=idx as i32;
    RECT{left:l+i*gap+w*i/n,right:l+i*gap+w*(i+1)/n, top:top+p(row*ROW_H+6),bottom:top+p((row+span)*ROW_H-6)}
}

fn caption(id:usize,state:ChoiceState) -> String {
    if (2..SYSTEM).contains(&id) {format!("{}, {} ({})", accent_label(), label(id), st::format_accent(COLORS[id-2]))}
    else if id==CUSTOM && state.checked(CUSTOM) {format!("{} {}", label(id), st::format_accent(state.raw))}
    else {label(id).into()}
}

pub(super) unsafe fn paint_choice(dc:HDC,r:RECT,id:usize,dpi:i32,fonts:[isize;3],t:&Theme,state:ChoiceState,focused:bool,hot:bool) {
    let [body,small,icon] = fonts;
    let p=|v:i32|v*dpi.max(1)/96;
    let inset=|r:RECT,n:i32|RECT{left:r.left+n,top:r.top+n,right:r.right-n,bottom:r.bottom-n};
    let selected=state.checked(id);
    let rect=|left,top,right,bottom|RECT{left,top,right,bottom};
    unsafe {
        shape(dc,r,t.card,0);
        let border=if focused {t.fg} else if selected {t.accent} else if hot {t.dim} else {t.sep};
        let panel=if selected {mix(t.card,t.accent,0.10)} else if hot {t.hover} else {t.side};
        shape(dc,r,border,p(16));
        let inner=inset(r,if selected || focused {p(2).max(1)} else {p(1).max(1)});
        shape(dc,inner,panel,p(14));
        if id<2 {
            let pal=st::tonal_palette(id==0,state.raw);
            let view=rect(r.left+p(9),r.top+p(8),r.right-p(9),r.bottom-p(30));
            // A real two-pane window in miniature: toolbar, navigation and selected row.
            shape(dc,view,pal.bg,p(10));
            let nav=(view.right-view.left)/4;
            let sidebar=rect(view.left+p(4),view.top+p(4),view.left+nav,view.bottom-p(4));
            shape(dc,sidebar,pal.card(),p(6));
            for i in 0..3 {
                let y=sidebar.top+p(4+i*8);
                shape(dc,rect(sidebar.left+p(4),y,sidebar.right-p(6+i*2),y+p(3)),if i==0 {pal.accent}else{pal.line},p(3));
            }
            let x=sidebar.right+p(8);
            shape(dc,rect(x,view.top+p(7),x+(view.right-x)/2,view.top+p(10)),pal.text,p(3));
            shape(dc,rect(x,view.top+p(16),view.right-p(7),view.top+p(28)),pal.active,p(5));
            shape(dc,rect(x+p(3),view.top+p(19),x+p(5),view.top+p(25)),pal.accent,p(2));
            let cap=rect(r.left+p(12),view.bottom+p(1),r.right-p(10),r.bottom-p(3));
            text(dc,body,label(id),RECT{right:cap.right-p(18),..cap},t.fg,DT_LEFT);
            if selected {text(dc,icon,"\u{E73E}",cap,t.accent,DT_RIGHT);}
        } else if id<SYSTEM {
            let sw=inset(r,p(5));
            let c=COLORS[id-2];shape(dc,sw,c,p(9));
            if selected {
                // An opaque badge avoids white-on-yellow or black-on-violet checks.
                let cx=(sw.left+sw.right)/2;let cy=(sw.top+sw.bottom)/2;let d=p(8).min((sw.right-sw.left)/2);
                let badge=rect(cx-d,cy-d,cx+d,cy+d);
                shape(dc,badge,t.fg,d*2);text(dc,icon,"\u{E73E}",badge,t.bg,DT_CENTER);
            }
        } else {
            let cap=inset(r,p(8)); let sw=p(15).min((cap.right-cap.left)/5);
            let cy=(cap.bottom+cap.top)/2;
            let circle=rect(cap.left,cy-sw/2,cap.left+sw,cy+(sw+1)/2);
            if id==SYSTEM {shape(dc,circle,t.fg,sw);shape(dc,inset(circle,p(2)),st::system_accent(),sw);}
            else if selected {shape(dc,circle,t.fg,sw);shape(dc,inset(circle,p(2)),state.raw,sw);}
            else {text(dc,icon,"\u{E790}",RECT{right:cap.left+p(22),..cap},t.dim,DT_LEFT);}
            let room=cap.right-cap.left;
            // Keep the localized command readable before showing the raw HEX value.
            let hex=st::format_accent(state.raw);
            let can_hex=id==CUSTOM && selected && room>p(220);
            let extra=if can_hex {p(66)} else {0};
            text(dc,body,label(id),RECT{left:cap.left+sw+p(6),right:cap.right-extra-p(16),..cap},t.fg,DT_LEFT);
            if can_hex {text(dc,small,&hex,RECT{right:cap.right-p(18),..cap},t.dim,DT_RIGHT);}
            if selected {text(dc,icon,"\u{E73E}",cap,t.accent,DT_RIGHT);}
        }
    }
}

mod native;
pub(super) use native::{sync_controls,command,focus};

pub(super) unsafe fn shortcut(hwnd: HWND,key: u16) -> bool {
    if !matches!(key,0x4d | 0x4b) || !APP.with_borrow(|a|!a.home&&a.page==PERSONAL_PAGE&&a.pending==0&&a.prompt.is_none()&&a.pick.is_none()) {
        return false
    }
    let state=ChoiceState::read();
    let id=if key==0x4d {usize::from(!state.light)} else {CUSTOM};
    unsafe {gallery::focus_appearance(hwnd,id);}
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_and_accent_are_independent_and_cancelling_custom_writes_nothing() {
        let a=Appearance{mode:AppearanceMode::Dark,accent:Some(0)};
        assert_eq!(next(a,0,None),Some(Appearance{mode:AppearanceMode::Light,..a}));
        assert_eq!(next(a,CUSTOM,None),None);
        assert_eq!(next(a,CUSTOM,Some(0xffffff)),Some(Appearance{accent:Some(0xffffff),..a}));
        assert_eq!(next(a,SYSTEM,None),Some(Appearance{accent:None,..a}));
        assert_eq!(next(a,2,None).unwrap().accent,Some(st::rgb(0,120,212)));
    }
    #[test]
    fn a_click_commits_exactly_once_without_a_second_apply_and_noop_never_publishes() {
        let current=Appearance{mode:AppearanceMode::Dark,accent:Some(0xffffff)};
        let published=Cell::new(None);
        assert_eq!(commit(current,0,None,|v|published.replace(Some(v))),Some(None));
        assert_eq!(published.get(),Some(Appearance{mode:AppearanceMode::Light,..current}));
        assert!(commit(current,1,None,|_|panic!("same selection should not be written")).is_none());
        assert!(commit(current,CUSTOM,None,|_|panic!("cancelled picker should not write")).is_none());
    }
    #[test]
    fn gaps_do_not_hit_adjacent_targets_and_all_swatches_fit() {
        for dpi in [96,120,144,192] {
            for width in [320,760] {
                let scale=|v|v*dpi/96; let r=|i|layout(i,scale(16),scale(width+16),0,dpi);
                for group in [0..2,2..10,10..12] {
                    for i in group.clone() {let b=r(i);assert!(b.right<=scale(width+16)&&b.right-b.left>=scale(24));assert!(b.bottom-b.top>=scale(40));}
                    for i in group.start+1..group.end {assert!(r(i-1).right<r(i).left);}
                }
            }
        }
    }
    #[test]
    fn accessible_check_states_are_exclusive_in_each_group() {
        for col in [None,Some(COLORS[4]),Some(0),Some(0xffffff)] {
            let state=ChoiceState{light:true,saved:col,raw:col.unwrap_or(0x854822)};
            assert_eq!((0..2).filter(|i|state.checked(*i)).count(),1);
            assert_eq!((2..COUNT).filter(|i|state.checked(*i)).count(),1);
        }
    }
}

#[cfg(test)]
mod live_delivery;
