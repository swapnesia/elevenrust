//! An actual click, actual atomic publication and an already-running native peer.
//! Each participant is a separate process with its own synthetic config and memory;
//! the only injected part is the destination of the existing registered message.
use super::*;
use std::{env, fs, io, path::{Path,PathBuf}, process::{Child,Command,Stdio}, time::{Duration,Instant,SystemTime}};
use std::os::windows::process::CommandExt;
use windows_sys::Win32::UI::Shell::{DefSubclassProc,SetWindowSubclass};

const PREFIX: &str="appearance_editor::live_delivery::";
const MARK: &[u8]=b"ElevenRust isolated peer and writer";
const ID: &str="ELEVENRUST_APPEARANCE_TEST_DIR";
const PID: &str="ELEVENRUST_APPEARANCE_PEER_PID";
const VIOLET:u32=COLORS[2];
const BLUE:u32=COLORS[0];
thread_local! {
    static RECEIVE:Cell<u8>=const{Cell::new(0)};
    static PENDING:Cell<bool>=const{Cell::new(false)};
    static LAST_PIXEL:Cell<Option<(bool,u32,u32)>>=const{Cell::new(None)};
    static TARGET:Cell<(isize,u32)>=const{Cell::new((0,0))};
    static ACK:Cell<bool>=const{Cell::new(false)};
}

fn fixture_root()->PathBuf {
    let dir=PathBuf::from(env::var_os(ID).expect("run via click_reaches_open_peer_and_cold_start")).canonicalize().unwrap();
    assert_eq!(fs::read(dir.join("marker")).unwrap(),MARK);
    for var in ["ProgramData","LOCALAPPDATA","APPDATA"] {
        let profile=PathBuf::from(env::var_os(var).unwrap()).canonicalize().unwrap();
        assert!(profile.starts_with(&dir) && profile!=dir);
    }
    dir
}

fn start(dir:&Path,test:&str,pid:u32)->Child {
    let mut c=Command::new(env::current_exe().unwrap());
    c.args([format!("{PREFIX}{test}"),"--exact".into(),"--ignored".into(),"--nocapture".into(),
        "--test-threads=1".into()]).env(ID,dir).env(PID,pid.to_string()).env_remove("WINRUST_STYLE")
        .creation_flags(0x08000000 /* CREATE_NO_WINDOW */)
        .stdout(Stdio::piped()).stderr(Stdio::piped());
    for var in ["ProgramData","LOCALAPPDATA","APPDATA"] {c.env(var,dir.join(var));}
    c.spawn().unwrap()
}
fn finish(mut child:Child, what:&str) {
    let deadline=Instant::now()+Duration::from_secs(20);
    while Instant::now()<deadline && child.try_wait().unwrap().is_none(){std::thread::sleep(Duration::from_millis(20));}
    if child.try_wait().unwrap().is_none() {let _=child.kill();}
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{what}: {}\n{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));
}

#[test]
fn click_reaches_open_peer_and_cold_start() {
    let unique=SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
    let dir=env::temp_dir().join(format!("elevenrust-appearance-ipc-{}-{unique}",std::process::id()));
    fs::create_dir(&dir).unwrap();
    for v in ["ProgramData","LOCALAPPDATA","APPDATA"] {fs::create_dir_all(dir.join(v).join("WinRust")).unwrap();}
    fs::write(dir.join("marker"),MARK).unwrap();
    fs::write(dir.join("LOCALAPPDATA/WinRust/appearance.txt"),"mode=light\naccent=#0078D4\n").unwrap();
    let peer=start(&dir,"peer_child",0);
    let deadline=Instant::now()+Duration::from_secs(8);
    while !dir.join("ready").is_file() && Instant::now()<deadline {std::thread::sleep(Duration::from_millis(10));}
    let sender=start(&dir,"sender_child",peer.id());
    finish(sender,"Settings click");finish(peer,"already-open peer");
    finish(start(&dir,"cold_child",0),"cold launch");
    assert_eq!(fs::read_to_string(dir.join("LOCALAPPDATA/WinRust/appearance.txt")).unwrap(),"mode=dark\naccent=#8948CA\n");
    fs::remove_dir_all(&dir).unwrap();
}

unsafe fn window(caption:&str)->HWND {
    unsafe{CreateWindowExW(0,wide("STATIC").as_ptr(),wide(caption).as_ptr(),0,0,0,820,620,null_mut(),null_mut(),null_mut(),null())}
}

