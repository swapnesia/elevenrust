"""Measure new processes in one non-interactive Windows desktop. Use only local release builds."""
import json,os,subprocess,sys,tempfile,time,uuid,statistics
from pathlib import Path
import psutil,win32service as svc,win32process as proc,win32gui as gui,win32event as ev,win32con as wc
base=Path(__file__).resolve().parent
root=Path(sys.argv[1]).resolve()
images=Path(sys.argv[2]).resolve()
clock=time.perf_counter_ns
desk_name='ElevenRustMeasurements'+uuid.uuid4().hex
desk=svc.CreateDesktop(desk_name,0,wc.DESKTOP_CREATEWINDOW|wc.DESKTOP_ENUMERATE|wc.DESKTOP_READOBJECTS|wc.DESKTOP_WRITEOBJECTS|wc.DESKTOP_CREATEMENU,None)
si=proc.STARTUPINFO();si.lpDesktop=desk_name
def sample(exe,args,profile):
    assert exe.is_file(),exe
    opts=dict(os.environ,APPDATA=str(profile),LOCALAPPDATA=str(profile),PROGRAMDATA=str(profile),USERPROFILE=str(profile))
    line=subprocess.list2cmdline([str(exe),*args])
    started=clock()
    hp,ht,pid,_=proc.CreateProcess(str(exe),line,None,None,False,0,opts,str(profile),si)
    ht.Close()
    try:
        wins=[]
        def visitor(h,_):
            if proc.GetWindowThreadProcessId(h)[1]==pid and gui.IsWindowVisible(h):
                l,t,r,b=gui.GetWindowRect(h)
                if r-l>=220 and b-t>=150:wins.append(h)
            return True
        while clock()-started<25_000_000_000:
            gui.EnumDesktopWindows(desk,visitor,None)
            if wins:break
            if ev.WaitForSingleObject(hp,0)==0:raise RuntimeError((exe.name,'early exit',proc.GetExitCodeProcess(hp)))
            time.sleep(0)
        if not wins:raise RuntimeError((exe.name,'no window'))
        hwnd=wins[0]
        gui.SendMessageTimeout(hwnd,wc.WM_NULL,0,0,wc.SMTO_ABORTIFHUNG,12000)
        ms=round((clock()-started)/1e6,3)
        cls=gui.GetClassName(hwnd)
        assert cls!='#32770' or 'native' in args,(exe,cls)
        time.sleep(1)
        assert gui.IsWindowVisible(hwnd) and proc.GetWindowThreadProcessId(hwnd)[1]==pid
        uss=psutil.Process(pid).memory_full_info().uss
        return [ms,uss,cls]
    finally:
        if ev.WaitForSingleObject(hp,0)!=0:
            proc.TerminateProcess(hp,0)
            ev.WaitForSingleObject(hp,2000)
        hp.Close()
with tempfile.TemporaryDirectory(prefix='er-qa-') as tmp:
    d=Path(tmp);folder=d/'Documents';folder.mkdir()
    for i in range(64):(folder/f'report-{i:03}.txt').write_bytes(b'Hello world\n'*128)
    apps={'File Explorer':['rust-explorer.exe','--new-window',str(folder)],'Calculator':['wintools.exe','calc'],'Notepad':['wintools.exe','notepad',str(folder/'report-000.txt')],'Media Player':['wintools.exe','player'],'Photo Viewer':['photoview.exe',str(images)],'Shortcuts':['rust-shortcuts.exe','--all'],'Open file':['dialog.exe','picker',str(folder)]}
    data={}
    rounds=int(sys.argv[3])
    for i in range(rounds+1):
        for j,(title,(file,*args)) in enumerate(apps.items()):
            if len(sys.argv)>4 and title not in sys.argv[4:]:continue
            versions=['WinRust','ElevenRust']+(['Previous'] if title not in ['Open file','Shortcuts'] else [])+(['Windows'] if title=='Open file' else [])
            start=(i+j)%len(versions)
            for version in versions[start:]+versions[:start]:
                profile=d/version;cfg=profile/'WinRust';cfg.mkdir(parents=True,exist_ok=True)
                (cfg/'lang.txt').write_text('en')
                (cfg/'rust-explorer-pins.txt').touch()
                (cfg/'appearance.txt').write_text('mode=dark\naccent=#07867A\n')
                exe=root/version/file
                if file=='dialog.exe':exe=root/('WinRust' if version=='Windows' else version)/file
                result=sample(exe,(['native',str(folder)] if version=='Windows' else args),profile)
                if i:data.setdefault(title,{}).setdefault(version,[]).append(result[:2])
                print(i,title,version,result,flush=True)
        (root/'timings.json').write_text(json.dumps(data,indent=1))
desk.CloseDesktop()
