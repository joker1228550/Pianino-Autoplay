//! ITextProvider / ITextRangeProvider. The range owns an immutable text
//! revision and a reference to its enclosing provider. Every range call checks
//! the live Bridge, element ticket and revision before reading or mutating.
//! Microsoft ABI: UIAutomationCore.h; text/range semantics:
//! https://learn.microsoft.com/windows/win32/winauto/uiauto-implementingtextandtextrange
use super::*;
use crate::accessibility::text::{Document, Span, Text};

struct TextRange {
    interface: Interface,
    references: AtomicU32,
    provider: *mut Interface,
    text: Arc<Text>,
    span: Mutex<Span>,
}
impl Drop for TextRange {
    fn drop(&mut self) {
        super::release(self.provider);
    }
}
fn create(o: &Object, text: Arc<Text>, span: Span) -> *mut Interface {
    let provider = (&o.interfaces[SIMPLE_SLOT] as *const Interface).cast_mut();
    super::add(provider);
    let mut object = Box::new(TextRange {
        interface: Interface {
            vtable: (&TEXT_RANGE_VT as *const TextRangeVtable).cast(),
            object: null_mut(),
        },
        references: AtomicU32::new(1),
        provider,
        text,
        span: Mutex::new(span),
    });
    object.interface.object = (&mut *object as *mut TextRange).cast();
    let out = &mut object.interface as *mut Interface;
    let _ = Box::into_raw(object);
    out
}
fn range_object(p: *mut Interface) -> Result<&'static TextRange, Hr> {
    if p.is_null() {
        return Err(POINTER);
    }
    // Foreign providers/proxies are valid COM inputs, not our Rust allocation.
    // Read only the ABI's first word before deciding whether object exists.
    let table = unsafe { p.cast::<*const c_void>().read() };
    if table != (&TEXT_RANGE_VT as *const TextRangeVtable).cast() {
        return Err(INVALID_ARGUMENT);
    }
    unsafe { (*p).object.cast::<TextRange>().as_ref().ok_or(POINTER) }
}
// Text range reads need only the presentation flags and one retained
// document Arc. Never duplicate the entire editor value/help/identity.
struct Presentation {
    read_only: bool,
    offscreen: bool,
}

fn document_state(
    p: *mut Interface,
    missing: Hr,
) -> Result<(&'static Object, Presentation, Arc<Document>), Hr> {
    let (o, (mut flags, document)) = read_live(p, |n| {
        (
            Presentation {
                read_only: n.read_only,
                offscreen: n.offscreen,
            },
            n.text.clone(),
        )
    })?;
    let document = document.ok_or(missing)?;
    if o.bridge.hwnd != 0 {
        flags.offscreen |= unsafe {
            ffi::IsIconic(o.bridge.hwnd) != 0 || ffi::IsWindowVisible(o.bridge.hwnd) == 0
        };
    }
    Ok((o, flags, document))
}

