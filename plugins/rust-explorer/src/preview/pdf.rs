use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}},
    path::{Component, Path, PathBuf, Prefix},
    sync::{Condvar, Mutex, OnceLock},
};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream},
    Win32::{
        Graphics::Imaging::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream},
            WinRT::{BSOS_DEFAULT, CreateRandomAccessStreamOverStream, CreateStreamOverRandomAccessStream, RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
        UI::Shell::SHCreateMemStream,
    },
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
    },
    System::WindowsProgramming::DRIVE_FIXED,
};

pub(super) const MAX_EDGE: u32 = 1400;
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

pub(super) fn is_pdf(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

fn rooted_disk(path: &Path) -> Option<PathBuf> {
    let mut components = path.components();
    let Component::Prefix(prefix) = components.next()? else { return None };
    if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        || components.next()? != Component::RootDir
        || !components.all(|part| matches!(part, Component::Normal(name) if !name.encode_wide().any(|c| c == u16::from(b':'))))
    {
        return None;
    }
    let mut root = prefix.as_os_str().to_owned();
    root.push(r"\");
    Some(root.into())
}

fn present_attributes(attributes: u32) -> bool {
    const NOT_LOCAL: u32 = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_REPARSE_POINT;
    attributes & NOT_LOCAL == 0
}

fn read_local(path: &Path) -> Option<Vec<u8>> {
    let root = rooted_disk(path)?;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { GetDriveTypeW(wide.as_ptr()) } != DRIVE_FIXED {
        return None;
    }
    let no_recall = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
    let mut parents: Vec<_> = path.ancestors().skip(1).take_while(|p| *p != root).collect();
    parents.reverse();
    // Walk top-down. Keep each checked directory open without delete sharing until the file has been read.
    let mut checked = Vec::with_capacity(parents.len());
    for parent in parents {
        let handle = OpenOptions::new()
            .access_mode(0)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(no_recall | FILE_FLAG_BACKUP_SEMANTICS)
            .open(parent).ok()?;
        let m = handle.metadata().ok()?;
        if !m.is_dir() || !present_attributes(m.file_attributes()) {
            return None;
        }
        checked.push(handle);
    }
    let file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).custom_flags(no_recall).open(path).ok()?;
    let m = file.metadata().ok()?;
    if !m.is_file() || !present_attributes(m.file_attributes()) || m.len() == 0 || m.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(m.len() as usize);
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX_FILE_BYTES).then_some(bytes)
}

pub(super) fn fit((width, height): (f64, f64), bounds: (u32, u32)) -> Option<(u32, u32)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0
        || bounds.0 == 0 || bounds.1 == 0 || bounds.0 > MAX_EDGE || bounds.1 > MAX_EDGE
    {
        return None;
    }
    let scale = (f64::from(bounds.0) / width).min(f64::from(bounds.1) / height);
    Some((
        (width * scale).round().clamp(1.0, f64::from(bounds.0)) as u32,
        (height * scale).round().clamp(1.0, f64::from(bounds.1)) as u32,
    ))
}

pub(super) struct Image {
    pub(super) index: u32,
    pub(super) count: u32,
    pub(super) size: (u32, u32),
    pub(super) bgra: Vec<u8>,
}