unsafe fn paint_peer(hwnd:HWND)->Option<(bool,u32,u32)> {
    unsafe {
        let mut ps=std::mem::zeroed();let dc=BeginPaint(hwnd,&mut ps);let mem=CreateCompatibleDC(dc);
        let bmp=CreateCompatibleBitmap(dc,4,4);let prev=SelectObject(mem,bmp);
        let brush=CreateSolidBrush(theme().bg);
        FillRect(mem,&RECT{left:0,top:0,right:4,bottom:4},brush);GdiFlush();
        let pixel=GetPixel(mem,1,1);
        DeleteObject(brush);SelectObject(mem,prev);DeleteObject(bmp);DeleteDC(mem);EndPaint(hwnd,&ps);
        (pixel!=0xffff_ffff).then(||(st::style().light(),st::effective_accent(),pixel))
    }
}
unsafe extern "system" fn consumer(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT {
    unsafe{
        if st::is_saved_change(msg,wp,lp) {
            let n=RECEIVE.get();
            st::reload();
            LAST_PIXEL.set(None);PENDING.set(true);
            InvalidateRect(hwnd,null(),0);
            // A hidden window isn't scheduled for screen presentation. Exercise its real WM_PAINT
            // synchronously into a memory DC with the reloaded state, without showing a desktop window.
            SendMessageW(hwnd,WM_PAINT,0,0);
            let raw=if n==0{BLUE}else{VIOLET};
            let pass=LAST_PIXEL.get()==Some((false,raw,st::tonal_palette(false,raw).bg));
            RECEIVE.set(n+1);if n==1{PostQuitMessage(0);}
            return isize::from(pass)
        }
        if msg==WM_PAINT && PENDING.replace(false) {LAST_PIXEL.set(paint_peer(hwnd));return 0}
        DefSubclassProc(hwnd,msg,wp,lp)
    }
}

#[test]
#[ignore="isolated child; invoke click_reaches_open_peer_and_cold_start"]
fn peer_child() {
    if env::var_os(ID).is_none() {return} // not launched by the fixture coordinator
    let dir=fixture_root();assert_eq!((st::style().light(),st::effective_accent()),(true,BLUE));
    unsafe{
        let hwnd=window("ElevenRust fixture peer");
        assert!(!hwnd.is_null());assert_ne!(SetWindowSubclass(hwnd,Some(consumer),1,0),0);
        fs::write(dir.join("ready.new"),format!("{}",hwnd as isize)).unwrap();
        fs::rename(dir.join("ready.new"),dir.join("ready")).unwrap();
        let mut msg=std::mem::zeroed();
        let deadline=Instant::now()+Duration::from_secs(12);
        while RECEIVE.get()<2 && Instant::now()<deadline {
            while PeekMessageW(&mut msg,null_mut(),0,0,PM_REMOVE)!=0 {
                if msg.message==WM_QUIT {break}
                TranslateMessage(&msg);DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        DestroyWindow(hwnd);assert_eq!(RECEIVE.get(),2);
    }
}

fn write_and_notify(value:Appearance)->io::Result<()> {
    st::try_set_appearance_notifying(value,||unsafe{
        let (raw,pid)=TARGET.get();let hwnd=raw as HWND;
        let mut actual=0;let mut answer=0;
        // Bind the handle to this specifically spawned peer process. A stale/recycled HWND
        // cannot redirect the test to another application, and HWND_BROADCAST is never used.
        if !hwnd.is_null() && hwnd!=HWND_BROADCAST && pid!=0 && GetWindowThreadProcessId(hwnd,&mut actual)!=0 && actual==pid {
            ACK.set(SendMessageTimeoutW(hwnd,st::msg(),0,0,SMTO_ABORTIFHUNG,2000,&mut answer)!=0 && answer==1);
        }
    })
}
unsafe extern "system" fn producer(parent:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT {
    unsafe{
        if msg==WM_COMMAND && native::dispatch(parent,wp,lp,|hwnd,id|activate_with(hwnd,id,write_and_notify)) {return 0}
        DefSubclassProc(parent,msg,wp,lp)
    }
}

#[test]
#[ignore="isolated child; invoke click_reaches_open_peer_and_cold_start"]
fn sender_child() {
    if env::var_os(ID).is_none() {return} // not launched by the fixture coordinator
    let dir=fixture_root();
    let peer:isize=fs::read_to_string(dir.join("ready")).unwrap().parse().unwrap();
    TARGET.set((peer,env::var(PID).unwrap().parse().unwrap()));
    unsafe{
        let parent=window("ElevenRust fixture Settings");
        assert!(!parent.is_null());assert_ne!(SetWindowSubclass(parent,Some(producer),1,0),0);
        let mut pages=pages();pages[PERSONAL_PAGE].rows=rows();
        APP.set(App{pages,page:PERSONAL_PAGE,dpi:96,home:false,..Default::default()});
        sync_controls(parent,820,620,0);
        for id in [1,4] {
            let child=GetDlgItem(parent,BASE+id);assert!(!child.is_null());
            ACK.set(false);SendMessageW(child,BM_CLICK,0,0);
            assert!(ACK.get(),"the already-running peer must acknowledge its first paint for button {id}");
        }
        DestroyWindow(parent);
    }
}

#[test]
#[ignore="isolated child; invoke click_reaches_open_peer_and_cold_start"]
fn cold_child() {
    if env::var_os(ID).is_none() {return} // not launched by the fixture coordinator
    let _=fixture_root();assert_eq!((st::style().light(),st::effective_accent()),(false,VIOLET));
    assert_eq!(st::editor_appearance(),Appearance{mode:AppearanceMode::Dark,accent:Some(VIOLET)});
}
