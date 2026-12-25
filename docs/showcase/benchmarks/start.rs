#[test]
fn measure_start_open() {
    unsafe {
        let mut token=0;
        let input = GdiplusStartupInput { GdiplusVersion:1, ..zeroed() };
        assert_eq!(GdiplusStartup(&mut token,&input,null_mut()),0);
        init(GetModuleHandleW(null()));
        SCALE.set(1.0);
        let icon=LoadIconW(null_mut(),IDI_APPLICATION);
        for name in ["Calculator","Files","Notebook","Photos","Settings"] {
            let path=wide(&format!("{name}-fixture.exe"));
            ICONS.with_borrow_mut(|icons| icons.insert(path.clone(),icon));
            lock_apps().push(AppEntry::new(name.into(),path,false));
        }
        let mut samples=Vec::new();
        for i in 0..24 {
            LAST_APPS_LOAD.store(now_ms(),Relaxed);
            let t=std::time::Instant::now();
            toggle(Kind::Start);
            let h=FH.get();
            assert!(!h.is_null() && IsWindowVisible(h)!=0);
            UpdateWindow(h);
            GdiFlush();
            if i>=3 { samples.push(t.elapsed().as_nanos()); }
            close_now();
            assert_eq!(IsWindow(h),0);
        }
        std::fs::write(std::env::var_os("START_SAMPLES").unwrap(),format!("{samples:?}")).unwrap();
    }
}