struct Apartment;
impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn render(bytes: Vec<u8>, index: u32, bounds: (u32, u32), current: impl Fn() -> bool) -> Option<Image> {
    // Adapt only bounded bytes already read from the checked file handle; the renderer never sees a file path.
    let stream: IRandomAccessStream = unsafe {
        let input = SHCreateMemStream(Some(&bytes))?;
        CreateRandomAccessStreamOverStream(&input, BSOS_DEFAULT).ok()?
    };
    drop(bytes);
    let doc = PdfDocument::LoadFromStreamAsync(&stream).ok()?.join().ok()?;
    if !current() {
        return None;
    }
    let count = doc.PageCount().ok()?;
    if index >= count {
        return None;
    }
    let page = doc.GetPage(index).ok()?;
    let size = page.Size().ok()?;
    let (width, height) = fit((f64::from(size.Width), f64::from(size.Height)), bounds)?;
    let opts = PdfPageRenderOptions::new().ok()?;
    opts.SetDestinationWidth(width).ok()?;
    opts.SetDestinationHeight(height).ok()?;
    opts.SetBitmapEncoderId(CLSID_WICBmpEncoder).ok()?;
    let out = InMemoryRandomAccessStream::new().ok()?;
    page.RenderWithOptionsToStreamAsync(&out, &opts).ok()?.join().ok()?;
    let _ = page.Close();
    if !current() {
        return None;
    }
    out.Seek(0).ok()?;
    unsafe {
        let raw: IStream = CreateStreamOverRandomAccessStream(&out).ok()?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = wic.CreateDecoderFromStream(&raw, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > bounds.0 || h > bounds.1 {
            return None;
        }
        let converter = wic.CreateFormatConverter().ok()?;
        converter.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let stride = w * 4;
        let mut bgra = vec![0; (stride * h) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut bgra).ok()?;
        Some(Image { index, count, size: (w, h), bgra })
    }
}

struct Request {
    ticket: u64,
    path: PathBuf,
    index: u32,
    bounds: (u32, u32),
}

#[derive(Default)]
struct Slot {
    ticket: u64,
    request: Option<Request>,
    outcome: Option<Option<Image>>,
}

struct Worker {
    slot: Mutex<Slot>,
    ready: Condvar,
}

static WORKER: OnceLock<Option<&'static Worker>> = OnceLock::new();
static QUEUE: Worker = Worker { slot: Mutex::new(Slot { ticket: 0, request: None, outcome: None }), ready: Condvar::new() };

impl Worker {
    fn run(&self) {
        let apartment = Apartment::enter().ok();
        loop {
            let req = {
                let slot = self.slot.lock().unwrap();
                self.ready.wait_while(slot, |s| s.request.is_none()).unwrap().request.take().unwrap()
            };
            let current = || self.slot.lock().unwrap().ticket == req.ticket;
            let result = if apartment.is_some() && current() {
                read_local(&req.path).filter(|_| current()).and_then(|bytes| render(bytes, req.index, req.bounds, current))
            } else {
                None
            };
            let mut slot = self.slot.lock().unwrap();
            if slot.ticket == req.ticket {
                slot.outcome = Some(result);
            }
        }
    }

    fn replace(&self, path: PathBuf, index: u32, bounds: (u32, u32)) -> u64 {
        let mut slot = self.slot.lock().unwrap();
        let ticket = slot.ticket.wrapping_add(1);
        *slot = Slot { ticket, request: Some(Request { ticket, path, index, bounds }), outcome: None };
        self.ready.notify_one();
        ticket
    }
}

pub(super) fn request(path: PathBuf, index: u32, bounds: (u32, u32)) -> Option<u64> {
    let worker = WORKER.get_or_init(|| {
        std::thread::Builder::new().name("explorer-pdf".into()).spawn(|| QUEUE.run()).ok()?;
        Some(&QUEUE)
    }).as_ref()?;
    Some(worker.replace(path, index, bounds))
}

pub(super) fn take(ticket: u64) -> Option<Option<Image>> {
    let mut slot = QUEUE.slot.lock().unwrap();
    if slot.ticket == ticket { slot.outcome.take() } else { None }
}

pub(super) fn discard(ticket: u64) {
    let mut slot = QUEUE.slot.lock().unwrap();
    if slot.ticket == ticket {
        *slot = Slot { ticket: ticket.wrapping_add(1), ..Slot::default() };
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn pdf_preview_matches_extension_case_insensitively() {
        assert!(is_pdf(Path::new("paper.PdF")));
        assert!(!is_pdf(Path::new("PDF")));
        assert!(!is_pdf(Path::new("paper.pdf.exe")));
    }

    #[test]
    fn local_preview_path_rejects_unc_relative_parent_and_alternate_streams() {
        assert_eq!(rooted_disk(Path::new(r"C:\folder\doc.pdf")), Some(PathBuf::from(r"C:\")));
        assert_eq!(rooted_disk(Path::new(r"\\?\C:\folder\doc.pdf")), Some(PathBuf::from(r"\\?\C:\")));
        for path in [r"\\example\share\doc.pdf", r"\\?\UNC\example\share\doc.pdf", r"C:doc.pdf", r"C:\folder\..\doc.pdf", r"C:\doc.pdf:alternate", r"doc.pdf"] {
            assert!(rooted_disk(Path::new(path)).is_none(), "accepted {path}");
        }
        assert!(!present_attributes(FILE_ATTRIBUTE_OFFLINE));
        assert!(!present_attributes(FILE_ATTRIBUTE_REPARSE_POINT));
        assert!(!present_attributes(FILE_ATTRIBUTE_RECALL_ON_OPEN));
        assert!(!present_attributes(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS));
    }

    #[test]
    fn aspect_fit_checks_invalid_and_extreme_pages() {
        assert_eq!(fit((612.0, 792.0), (900, 800)), Some((618, 800)));
        assert_eq!(fit((2000.0, 10.0), (200, 120)), Some((200, 1)));
        assert_eq!(fit((f64::NAN, 500.0), (200, 120)), None);
        assert_eq!(fit((0.0, 500.0), (200, 120)), None);
        assert_eq!(fit((500.0, 500.0), (2000, 120)), None);
    }

    pub(in crate::preview) fn sample() -> Vec<u8> {
        let red = "1 0 0 rg 0 0 72 144 re f";
        let blue = "0 0 1 rg 0 0 72 144 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".into(),
            "<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 72 144] /Contents 5 0 R >>".into(),
            "<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 72 144] /Contents 6 0 R >>".into(),
            format!("<< /Length {} >>\nstream\n{red}\nendstream", red.len()),
            format!("<< /Length {} >>\nstream\n{blue}\nendstream", blue.len()),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            use std::fmt::Write;
            offsets.push(pdf.len());
            write!(pdf, "{} 0 obj\n{object}\nendobj\n", i + 1).unwrap();
        }
        let start = pdf.len();
        pdf.push_str("xref\n0 7\n0000000000 65535 f \n");
        for offset in offsets {
            use std::fmt::Write;
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        pdf.push_str(&format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"));
        pdf.into_bytes()
    }

    #[test]
    fn windows_pdf_renderer_rasterizes_the_requested_page_and_rejects_bad_input() {
        let _apartment = Apartment::enter().expect("Windows Runtime");
        for (page, expected) in [(0, [0, 0, 255]), (1, [255, 0, 0])] {
            let result = render(sample(), page, (200, 180), || true).expect("render synthetic PDF");
            assert_eq!((result.index, result.count, result.size), (page, 2, (90, 180)));
            let center = ((90 * 90 + 45) * 4) as usize;
            assert_eq!(result.bgra[center..center + 3], expected);
        }
        assert!(render(sample(), 2, (200, 180), || true).is_none());
        assert!(render(sample(), 0, (200, 180), || false).is_none());
        assert!(render(b"not a pdf".to_vec(), 0, (200, 180), || true).is_none());
    }

    #[test]
    fn only_latest_pdf_job_can_claim_a_result() {
        let worker = Worker { slot: Mutex::new(Slot::default()), ready: Condvar::new() };
        let old = worker.replace("old.pdf".into(), 1, (120, 120));
        let new = worker.replace("new.pdf".into(), 2, (120, 120));
        let slot = worker.slot.lock().unwrap();
        assert_ne!(old, new);
        assert_eq!(slot.ticket, new);
        assert_eq!(slot.request.as_ref().unwrap().path, PathBuf::from("new.pdf"));
        assert!(slot.outcome.is_none());
    }
}
