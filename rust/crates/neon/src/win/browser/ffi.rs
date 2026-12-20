//! ABI prefixes copied from the pinned Microsoft.Web.WebView2 1.0.4402.50
//! WebView2.h. Unused slots remain pointer-sized; no Rust reference crosses COM.
use super::super::{Handle, Rect};
use std::ffi::c_void;

pub type Raw = *mut c_void;
pub type Hr = i32;
pub type Token = i64;
pub type AddEvent = unsafe extern "system" fn(Raw, Raw, *mut Token) -> Hr;
pub type RemoveEvent = unsafe extern "system" fn(Raw, Token) -> Hr;

pub const S_OK: Hr = 0;
pub const E_POINTER: Hr = 0x80004003u32 as i32;
pub const E_NOINTERFACE: Hr = 0x80004002u32 as i32;
pub const E_FAIL: Hr = 0x80004005u32 as i32;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);
pub const fn guid(value: u128) -> Guid {
    Guid(
        (value >> 96) as u32,
        (value >> 80) as u16,
        (value >> 64) as u16,
        (value as u64).to_be_bytes(),
    )
}

pub const UNKNOWN: Guid = guid(0x00000000_0000_0000_c000_000000000046);
pub const ENVIRONMENT7: Guid = guid(0x43c22296_3bbd_43a4_9c00_5c0df6dd29a2);
pub const WEBVIEW2: Guid = guid(0x9e8f0cf8_e670_4b5e_b2bc_73e061e3184c);
pub const WEBVIEW4: Guid = guid(0x20d02d59_6df2_42dc_bd06_f98a694b1302);
pub const WEBVIEW13: Guid = guid(0xf75f09a8_667e_4983_88d6_c8773f315e84);
pub const WEBVIEW18: Guid = guid(0x7a626017_28be_49b2_b865_3ba2b3522d90);
pub const PROFILE2: Guid = guid(0xfa740d4b_5eae_4344_a8ad_74be31925397);
pub const CLEAR_DATA_COMPLETED: Guid = guid(0xe9710a06_1d1d_49b2_8234_226f35846ae5);
pub const COMPLETED2: Guid = guid(0xfdf8b738_ee1e_4db2_a329_8d7d7b74d792);
pub const OPTIONS: Guid = guid(0x2fde08a8_1e9a_4766_8c05_95a9ceb9d1c5);
pub const OPTIONS7: Guid = guid(0xc48d539f_e39f_441c_ae68_1f66e570bdc5);
pub const ENV_CREATED: Guid = guid(0x4e8a3389_c9d8_4bd2_b6b5_124fee6cc14d);
pub const CONTROLLER_CREATED: Guid = guid(0x6c4819f3_c9b7_4260_8127_c9f5bde7f68c);
pub const SCRIPT_COMPLETED: Guid = guid(0x49511172_cc67_4bca_9923_137112f4c4cc);
pub const NAV_STARTING: Guid = guid(0x9adbe429_f36d_432b_9ddc_f8881fbd76e3);
pub const NAV_COMPLETED: Guid = guid(0xd33a35bf_1c49_4f98_93ab_006e0533fe1c);
pub const SOURCE_CHANGED: Guid = guid(0x3c067f9f_5388_4772_8b48_79f7ef1ab37c);
pub const HISTORY_CHANGED: Guid = guid(0xc79a420c_efd9_4058_9295_3e8b4bcab645);
pub const TITLE_CHANGED: Guid = guid(0xf5f2b923_953e_4042_9f95_f3a118e1afd4);
pub const PERMISSION_REQUESTED: Guid = guid(0x15e1c6a3_c72a_4df3_91d7_d097fbec6bfd);
pub const PROCESS_FAILED: Guid = guid(0x79e0aea4_990b_42d9_aa1d_0fcc2e5bc7f1);
pub const NEW_WINDOW: Guid = guid(0xd4c185fe_c81c_4989_97af_2d3fa7ab5651);
pub const DOWNLOAD_STARTING: Guid = guid(0xefedc989_c396_41ca_83f7_07f845a55724);
pub const RESPONSE_RECEIVED: Guid = guid(0x7de9898a_24f5_40c3_a2de_d4f458e69828);
pub const MESSAGE_RECEIVED: Guid = guid(0x57213f19_00e6_49fa_8e07_898ea01ecbd2);
pub const EXTERNAL_SCHEME: Guid = guid(0x74f712e0_8165_43a9_a13f_0cce597e75df);

#[repr(C)]
pub struct Unknown {
    pub query: unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> Hr,
    pub add_ref: unsafe extern "system" fn(Raw) -> u32,
    pub release: unsafe extern "system" fn(Raw) -> u32,
}

