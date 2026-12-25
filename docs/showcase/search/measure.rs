use super::*;
const QUERY: &str = "*.pdf";

fn windows(pattern: &[u16]) -> String {
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(pattern.as_ptr(), FindExInfoBasic, (&mut data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch, ptr::null(), FIND_FIRST_EX_LARGE_FETCH);
        assert_ne!(h, INVALID_HANDLE_VALUE);
        let mut output = String::new();
        loop {
            let n = data.cFileName.iter().position(|&c| c == 0).unwrap();
            output.push_str("C:\\fixture\\");
            output.push_str(&String::from_utf16(&data.cFileName[..n]).unwrap());
            output.push('\n');
            if FindNextFileW(h, &mut data) == 0 {
                let error = GetLastError();
                FindClose(h);
                assert_eq!(error, ERROR_NO_MORE_FILES);
                return output;
            }
        }
    }
}

#[test]
fn filename_comparison() {
    let fixture = PathBuf::from(env::var_os("ER_SEARCH_FIXTURE").unwrap());
    let pattern: Vec<u16> = fixture.join(QUERY).to_str().unwrap().encode_utf16().chain([0]).collect();
    let mut idx = Index::new();
    idx.insert(1, 0, "fixture");
    let mut expected = Vec::new();
    for i in 0..8192 {
        let ext = if i % 128 == 0 { "pdf" } else { "txt" };
        let file = format!("report-{i:04}.{ext}");
        if ext == "pdf" { expected.push(format!("C:\\fixture\\{file}")); }
        idx.insert(i+2, 1, &file);
    }
    idx.shrink();
    let mut samples = [Vec::new(), Vec::new(), Vec::new()];
    for round in 0..36 {
        for k in 0..3 {
            let lane = (round + k) % 3;
            let start = Instant::now();
            let result = match lane {
                0 => windows(&pattern),
                1 => super::tour_query(&mut idx, 1000 + round as u32, QUERY),
                _ => super::tour_query(&mut idx, 7, QUERY),
            };
            let ns = start.elapsed().as_nanos();
            let mut got: Vec<_> = result.lines().collect();
            got.sort_unstable();
            assert_eq!(got, expected);
            if round >= 5 { samples[lane].push(ns); }
        }
    }
    for (label, values) in ["windows","fresh","repeat"].iter().zip(samples.iter()) {
        println!("MEASURE {label} {values:?}");
    }
}
