//! Diagnostic-only owned Win32 modal with unmodified native BUTTON provider.
//! No custom UIA provider, Studio process, user data or foreign windows.
#[cfg(not(windows))]
fn main() { eprintln!("Windows only"); std::process::exit(2); }
#[cfg(windows)]
mod native {
    use std::{ffi::c_void, io::{self, Write}, ptr::null_mut, sync::atomic::{AtomicUsize, Ordering}};
    type H = *mut c_void;
    type WndProc=unsafe extern "system" fn(H,u32,usize,isize)->isize;
    const OPEN:u32=0x8001;
    static COUNT:AtomicUsize=AtomicUsize::new(0);
    static MAIN:AtomicUsize=AtomicUsize::new(0);
    static MODAL:AtomicUsize=AtomicUsize::new(0);
    #[repr(C)]
    struct WndClass {style:u32,proc:Option<WndProc>,class_extra:i32,window_extra:i32,instance:H,icon:H,cursor:H,background:H,menu:*const u16,name:*const u16}
    #[repr(C)]
    #[derive(Default)]
    struct Msg {hwnd:H,message:u32,wp:usize,lp:isize,time:u32,point:[i32;2],private:u32}
    #[link(name="user32")]
    unsafe extern "system" {
        fn RegisterClassW(value:*const WndClass)->u16;
        fn CreateWindowExW(ex:u32,class:*const u16,name:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,parent:H,menu:H,instance:H,param:H)->H;
        fn DefWindowProcW(hwnd:H,kind:u32,wp:usize,lp:isize)->isize;
        fn DestroyWindow(hwnd:H)->i32;
        fn EnableWindow(hwnd:H,value:i32)->i32;
        fn ShowWindow(hwnd:H,value:i32)->i32;
        fn SetFocus(hwnd:H)->H;
        fn GetDlgItem(hwnd:H,id:i32)->H;
        fn PostQuitMessage(code:i32);
        fn GetMessageW(msg:*mut Msg,hwnd:H,min:u32,max:u32)->i32;
        fn TranslateMessage(msg:*const Msg)->i32;
        fn DispatchMessageW(msg:*const Msg)->isize;
    }
    #[link(name="kernel32")]
    unsafe extern "system" {fn GetModuleHandleW(name:*const u16)->H;fn GetCurrentProcessId()->u32;}
    fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
    fn line(text:&str){let mut o=io::stdout().lock();let _=writeln!(o,"{text}");let _=o.flush();}
    unsafe extern "system" fn modal_proc(hwnd:H,msg:u32,wp:usize,lp:isize)->isize {
        if msg==0x111 && wp&0xffff==1 && wp>>16==0 {
            let button=unsafe{GetDlgItem(hwnd,1)};
            if hwnd as usize!=MODAL.load(Ordering::Relaxed)||lp as usize!=button as usize||button.is_null(){
                unsafe{PostQuitMessage(9)};return 0;
            }
            let main=MAIN.load(Ordering::Relaxed) as H;
            MODAL.store(0,Ordering::Relaxed);
            unsafe{DestroyWindow(hwnd);EnableWindow(main,1);}
            let n=COUNT.fetch_add(1,Ordering::Relaxed)+1;
            line(&format!("{{\"cycle\":{n},\"reply\":1}}"));
            return 0;
        }
        if msg==0x10 {unsafe{PostQuitMessage(10)};return 0;}
        unsafe{DefWindowProcW(hwnd,msg,wp,lp)}
    }
    unsafe extern "system" fn wnd(hwnd:H,msg:u32,wp:usize,lp:isize)->isize {
        match msg{
            OPEN=>{
                let prev=COUNT.load(Ordering::Relaxed);
                if wp!=prev+1||wp>50||MODAL.load(Ordering::Relaxed)!=0{unsafe{PostQuitMessage(3)};return -1;}
                let class=wide("PianinoT34StandardModal");let title=wide("T34 standard control reference");
                let inst=unsafe{GetModuleHandleW(std::ptr::null())};
                let modal=unsafe{CreateWindowExW(1,class.as_ptr(),title.as_ptr(),0x80c80000,130,130,280,120,hwnd,null_mut(),inst,null_mut())};
                if modal.is_null(){unsafe{PostQuitMessage(4)};return -1;}
                let button=unsafe{CreateWindowExW(0,wide("BUTTON").as_ptr(),wide("OK").as_ptr(),0x50010000,80,32,100,34,modal,1_usize as H,inst,null_mut())};
                if button.is_null(){unsafe{DestroyWindow(modal);PostQuitMessage(11)};return -1;}
                MODAL.store(modal as usize,Ordering::Relaxed);
                unsafe{EnableWindow(hwnd,0);ShowWindow(modal,5);SetFocus(button);}
                0
            }
            0x10=>{unsafe{DestroyWindow(hwnd);};0}
            0x02=>{unsafe{PostQuitMessage(if COUNT.load(Ordering::Relaxed)==50&&MODAL.load(Ordering::Relaxed)==0{0}else{5})};0}
            _=>unsafe{DefWindowProcW(hwnd,msg,wp,lp)}
        }
    }
    pub fn run(){
        let name=wide("PianinoT34StandardReference");let modal_name=wide("PianinoT34StandardModal");
        let title=wide("T34 standard Win32 reference");let instance=unsafe{GetModuleHandleW(std::ptr::null())};
        for (class_name,proc) in [(&name,wnd as WndProc),(&modal_name,modal_proc as WndProc)]{
            let class=WndClass{style:0,proc:Some(proc),class_extra:0,window_extra:0,instance,icon:null_mut(),cursor:null_mut(),background:6_usize as H,menu:std::ptr::null(),name:class_name.as_ptr()};
            if unsafe{RegisterClassW(&class)}==0{std::process::exit(6);}
        }
        let hwnd=unsafe{CreateWindowExW(0,name.as_ptr(),title.as_ptr(),0x10cf0000,100,100,420,200,null_mut(),null_mut(),instance,null_mut())};
        if hwnd.is_null(){std::process::exit(7);}
        MAIN.store(hwnd as usize,Ordering::Relaxed);
        line(&format!("{{\"pid\":{},\"hwnd\":{}}}",unsafe{GetCurrentProcessId()},hwnd as usize));
        let mut msg=Msg::default();
        loop{let ok=unsafe{GetMessageW(&mut msg,null_mut(),0,0)};if ok<0{std::process::exit(8);}if ok==0{std::process::exit(msg.wp as i32);}unsafe{TranslateMessage(&msg);DispatchMessageW(&msg);}}
    }
}
#[cfg(windows)]
fn main(){native::run();}