#[repr(C)]
pub struct Environment {
    pub base: Unknown,
    pub create_controller: unsafe extern "system" fn(Raw, Handle, Raw) -> Hr,
    pub _response: usize,
    pub version: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
}
#[repr(C)]
pub struct Environment7 {
    pub _prefix: [usize; 15],
    pub user_data_folder: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
}
#[repr(C)]
pub struct Controller {
    pub base: Unknown,
    pub _get_visible: usize,
    pub visible: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_bounds: usize,
    pub bounds: unsafe extern "system" fn(Raw, Rect) -> Hr,
    pub _zoom: [usize; 5],
    pub move_focus: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _focus_events_and_parent: [usize; 10],
    pub parent_moved: unsafe extern "system" fn(Raw) -> Hr,
    pub close: unsafe extern "system" fn(Raw) -> Hr,
    pub core: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
}
#[repr(C)]
pub struct WebView {
    pub base: Unknown,
    pub settings: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
    pub source: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub navigate: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    pub _navigate_string: usize,
    pub add_starting: AddEvent,
    pub remove_starting: RemoveEvent,
    pub _content_loading: [usize; 2],
    pub add_source: AddEvent,
    pub remove_source: RemoveEvent,
    pub add_history: AddEvent,
    pub remove_history: RemoveEvent,
    pub add_completed: AddEvent,
    pub remove_completed: RemoveEvent,
    pub _frame_and_dialog_events: [usize; 6],
    pub add_permission: AddEvent,
    pub remove_permission: RemoveEvent,
    pub add_process_failed: AddEvent,
    pub remove_process_failed: RemoveEvent,
    pub _document_scripts: [usize; 2],
    pub execute: unsafe extern "system" fn(Raw, *const u16, Raw) -> Hr,
    pub _capture_preview: usize,
    pub reload: unsafe extern "system" fn(Raw) -> Hr,
    pub post_json: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    pub _post_string: usize,
    pub add_message: AddEvent,
    pub remove_message: RemoveEvent,
    pub _devtools: usize,
    pub browser_process_id: unsafe extern "system" fn(Raw, *mut u32) -> Hr,
    pub can_back: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    pub can_forward: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    pub back: unsafe extern "system" fn(Raw) -> Hr,
    pub forward: unsafe extern "system" fn(Raw) -> Hr,
    pub _devtools_receiver: usize,
    pub stop: unsafe extern "system" fn(Raw) -> Hr,
    pub add_new_window: AddEvent,
    pub remove_new_window: RemoveEvent,
    pub add_title: AddEvent,
    pub remove_title: RemoveEvent,
    pub title: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _host_devtools_fullscreen_resource_close: [usize; 12],
}
#[repr(C)]
pub struct WebView2 {
    pub base: WebView,
    pub add_response: AddEvent,
    pub remove_response: RemoveEvent,
}
#[repr(C)]
pub struct WebView4 {
    pub _prefix: [usize; 75],
    pub add_download: AddEvent,
    pub remove_download: RemoveEvent,
}
#[repr(C)]
pub struct WebView13 {
    pub _prefix: [usize; 105],
    pub profile: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
}
#[repr(C)]
pub struct Profile {
    pub base: Unknown,
    pub name: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub private: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    pub path: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _download_folder_and_colors: [usize; 4],
}
#[repr(C)]
pub struct Profile2 {
    pub base: Profile,
    pub clear_data: unsafe extern "system" fn(Raw, i32, Raw) -> Hr,
}
#[repr(C)]
pub struct WebView18 {
    pub _prefix: [usize; 117],
    pub add_external_scheme: AddEvent,
    pub remove_external_scheme: RemoveEvent,
}
#[repr(C)]
pub struct Settings {
    pub base: Unknown,
    pub _get_script: usize,
    pub script: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_messages: usize,
    pub messages: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_dialogs: usize,
    pub dialogs: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_status: usize,
    pub status: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_devtools: usize,
    pub devtools: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_context_menu: usize,
    pub context_menu: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub _get_host_objects: usize,
    pub host_objects: unsafe extern "system" fn(Raw, i32) -> Hr,
}
#[repr(C)]
pub struct Starting {
    pub base: Unknown,
    pub uri: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _user_redirect_headers_cancel: [usize; 4],
    pub cancel: unsafe extern "system" fn(Raw, i32) -> Hr,
    pub navigation_id: unsafe extern "system" fn(Raw, *mut u64) -> Hr,
}
#[repr(C)]
pub struct Completed {
    pub base: Unknown,
    pub success: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    pub error: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    pub navigation_id: unsafe extern "system" fn(Raw, *mut u64) -> Hr,
}
#[repr(C)]
pub struct Completed2 {
    pub base: Completed,
    pub http_status: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
}
#[repr(C)]
pub struct ProcessFailed {
    pub base: Unknown,
    pub kind: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
}
#[repr(C)]
pub struct Permission {
    pub _prefix: [usize; 7],
    pub state: unsafe extern "system" fn(Raw, i32) -> Hr,
}
#[repr(C)]
pub struct NewWindow {
    pub base: Unknown,
    pub uri: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _get_set_new_window: [usize; 2],
    pub handled: unsafe extern "system" fn(Raw, i32) -> Hr,
}
#[repr(C)]
pub struct Download {
    pub _prefix: [usize; 5],
    pub cancel: unsafe extern "system" fn(Raw, i32) -> Hr,
}
#[repr(C)]
pub struct ExternalScheme {
    pub base: Unknown,
    pub uri: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _origin_user_cancel: [usize; 3],
    pub cancel: unsafe extern "system" fn(Raw, i32) -> Hr,
}
#[repr(C)]
pub struct ResponseEvent {
    pub base: Unknown,
    pub request: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
    pub response: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
}
#[repr(C)]
pub struct Request {
    pub base: Unknown,
    pub uri: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _put_uri: usize,
    pub method: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub _method_content: [usize; 3],
    pub headers: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
}
#[repr(C)]
pub struct RequestHeaders {
    pub base: Unknown,
    pub get: unsafe extern "system" fn(Raw, *const u16, *mut *mut u16) -> Hr,
}
#[repr(C)]
pub struct Response {
    pub base: Unknown,
    pub _headers: usize,
    pub status: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
}
#[repr(C)]
pub struct Message {
    pub base: Unknown,
    pub source: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    pub json: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
}

