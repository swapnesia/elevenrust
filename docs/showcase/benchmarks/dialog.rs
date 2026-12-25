#![windows_subsystem="windows"]
use windows_sys::Win32::UI::Controls::Dialogs::*;
fn main(){
 let dir=std::env::args_os().nth(2).unwrap();
 let spec="All files|*.*";
 if std::env::args().nth(1).unwrap()=="native" {
  let wide=|v:&str| v.encode_utf16().chain([0]).collect::<Vec<u16>>();
  let path=wide(dir.to_str().unwrap());let filter=wide("All files\0*.*\0");
  let mut file=[0u16;4096];
  unsafe{
   let mut ofn:OPENFILENAMEW=std::mem::zeroed();
   ofn.lStructSize=std::mem::size_of::<OPENFILENAMEW>() as _;
   ofn.lpstrInitialDir=path.as_ptr();ofn.lpstrFilter=filter.as_ptr();
   ofn.lpstrFile=file.as_mut_ptr();ofn.nMaxFile=file.len() as _;
   ofn.Flags=OFN_EXPLORER|OFN_NOCHANGEDIR|OFN_DONTADDTORECENT|OFN_FILEMUSTEXIST;
   GetOpenFileNameW(&mut ofn);
  }
 }else{winrust_picker::open(std::ptr::null_mut(),Some(std::path::Path::new(&dir)),spec,false);}
}
