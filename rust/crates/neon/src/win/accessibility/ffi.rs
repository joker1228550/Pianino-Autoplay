//! The small Win32 UI Automation ABI subset used by the native provider.
//! Interface order and GUIDs follow Microsoft WinSDK UIAutomationCore.h.
use std::ffi::c_void;
pub type Hr = i32;
pub const OK: Hr = 0;
pub const POINTER: Hr = 0x80004003u32 as i32;
pub const NO_INTERFACE: Hr = 0x80004002u32 as i32;
pub const FAILURE: Hr = 0x80004005u32 as i32;
pub const INVALID_ARGUMENT: Hr = 0x80070057u32 as i32;
pub const OUT_OF_MEMORY: Hr = 0x8007000eu32 as i32;
pub const UNAVAILABLE: Hr = 0x80040201u32 as i32;
pub const NOT_ENABLED: Hr = 0x80040200u32 as i32;
pub const NOT_SUPPORTED: Hr = 0x80040204u32 as i32;
pub const INVALID_OPERATION: Hr = 0x80131509u32 as i32;
pub const WRONG_THREAD: Hr = 0x8001010eu32 as i32;
pub const REJECTED: Hr = 0x80010001u32 as i32;
pub const ROOT_ID: i32 = -25;
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
const fn guid(value: u128) -> Guid {
    Guid {
        a: (value >> 96) as u32,
        b: (value >> 80) as u16,
        c: (value >> 64) as u16,
        d: (value as u64).to_be_bytes(),
    }
}
pub const UNKNOWN: Guid = guid(0x00000000_0000_0000_c000_000000000046);
pub const SIMPLE: Guid = guid(0xd6dd68d1_86fd_4332_8666_9abedea2d24c);
pub const FRAGMENT: Guid = guid(0xf7063da8_8359_439c_9297_bbc5299a7d87);
pub const ROOT: Guid = guid(0x620ce2a5_ab8f_40a9_86cb_de3c75599b58);
pub const INVOKE: Guid = guid(0x54fcb24b_e18e_47a2_b4d3_eccbe77599a2);
pub const TOGGLE: Guid = guid(0x56d00bd0_c4f4_433c_a836_1a52a57e0892);
pub const VALUE: Guid = guid(0xc7935180_6fb3_4201_b174_7df73adbf64a);
pub const RANGE: Guid = guid(0x36dc7aef_33e6_4691_afe1_2be7274b3d33);
pub const SELECTION: Guid = guid(0xfb8b03af_3bdf_48d4_bd36_1a65793be168);
pub const SELECTION_ITEM: Guid = guid(0x2acad808_b2d4_452d_a407_91ff1ad167b2);
pub const SCROLL: Guid = guid(0xb38b8077_1fc3_42a5_8cae_d40c2215055a);
pub const SCROLL_ITEM: Guid = guid(0x2360c714_4bf1_4b26_ba65_9b21316127eb);
pub const TEXT: Guid = guid(0x3589c92c_63f3_4367_99bb_ada653b77cf2);
pub const TEXT_RANGE: Guid = guid(0x5347ad7b_c355_46f8_aff5_909033582f63);
pub const ADVISE: Guid = guid(0xa407b27b_0f6d_4427_9292_473c7bf93258);
pub const PROPERTY_CHANGED_EVENT: i32 = 20004;
#[repr(C)]
pub struct Interface {
    pub vtable: *const c_void,
    pub object: *mut c_void,
}
#[repr(C)]
pub struct UnknownVtable {
    pub query: extern "system" fn(*mut Interface, *const Guid, *mut *mut c_void) -> Hr,
    pub add: extern "system" fn(*mut Interface) -> u32,
    pub release: extern "system" fn(*mut Interface) -> u32,
}
pub type IntOut = extern "system" fn(*mut Interface, *mut i32) -> Hr;
pub type NumberOut = extern "system" fn(*mut Interface, *mut f64) -> Hr;
pub type ObjectOut = extern "system" fn(*mut Interface, *mut *mut Interface) -> Hr;
pub type ArrayOut = extern "system" fn(*mut Interface, *mut *mut c_void) -> Hr;
pub type Action = extern "system" fn(*mut Interface) -> Hr;
#[repr(C)]
pub struct SimpleVtable {
    pub unknown: UnknownVtable,
    pub options: IntOut,
    pub pattern: extern "system" fn(*mut Interface, i32, *mut *mut Interface) -> Hr,
    pub property: extern "system" fn(*mut Interface, i32, *mut Variant) -> Hr,
    pub host: ObjectOut,
}
#[repr(C)]
pub struct FragmentVtable {
    pub unknown: UnknownVtable,
    pub navigate: extern "system" fn(*mut Interface, i32, *mut *mut Interface) -> Hr,
    pub runtime_id: ArrayOut,
    pub bounds: extern "system" fn(*mut Interface, *mut crate::accessibility::Bounds) -> Hr,
    pub embedded: ArrayOut,
    pub focus: Action,
    pub root: ObjectOut,
}
#[repr(C)]
pub struct RootVtable {
    pub unknown: UnknownVtable,
    pub point: extern "system" fn(*mut Interface, f64, f64, *mut *mut Interface) -> Hr,
    pub focus: ObjectOut,
}
#[repr(C)]
pub struct AdviseVtable {
    pub unknown: UnknownVtable,
    pub added: extern "system" fn(*mut Interface, i32, *mut c_void) -> Hr,
    pub removed: extern "system" fn(*mut Interface, i32, *mut c_void) -> Hr,
}
#[repr(C)]
pub struct InvokeVtable {
    pub unknown: UnknownVtable,
    pub invoke: Action,
}
#[repr(C)]
pub struct ToggleVtable {
    pub unknown: UnknownVtable,
    pub toggle: Action,
    pub state: IntOut,
}
#[repr(C)]
pub struct ValueVtable {
    pub unknown: UnknownVtable,
    pub set: extern "system" fn(*mut Interface, *const u16) -> Hr,
    pub get: extern "system" fn(*mut Interface, *mut *mut u16) -> Hr,
    pub read_only: IntOut,
}
#[repr(C)]
pub struct RangeVtable {
    pub unknown: UnknownVtable,
    pub set: extern "system" fn(*mut Interface, f64) -> Hr,
    pub value: NumberOut,
    pub read_only: IntOut,
    pub max: NumberOut,
    pub min: NumberOut,
    pub large: NumberOut,
    pub small: NumberOut,
}
#[repr(C)]
pub struct SelectionVtable {
    pub unknown: UnknownVtable,
    pub get: ArrayOut,
    pub multiple: IntOut,
    pub required: IntOut,
}
#[repr(C)]
pub struct SelectionItemVtable {
    pub unknown: UnknownVtable,
    pub select: Action,
    pub add: Action,
    pub remove: Action,
    pub selected: IntOut,
    pub container: ObjectOut,
}
#[repr(C)]
pub struct ScrollVtable {
    pub unknown: UnknownVtable,
    pub scroll: extern "system" fn(*mut Interface, i32, i32) -> Hr,
    pub percent: extern "system" fn(*mut Interface, f64, f64) -> Hr,
    pub horizontal_percent: NumberOut,
    pub vertical_percent: NumberOut,
    pub horizontal_size: NumberOut,
    pub vertical_size: NumberOut,
    pub horizontal: IntOut,
    pub vertical: IntOut,
}
#[repr(C)]
pub struct ScrollItemVtable {
    pub unknown: UnknownVtable,
    pub into_view: Action,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[repr(C)]
pub struct TextVtable {
    pub unknown: UnknownVtable,
    pub selection: ArrayOut,
    pub visible: ArrayOut,
    pub child: extern "system" fn(*mut Interface, *mut Interface, *mut *mut Interface) -> Hr,
    pub point: extern "system" fn(*mut Interface, Point, *mut *mut Interface) -> Hr,
    pub document: ObjectOut,
    pub supported_selection: IntOut,
}
#[repr(C)]
pub struct TextRangeVtable {
    pub unknown: UnknownVtable,
    pub clone: ObjectOut,
    pub compare: extern "system" fn(*mut Interface, *mut Interface, *mut i32) -> Hr,
    pub compare_endpoints:
        extern "system" fn(*mut Interface, i32, *mut Interface, i32, *mut i32) -> Hr,
    pub expand: extern "system" fn(*mut Interface, i32) -> Hr,
    pub find_attribute:
        extern "system" fn(*mut Interface, i32, Variant, i32, *mut *mut Interface) -> Hr,
    pub find_text:
        extern "system" fn(*mut Interface, *const u16, i32, i32, *mut *mut Interface) -> Hr,
    pub attribute: extern "system" fn(*mut Interface, i32, *mut Variant) -> Hr,
    pub rectangles: ArrayOut,
    pub enclosing: ObjectOut,
    pub text: extern "system" fn(*mut Interface, i32, *mut *mut u16) -> Hr,
    pub move_range: extern "system" fn(*mut Interface, i32, i32, *mut i32) -> Hr,
    pub move_endpoint: extern "system" fn(*mut Interface, i32, i32, i32, *mut i32) -> Hr,
    pub move_by_range: extern "system" fn(*mut Interface, i32, *mut Interface, i32) -> Hr,
    pub select: Action,
    pub add_selection: Action,
    pub remove_selection: Action,
    pub scroll: extern "system" fn(*mut Interface, i32) -> Hr,
    pub children: ArrayOut,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub union VariantData {
    pub integer: i32,
    pub boolean: i16,
    pub number: f64,
    pub pointer: *mut c_void,
    pub record: [usize; 2],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Variant {
    pub vt: u16,
    pub reserved: [u16; 3],
    pub data: VariantData,
}
impl Default for Variant {
    fn default() -> Self {
        Self {
            vt: 0,
            reserved: [0; 3],
            data: VariantData { record: [0; 2] },
        }
    }
}
impl Variant {
    pub fn integer(value: i32) -> Self {
        Self {
            vt: 3,
            data: VariantData { integer: value },
            ..Self::default()
        }
    }
    pub fn boolean(value: bool) -> Self {
        Self {
            vt: 11,
            data: VariantData {
                boolean: if value { -1 } else { 0 },
            },
            ..Self::default()
        }
    }
    pub fn number(value: f64) -> Self {
        Self {
            vt: 5,
            data: VariantData { number: value },
            ..Self::default()
        }
    }
    pub fn string(value: &str) -> Result<Self, Hr> {
        let value: Vec<_> = value.encode_utf16().collect();
        // SAFETY: SysAllocStringLen copies the bounded UTF-16 buffer.
        let p = unsafe { SysAllocStringLen(value.as_ptr(), value.len() as u32) };
        if p.is_null() {
            Err(OUT_OF_MEMORY)
        } else {
            Ok(Self {
                vt: 8,
                data: VariantData { pointer: p.cast() },
                ..Self::default()
            })
        }
    }
}
#[link(name = "uiautomationcore")]
unsafe extern "system" {
    pub fn UiaGetReservedNotSupportedValue(out: *mut *mut Interface) -> Hr;
    pub fn UiaReturnRawElementProvider(
        hwnd: usize,
        wp: usize,
        lp: isize,
        provider: *mut Interface,
    ) -> isize;
    pub fn UiaHostProviderFromHwnd(hwnd: usize, out: *mut *mut Interface) -> Hr;
    pub fn UiaDisconnectProvider(provider: *mut Interface) -> Hr;
    pub fn UiaClientsAreListening() -> i32;
    pub fn UiaRaiseAutomationEvent(provider: *mut Interface, event: i32) -> Hr;
    pub fn UiaRaiseAutomationPropertyChangedEvent(
        provider: *mut Interface,
        property: i32,
        old: Variant,
        new: Variant,
    ) -> Hr;
    pub fn UiaRaiseStructureChangedEvent(
        provider: *mut Interface,
        kind: i32,
        runtime: *const i32,
        length: i32,
    ) -> Hr;
}
#[link(name = "oleaut32")]
unsafe extern "system" {
    pub fn SysAllocStringLen(value: *const u16, len: u32) -> *mut u16;
    pub fn SysStringLen(value: *const u16) -> u32;
    pub fn VariantClear(value: *mut Variant) -> Hr;
    pub fn SafeArrayCreateVector(vt: u16, lower: i32, count: u32) -> *mut c_void;
    pub fn SafeArrayPutElement(array: *mut c_void, index: *const i32, value: *const c_void) -> Hr;
    pub fn SafeArrayDestroy(array: *mut c_void) -> Hr;
    pub fn SafeArrayGetDim(array: *mut c_void) -> u32;
    pub fn SafeArrayGetVartype(array: *mut c_void, kind: *mut u16) -> Hr;
    pub fn SafeArrayGetLBound(array: *mut c_void, dimension: u32, lower: *mut i32) -> Hr;
    pub fn SafeArrayGetUBound(array: *mut c_void, dimension: u32, upper: *mut i32) -> Hr;
    pub fn SafeArrayGetElement(array: *mut c_void, index: *const i32, value: *mut c_void) -> Hr;
}
#[link(name = "ole32")]
unsafe extern "system" {
    pub fn CoGetApartmentType(kind: *mut i32, qualifier: *mut i32) -> Hr;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetCurrentThreadId() -> u32;
}
#[link(name = "user32")]
unsafe extern "system" {
    pub fn ClientToScreen(hwnd: usize, point: *mut [i32; 2]) -> i32;
    pub fn PostMessageW(hwnd: usize, msg: u32, wp: usize, lp: isize) -> i32;
    pub fn InSendMessageEx(reserved: *const c_void) -> u32;
    pub fn IsWindowEnabled(hwnd: usize) -> i32;
    pub fn GetFocus() -> usize;
    pub fn SetFocus(hwnd: usize) -> usize;
    pub fn GetForegroundWindow() -> usize;
    pub fn SetForegroundWindow(hwnd: usize) -> i32;
    pub fn IsWindowVisible(hwnd: usize) -> i32;
    pub fn IsIconic(hwnd: usize) -> i32;
}