type LiveRange = (
    &'static TextRange,
    &'static Object,
    Presentation,
    Arc<Document>,
    Span,
);
fn current(p: *mut Interface) -> Result<LiveRange, Hr> {
    let r = range_object(p)?;
    let (o, node, document) = document_state(r.provider, UNAVAILABLE)?;
    if !Arc::ptr_eq(&r.text, &document.text) {
        return Err(UNAVAILABLE);
    }
    let span = *r.span.lock().unwrap_or_else(|e| e.into_inner());
    if !document.valid(span) {
        return Err(UNAVAILABLE);
    }
    Ok((r, o, node, document, span))
}
fn sibling(o: &Object, text: &Arc<Text>, target: *mut Interface) -> Result<Span, Hr> {
    let (_, other, _, document, span) = current(target)?;
    if !Arc::ptr_eq(&o.bridge, &other.bridge)
        || o.ticket != other.ticket
        || !Arc::ptr_eq(text, &document.text)
    {
        return Err(INVALID_ARGUMENT);
    }
    Ok(span)
}
fn update(range: &TextRange, span: Span) {
    *range.span.lock().unwrap_or_else(|e| e.into_inner()) = span;
}
extern "system" fn range_add(p: *mut Interface) -> u32 {
    range_object(p).map_or(0, |r| r.references.fetch_add(1, Ordering::Relaxed) + 1)
}
extern "system" fn range_release(p: *mut Interface) -> u32 {
    let Ok(r) = range_object(p) else {
        return 0;
    };
    let left = r.references.fetch_sub(1, Ordering::Release) - 1;
    if left == 0 {
        std::sync::atomic::fence(Ordering::Acquire);
        // SAFETY: final COM reference; the retained element and snapshot are
        // owned allocations whose release requires no App/window access.
        unsafe {
            drop(Box::from_raw((*p).object.cast::<TextRange>()));
        }
    }
    left
}
extern "system" fn range_query(p: *mut Interface, id: *const Guid, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 || id.is_null() {
            return POINTER;
        }
        if range_object(p).is_err() {
            return POINTER;
        }
        if unsafe { *id != UNKNOWN && *id != TEXT_RANGE } {
            return NO_INTERFACE;
        }
        range_add(p);
        write(out, p.cast())
    })
}
fn provider_document(
    p: *mut Interface,
) -> Result<(&'static Object, Presentation, Arc<Document>), Hr> {
    document_state(p, NOT_SUPPORTED)
}
fn range_array(o: &Object, d: &Document, span: Span, out: *mut *mut c_void) -> Hr {
    if write(out, null_mut()) < 0 {
        return POINTER;
    }
    // VT_UNKNOWN SAFEARRAY takes its own AddRef, including on rollback.
    unsafe {
        let array = SafeArrayCreateVector(13, 0, 1);
        if array.is_null() {
            return OUT_OF_MEMORY;
        }
        let p = create(o, d.text.clone(), span);
        let hr = SafeArrayPutElement(array, &0, p.cast());
        range_release(p);
        if hr < 0 {
            SafeArrayDestroy(array);
            return hr;
        }
        write(out, array)
    }
}
extern "system" fn selection(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match provider_document(p) {
            Ok((o, _, d)) => range_array(o, &d, d.selection, out),
            Err(e) => e,
        }
    })
}
extern "system" fn visible(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match provider_document(p) {
            Ok((o, n, d)) => range_array(
                o,
                &d,
                if n.offscreen {
                    Span::new(d.visible.start, d.visible.start)
                } else {
                    d.visible
                },
                out,
            ),
            Err(e) => e,
        }
    })
}
extern "system" fn document(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match provider_document(p) {
            Ok((o, _, d)) => write(out, create(o, d.text.clone(), d.whole())),
            Err(e) => e,
        }
    })
}
extern "system" fn supported(p: *mut Interface, out: *mut i32) -> Hr {
    protect(|| {
        if write(out, 0) < 0 {
            return POINTER;
        }
        match provider_document(p) {
            Ok(_) => write(out, 1),
            Err(e) => e,
        }
    })
}
extern "system" fn child(p: *mut Interface, _: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match provider_document(p) {
            Ok(_) => INVALID_ARGUMENT,
            Err(e) => e,
        }
    })
}
extern "system" fn point(p: *mut Interface, point: Point, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let (o, n, d) = match provider_document(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if !point.x.is_finite() || !point.y.is_finite() {
            return INVALID_ARGUMENT;
        }
        if n.offscreen {
            return INVALID_OPERATION;
        }
        write(out, create(o, d.text.clone(), d.point(point.x, point.y)))
    })
}
extern "system" fn clone_range(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match current(p) {
            Ok((_, o, _, d, s)) => write(out, create(o, d.text.clone(), s)),
            Err(e) => e,
        }
    })
}
extern "system" fn compare(p: *mut Interface, other: *mut Interface, out: *mut i32) -> Hr {
    protect(|| {
        if write(out, 0) < 0 {
            return POINTER;
        }
        let (_, o, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        match sibling(o, &d.text, other) {
            Ok(t) => write(out, i32::from(s == t)),
            Err(e) => e,
        }
    })
}
extern "system" fn compare_endpoints(
    p: *mut Interface,
    endpoint: i32,
    other: *mut Interface,
    target: i32,
    out: *mut i32,
) -> Hr {
    protect(|| {
        if write(out, 0) < 0 {
            return POINTER;
        }
        let (_, o, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let t = match sibling(o, &d.text, other) {
            Ok(t) => t,
            Err(e) => return e,
        };
        match (s.endpoint(endpoint), t.endpoint(target)) {
            (Some(a), Some(b)) => write(out, a as i32 - b as i32),
            _ => INVALID_ARGUMENT,
        }
    })
}
extern "system" fn expand(p: *mut Interface, unit: i32) -> Hr {
    protect(|| {
        let (r, _, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        match d.expand(s, unit) {
            Some(s) => {
                update(r, s);
                OK
            }
            None => INVALID_ARGUMENT,
        }
    })
}
extern "system" fn find_attribute(
    p: *mut Interface,
    id: i32,
    value: Variant,
    _: i32,
    out: *mut *mut Interface,
) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let (_, o, n, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if !matches!(id, 40013 | 40015) {
            return NOT_SUPPORTED;
        }
        if value.vt != 11 {
            return INVALID_ARGUMENT;
        }
        let expected = id == 40015 && n.read_only;
        if unsafe { (value.data.boolean != 0) == expected } {
            write(out, create(o, d.text.clone(), s))
        } else {
            OK
        }
    })
}
extern "system" fn find_text(
    p: *mut Interface,
    value: *const u16,
    backwards: i32,
    ignore_case: i32,
    out: *mut *mut Interface,
) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let (_, o, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if value.is_null() {
            return INVALID_ARGUMENT;
        }
        // BSTR is length-prefixed; embedded NUL belongs to the actual source.
        let len = unsafe { SysStringLen(value) } as usize;
        if len == 0 || len > crate::notes::pad::MAX_BYTES {
            return INVALID_ARGUMENT;
        }
        let units = unsafe { std::slice::from_raw_parts(value, len) };
        let needle = match String::from_utf16(units) {
            Ok(v) => v,
            Err(_) => return INVALID_ARGUMENT,
        };
        match d.find(s, &needle, backwards != 0, ignore_case != 0) {
            Some(s) => write(out, create(o, d.text.clone(), s)),
            None => OK,
        }
    })
}
extern "system" fn attribute(p: *mut Interface, id: i32, out: *mut Variant) -> Hr {
    protect(|| {
        if write(out, Variant::default()) < 0 {
            return POINTER;
        }
        let (_, _, node, _, _) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        match id {
            40015 => write(out, Variant::boolean(node.read_only)),
            40013 => write(out, Variant::boolean(false)),
            _ => {
                let mut value = null_mut();
                let hr = unsafe { UiaGetReservedNotSupportedValue(&mut value) };
                if hr < 0 {
                    return hr;
                }
                write(
                    out,
                    Variant {
                        vt: 13,
                        data: VariantData {
                            pointer: value.cast(),
                        },
                        ..Variant::default()
                    },
                )
            }
        }
    })
}
extern "system" fn rectangles(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let (_, _, node, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let rects = if node.offscreen {
            vec![]
        } else {
            d.rectangles(s)
        };
        unsafe {
            let a = SafeArrayCreateVector(5, 0, (rects.len() * 4) as u32);
            if a.is_null() {
                return OUT_OF_MEMORY;
            }
            for (i, b) in rects.iter().enumerate() {
                for (j, value) in [b.x, b.y, b.width, b.height].iter().enumerate() {
                    let hr =
                        SafeArrayPutElement(a, &((i * 4 + j) as i32), (value as *const f64).cast());
                    if hr < 0 {
                        SafeArrayDestroy(a);
                        return hr;
                    }
                }
            }
            write(out, a)
        }
    })
}
extern "system" fn enclosing(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match current(p) {
            Ok((r, _, _, _, _)) => {
                super::add(r.provider);
                write(out, r.provider)
            }
            Err(e) => e,
        }
    })
}
extern "system" fn get_text(p: *mut Interface, max: i32, out: *mut *mut u16) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let (_, _, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let Some(units) = d.get_text(s, max) else {
            return INVALID_ARGUMENT;
        };
        let value = unsafe { SysAllocStringLen(units.as_ptr(), units.len() as u32) };
        if value.is_null() {
            OUT_OF_MEMORY
        } else {
            write(out, value)
        }
    })
}
extern "system" fn move_range(p: *mut Interface, unit: i32, count: i32, out: *mut i32) -> Hr {
    protect(|| {
        if write(out, 0) < 0 {
            return POINTER;
        }
        let (r, _, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        match d.move_range(s, unit, count) {
            Some((s, n)) => {
                update(r, s);
                write(out, n)
            }
            None => INVALID_ARGUMENT,
        }
    })
}
extern "system" fn move_endpoint(
    p: *mut Interface,
    endpoint: i32,
    unit: i32,
    count: i32,
    out: *mut i32,
) -> Hr {
    protect(|| {
        if write(out, 0) < 0 {
            return POINTER;
        }
        let (r, _, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        match d.move_endpoint(s, endpoint, unit, count) {
            Some((s, n)) => {
                update(r, s);
                write(out, n)
            }
            None => INVALID_ARGUMENT,
        }
    })
}
extern "system" fn move_by_range(
    p: *mut Interface,
    endpoint: i32,
    other: *mut Interface,
    target: i32,
) -> Hr {
    protect(|| {
        let (r, o, _, d, mut s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let t = match sibling(o, &d.text, other) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let Some(at) = t.endpoint(target) else {
            return INVALID_ARGUMENT;
        };
        if !s.set(endpoint, at) {
            return INVALID_ARGUMENT;
        }
        update(r, s);
        OK
    })
}
fn select_range(p: *mut Interface, multiple: bool) -> Hr {
    protect(|| {
        let (_, o, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if multiple && !s.empty() {
            return INVALID_OPERATION;
        }
        operation(
            (&o.interfaces[0] as *const Interface).cast_mut(),
            actions::Operation::TextSelect(d.text.clone(), s),
        )
    })
}
extern "system" fn select(p: *mut Interface) -> Hr {
    select_range(p, false)
}
extern "system" fn multiple(p: *mut Interface) -> Hr {
    select_range(p, true)
}
extern "system" fn scroll(p: *mut Interface, top: i32) -> Hr {
    protect(|| {
        let (_, o, _, d, s) = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        operation(
            (&o.interfaces[0] as *const Interface).cast_mut(),
            actions::Operation::TextScroll(d.text.clone(), s, top != 0),
        )
    })
}
extern "system" fn children(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        if let Err(e) = current(p) {
            return e;
        }
        let a = unsafe { SafeArrayCreateVector(13, 0, 0) };
        if a.is_null() {
            OUT_OF_MEMORY
        } else {
            write(out, a)
        }
    })
}
pub(super) static TEXT_VT: TextVtable = TextVtable {
    unknown: unknown(),
    selection,
    visible,
    child,
    point,
    document,
    supported_selection: supported,
};
static TEXT_RANGE_VT: TextRangeVtable = TextRangeVtable {
    unknown: UnknownVtable {
        query: range_query,
        add: range_add,
        release: range_release,
    },
    clone: clone_range,
    compare,
    compare_endpoints,
    expand,
    find_attribute,
    find_text,
    attribute,
    rectangles,
    enclosing,
    text: get_text,
    move_range,
    move_endpoint,
    move_by_range,
    select,
    add_selection: multiple,
    remove_selection: multiple,
    scroll,
    children,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{accessibility::Scene, notes::pad::Pad};
    #[link(name = "oleaut32")]
    unsafe extern "system" {
        fn SafeArrayGetElement(array: *mut c_void, index: *const i32, out: *mut c_void) -> Hr;
        fn SafeArrayGetVartype(array: *mut c_void, out: *mut u16) -> Hr;
        fn SafeArrayGetLBound(array: *mut c_void, dimension: u32, out: *mut i32) -> Hr;
        fn SafeArrayGetUBound(array: *mut c_void, dimension: u32, out: *mut i32) -> Hr;
    }
    fn node(id: &str, pad: &Pad) -> Node {
        let mut n = Node::new(id, "Текст", Role::Edit, Bounds::default());
        n.text = Some(Arc::new(Document {
            text: pad.accessible_text(),
            lines: pad.accessible_lines(),
            selection: Span::default(),
            caret: 0,
            visible: Span::new(0, pad.to_utf16(pad.text().len())),
            cells: vec![],
        }));
        n.focusable = true;
        n
    }
    fn fixture(pad: &Pad) -> (Arc<Bridge>, *mut Object, *mut Interface) {
        let n = node("source.text", pad);
        let mut state = Published::default();
        assert!(state.publish(Scene {
            context: "document".into(),
            nodes: vec![
                Node::new("pianino.studio", "Студия", Role::Pane, Bounds::default()),
                n.clone()
            ]
        }));
        let ticket = state.ticket(&n.id).unwrap();
        let bridge = Arc::new(Bridge {
            hwnd: 0,
            thread: unsafe { ffi::GetCurrentThreadId() },
            state: Mutex::new(state),
            ci_callbacks: None,
            ci_lifetime: None,
        });
        let o = super::super::create(bridge.clone(), ticket, &n);
        let mut r = null_mut();
        assert_eq!(document(interface(o, TEXT_SLOT), &mut r), OK);
        (bridge, o, r)
    }
    fn read(p: *mut Interface, max: i32) -> String {
        let mut result = null_mut();
        assert_eq!(get_text(p, max, &mut result), OK);
        let text = unsafe {
            String::from_utf16(std::slice::from_raw_parts(
                result,
                SysStringLen(result) as usize,
            ))
            .unwrap()
        };
        let mut value = Variant {
            vt: 8,
            data: VariantData {
                pointer: result.cast(),
            },
            ..Variant::default()
        };
        unsafe {
            VariantClear(&mut value);
        }
        text
    }
    #[test]
    fn text_com_abi_identity_bstr_bounds_and_independent_clone_ownership() {
        assert_eq!(
            std::mem::size_of::<TextVtable>(),
            9 * std::mem::size_of::<usize>()
        );
        assert_eq!(
            std::mem::size_of::<TextRangeVtable>(),
            21 * std::mem::size_of::<usize>()
        );
        let (_, o, r) = fixture(&Pad::new("я😀e\u{301}\r\nnext".into()));
        let mut p = null_mut();
        assert_eq!(pattern(interface(o, SIMPLE_SLOT), 10014, &mut p), OK);
        assert_eq!(p, interface(o, TEXT_SLOT));
        super::super::release(p);
        let mut id = null_mut();
        assert_eq!(range_query(r, &UNKNOWN, &mut id), OK);
        assert_eq!(id, r.cast());
        range_release(id.cast());
        assert_eq!(range_query(r, &TEXT, &mut id), NO_INTERFACE);
        assert!(id.is_null());
        assert_eq!(read(r, 2), "я");
        assert_eq!(read(r, 3), "я😀");
        let mut invalid = null_mut();
        assert_eq!(get_text(r, -2, &mut invalid), INVALID_ARGUMENT);
        assert!(invalid.is_null());
        let mut clone = null_mut();
        assert_eq!(clone_range(r, &mut clone), OK);
        let mut moved = 0;
        assert_eq!(move_endpoint(clone, 1, 0, -4, &mut moved), OK);
        assert_eq!(moved, -4);
        assert_eq!(read(r, -1), "я😀e\u{301}\r\nnext");
        assert_ne!(read(clone, -1), read(r, -1));
        release_owner(o);
        range_release(r);
        // Clone retains the enclosing object after both independent owners go.
        assert!(!read(clone, -1).is_empty());
        range_release(clone);
    }
    #[test]
    fn text_safearray_ranges_survive_array_release_with_exact_com_ownership() {
        let raw = "я😀e\u{301}\r\nnext";
        let (_, o, document) = fixture(&Pad::new(raw.into()));
        for (get, expected) in [(selection as ArrayOut, ""), (visible as ArrayOut, raw)] {
            let mut array = null_mut();
            assert_eq!(get(interface(o, TEXT_SLOT), &mut array), OK);
            let mut kind = 0;
            let (mut first, mut last) = (-1, -1);
            let mut retained: *mut Interface = null_mut();
            unsafe {
                assert_eq!(SafeArrayGetVartype(array, &mut kind), OK);
                assert_eq!(SafeArrayGetLBound(array, 1, &mut first), OK);
                assert_eq!(SafeArrayGetUBound(array, 1, &mut last), OK);
                assert_eq!((kind, first, last), (13, 0, 0));
                assert_eq!(
                    SafeArrayGetElement(array, &0, (&mut retained as *mut *mut Interface).cast()),
                    OK
                );
            }
            let range = range_object(retained).unwrap();
            assert_eq!(range.references.load(Ordering::Acquire), 2);
            let mut unknown = null_mut();
            assert_eq!(range_query(retained, &UNKNOWN, &mut unknown), OK);
            assert_eq!(unknown, retained.cast());
            assert_eq!(range.references.load(Ordering::Acquire), 3);
            assert_eq!(range_release(unknown.cast()), 2);
            let mut typed = null_mut();
            assert_eq!(range_query(retained, &TEXT_RANGE, &mut typed), OK);
            assert_eq!(typed, retained.cast());
            assert_eq!(range_release(typed.cast()), 2);
            unsafe {
                assert_eq!(SafeArrayDestroy(array), OK);
            }
            assert_eq!(range.references.load(Ordering::Acquire), 1);
            assert_eq!(read(retained, -1), expected);
            let mut clone = null_mut();
            assert_eq!(clone_range(retained, &mut clone), OK);
            assert_eq!(range_release(retained), 0);
            assert_eq!(read(clone, -1), expected);
            assert_eq!(range_release(clone), 0);
            eprintln!(
                "TEXT_SAFEARRAY_PASS vt=13 bounds=0..0 refs=2,3,2,1 retained_utf16={}",
                expected.encode_utf16().count()
            );
        }
        range_release(document);
        release_owner(o);
    }
    #[test]
    fn every_text_range_method_refuses_retired_revision_and_new_pattern_is_live() {
        let mut pad = Pad::new("old 😀".into());
        let (bridge, o, r) = fixture(&pad);
        pad.select_all();
        pad.replace("new").unwrap();
        let mut next = bridge.lock().scene.clone();
        next.nodes[1] = node("source.text", &pad);
        bridge.lock().publish(next);
        let mut fresh = null_mut();
        assert_eq!(document(interface(o, TEXT_SLOT), &mut fresh), OK);
        assert_eq!(read(fresh, -1), "new");
        let mut pointer = null_mut();
        let mut array = null_mut();
        let mut number = 0;
        let mut value = Variant::default();
        let mut string = null_mut();
        let needle = Variant::string("x").unwrap();
        let calls = [
            clone_range(r, &mut pointer),
            compare(r, r, &mut number),
            compare_endpoints(r, 0, r, 1, &mut number),
            expand(r, 0),
            find_attribute(r, 40015, Variant::boolean(false), 0, &mut pointer),
            find_text(r, unsafe { needle.data.pointer.cast() }, 0, 0, &mut pointer),
            attribute(r, 40015, &mut value),
            rectangles(r, &mut array),
            enclosing(r, &mut pointer),
            get_text(r, -1, &mut string),
            move_range(r, 0, 1, &mut number),
            move_endpoint(r, 0, 0, 1, &mut number),
            move_by_range(r, 0, r, 1),
            select(r),
            multiple(r),
            scroll(r, 1),
            children(r, &mut array),
            compare(fresh, r, &mut number),
        ];
        assert!(calls.iter().all(|&hr| hr == UNAVAILABLE), "{calls:?}");
        assert!(pointer.is_null() && array.is_null() && string.is_null());
        let mut needle = needle;
        unsafe {
            VariantClear(&mut needle);
        }
        bridge.lock().close();
        assert_eq!(children(fresh, &mut array), UNAVAILABLE);
        range_release(r);
        range_release(fresh);
        release_owner(o);
    }
    #[test]
    fn text_range_comparisons_require_same_bridge_node_and_revision() {
        let pad = Pad::new("same".into());
        let (a, oa, ra) = fixture(&pad);
        let (_, ob, rb) = fixture(&pad);
        let mut equal = 0;
        assert_eq!(compare(ra, rb, &mut equal), INVALID_ARGUMENT);
        assert_eq!(
            compare_endpoints(ra, 0, rb, 1, &mut equal),
            INVALID_ARGUMENT
        );
        assert_eq!(move_by_range(ra, 0, rb, 1), INVALID_ARGUMENT);
        let second = node("source.other", &pad);
        let mut scene = a.lock().scene.clone();
        scene.nodes.push(second.clone());
        a.lock().publish(scene);
        let ticket = a.lock().ticket(&second.id).unwrap();
        let other = super::super::create(a.clone(), ticket, &second);
        let mut rc = null_mut();
        assert_eq!(document(interface(other, TEXT_SLOT), &mut rc), OK);
        assert_eq!(compare(ra, rc, &mut equal), INVALID_ARGUMENT);
        // A foreign COM interface has only the ABI vtable word. It must never
        // be interpreted as a TextRange's second, private object pointer.
        assert_eq!(
            compare(ra, interface(oa, SIMPLE_SLOT), &mut equal),
            INVALID_ARGUMENT
        );
        let mut scene = a.lock().scene.clone();
        scene.context = "replacement".into();
        a.lock().publish(scene);
        assert_eq!(compare(ra, ra, &mut equal), UNAVAILABLE);
        for r in [ra, rb, rc] {
            range_release(r);
        }
        for o in [oa, ob, other] {
            release_owner(o);
        }
    }
    #[test]
    fn text_attributes_are_typed_and_disabled_mutations_refuse_before_dispatch() {
        let (bridge, o, r) = fixture(&Pad::new("one".into()));
        let mut value = Variant::default();
        assert_eq!(attribute(r, 40015, &mut value), OK);
        assert_eq!(value.vt, 11);
        assert_eq!(unsafe { value.data.boolean }, 0);
        let mut next = bridge.lock().scene.clone();
        next.nodes[1].enabled = false;
        bridge.lock().publish(next);
        assert_eq!(select(r), NOT_ENABLED);
        assert_eq!(scroll(r, 1), NOT_ENABLED);
        assert_eq!(read(r, -1), "one");
        let mut ignored = 0;
        assert_eq!(move_endpoint(r, 2, 0, 1, &mut ignored), INVALID_ARGUMENT);
        let mut array = null_mut();
        assert_eq!(children(r, &mut array), OK);
        unsafe {
            SafeArrayDestroy(array);
        }
        let raw = r as usize;
        assert_eq!(
            std::thread::spawn(move || {
                let mut out = null_mut();
                get_text(raw as *mut Interface, -1, &mut out)
            })
            .join()
            .unwrap(),
            WRONG_THREAD
        );
        range_release(r);
        release_owner(o);
    }
}