// These slot offsets come from the C vtables in the pinned SDK header. Keep
// them as compile-time guards: an accidental prefix edit must fail before a
// Windows browser can call an incorrectly typed function pointer.
const _: () = {
    use std::mem::{offset_of, size_of};
    const SLOT: usize = size_of::<usize>();
    assert!(size_of::<Guid>() == 16);
    assert!(size_of::<Unknown>() == 3 * SLOT);
    assert!(size_of::<WebView>() == 61 * SLOT);
    assert!(offset_of!(Environment, create_controller) == 3 * SLOT);
    assert!(offset_of!(Environment, version) == 5 * SLOT);
    assert!(offset_of!(Environment7, user_data_folder) == 15 * SLOT);
    assert!(offset_of!(Controller, bounds) == 6 * SLOT);
    assert!(offset_of!(Controller, move_focus) == 12 * SLOT);
    assert!(offset_of!(Controller, parent_moved) == 23 * SLOT);
    assert!(offset_of!(Controller, close) == 24 * SLOT);
    assert!(offset_of!(Controller, core) == 25 * SLOT);
    assert!(offset_of!(WebView, add_starting) == 7 * SLOT);
    assert!(offset_of!(WebView, add_completed) == 15 * SLOT);
    assert!(offset_of!(WebView, execute) == 29 * SLOT);
    assert!(offset_of!(WebView, post_json) == 32 * SLOT);
    assert!(offset_of!(WebView, add_message) == 34 * SLOT);
    assert!(offset_of!(WebView, browser_process_id) == 37 * SLOT);
    assert!(offset_of!(WebView, back) == 40 * SLOT);
    assert!(offset_of!(WebView, stop) == 43 * SLOT);
    assert!(offset_of!(WebView, title) == 48 * SLOT);
    assert!(offset_of!(WebView2, add_response) == 61 * SLOT);
    assert!(offset_of!(WebView4, add_download) == 75 * SLOT);
    assert!(offset_of!(WebView13, profile) == 105 * SLOT);
    assert!(offset_of!(WebView18, add_external_scheme) == 117 * SLOT);
    assert!(offset_of!(Profile, path) == 5 * SLOT);
    assert!(offset_of!(Profile2, clear_data) == 10 * SLOT);
    assert!(offset_of!(Settings, host_objects) == 16 * SLOT);
    assert!(offset_of!(Starting, cancel) == 8 * SLOT);
    assert!(offset_of!(Starting, navigation_id) == 9 * SLOT);
    assert!(offset_of!(Completed2, http_status) == 6 * SLOT);
    assert!(offset_of!(ProcessFailed, kind) == 3 * SLOT);
    assert!(offset_of!(Permission, state) == 7 * SLOT);
    assert!(offset_of!(NewWindow, handled) == 6 * SLOT);
    assert!(offset_of!(Download, cancel) == 5 * SLOT);
    assert!(offset_of!(ExternalScheme, cancel) == 7 * SLOT);
    assert!(offset_of!(Request, headers) == 9 * SLOT);
    assert!(offset_of!(Response, status) == 4 * SLOT);
    assert!(offset_of!(Message, json) == 4 * SLOT);
};

#[link(name = "ole32")]
unsafe extern "system" {
    pub fn CoInitializeEx(reserved: Raw, flags: u32) -> Hr;
    pub fn CoUninitialize();
    pub fn CoTaskMemAlloc(bytes: usize) -> Raw;
    pub fn CoTaskMemFree(value: Raw);
}
#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetCurrentThreadId() -> u32;
    pub fn LoadLibraryExW(path: *const u16, file: Handle, flags: u32) -> Handle;
    pub fn GetProcAddress(module: Handle, name: *const u8) -> Raw;
    pub fn FreeLibrary(module: Handle) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    pub fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    pub fn BCryptGenRandom(algorithm: Handle, buffer: *mut u8, bytes: u32, flags: u32) -> i32;
}
