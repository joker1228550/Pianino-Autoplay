//! Diagnostic-only standard Win32 message box fixture. No custom accessibility provider.
//! The fixture never opens Studio, user files or other processes.
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only");
    std::process::exit(2);
}
#[cfg(windows)]
mod native {
    use std::{ffi::c_void, io::{self, Write}, ptr::null_mut, sync::atomic::{AtomicUsize, Ordering}};
    type H = *mut c_void;
    type WndProc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;
    const OPEN: u32 = 0x8001;
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    #[repr(C)]
    struct WndClass {
        style: u32, proc: Option<WndProc>, class_extra: i32, window_extra: i32,
        instance: H, icon: H, cursor: H, background: H, menu: *const u16,
        name: *const u16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Msg { hwnd: H, message: u32, wp: usize, lp: isize, time: u32, point: [i32;2], private: u32 }
    #[link(name="user32")]
    unsafe extern "system" {
        fn RegisterClassW(value: *const WndClass) -> u16;
        fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32,
            x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, instance: H, param: H) -> H;
        fn DefWindowProcW(hwnd: H, kind: u32, wp: usize, lp: isize) -> isize;
        fn DestroyWindow(hwnd: H) -> i32;
        fn PostQuitMessage(code: i32);
        fn GetMessageW(msg: *mut Msg, hwnd: H, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn MessageBoxW(hwnd: H, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> H;
        fn GetCurrentProcessId() -> u32;
    }
    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
    fn line(text: &str) { let mut o=io::stdout().lock(); let _=writeln!(o,"{text}"); let _=o.flush(); }
    unsafe extern "system" fn wnd(hwnd: H, msg: u32, wp: usize, lp: isize) -> isize {
        match msg {
            OPEN => {
                let prev=COUNT.load(Ordering::Relaxed);
                if wp!=prev+1 || wp>50 { unsafe { PostQuitMessage(3) }; return -1; }
                let text=wide("Standard Win32 modal, no application UI Automation provider.");
                let title=wide("T34 standard control reference");
                let reply=unsafe { MessageBoxW(hwnd,text.as_ptr(),title.as_ptr(),0) };
                if reply!=1 { unsafe { PostQuitMessage(4) }; return -1; }
                COUNT.store(wp,Ordering::Relaxed);
                line(&format!("{{\"cycle\":{wp},\"reply\":{reply}}}")); 0
            }
            0x10 => { unsafe { DestroyWindow(hwnd); }; 0 }
            0x02 => { unsafe { PostQuitMessage(if COUNT.load(Ordering::Relaxed)==50 {0} else {5}) }; 0 }
            _ => unsafe { DefWindowProcW(hwnd,msg,wp,lp) },
        }
    }
    pub fn run() {
        let name=wide("PianinoT34StandardReference");
        let title=wide("T34 standard Win32 reference");
        let instance=unsafe { GetModuleHandleW(std::ptr::null()) };
        let class=WndClass { style:0,proc:Some(wnd),class_extra:0,window_extra:0,instance,
            icon:null_mut(),cursor:null_mut(),background:6_usize as H,menu:std::ptr::null(),name:name.as_ptr() };
        if unsafe { RegisterClassW(&class) }==0 { std::process::exit(6); }
        let hwnd=unsafe { CreateWindowExW(0,name.as_ptr(),title.as_ptr(),0x10cf0000,100,100,420,200,
            null_mut(),null_mut(),instance,null_mut()) };
        if hwnd.is_null() { std::process::exit(7); }
        line(&format!("{{\"pid\":{},\"hwnd\":{}}}",unsafe {GetCurrentProcessId()},hwnd as usize));
        let mut msg=Msg::default();
        loop {
            let ok=unsafe {GetMessageW(&mut msg,null_mut(),0,0)};
            if ok<0 { std::process::exit(8); }
            if ok==0 { std::process::exit(msg.wp as i32); }
            unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
    }
}
#[cfg(windows)]
fn main() { native::run(); }
