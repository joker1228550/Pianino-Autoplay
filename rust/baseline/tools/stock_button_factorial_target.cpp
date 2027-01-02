// Standalone distinct feasibility: standard BS_PUSHBUTTON paint-only, actual child HWNDs, one root-only
// custom provider, direct property annotations; no ghost custom child nodes.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <initguid.h>
#include <UIAutomation.h>
#include <oleacc.h>
#include <commctrl.h>
#include <atomic>
#include <vector>
#include <string>
#include <cstdio>
#include <algorithm>
#pragma comment(linker,"/manifestdependency:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\"")
constexpr UINT METRIC=WM_APP+1;
static HWND host=nullptr,findWnd=nullptr;
static HBRUSH bg=nullptr;
static HFONT font=nullptr;
static IAccPropServices* props=nullptr;
static int mode=0,actions=0,annotationOk=0,clearOk=0,paintCount=0;
static std::atomic<int> rootCreated{0},rootDropped{0},rootDisconnected{0},rootErrors{0};
struct Root final:IRawElementProviderSimple,IRawElementProviderFragment,IRawElementProviderFragmentRoot{
    std::atomic<ULONG> refs{1};
    bool live=true,disconnecting=false;
    Root(){++rootCreated;}~Root(){++rootDropped;}
    IFACEMETHODIMP QueryInterface(REFIID id,void** out)override{
        if(!out)return E_POINTER;*out=nullptr;
        if(id==IID_IUnknown||id==__uuidof(IRawElementProviderSimple))*out=static_cast<IRawElementProviderSimple*>(this);
        else if(id==__uuidof(IRawElementProviderFragment))*out=static_cast<IRawElementProviderFragment*>(this);
        else if(id==__uuidof(IRawElementProviderFragmentRoot))*out=static_cast<IRawElementProviderFragmentRoot*>(this);
        if(!*out)return E_NOINTERFACE;AddRef();return S_OK;
    }
    IFACEMETHODIMP_(ULONG) AddRef()override{return ++refs;}
    IFACEMETHODIMP_(ULONG) Release()override{auto n=--refs;if(!n)delete this;return n;}
    IFACEMETHODIMP get_ProviderOptions(ProviderOptions* out)override{
        if(!out)return E_POINTER;*out=static_cast<ProviderOptions>(ProviderOptions_ServerSideProvider|ProviderOptions_UseComThreading);return S_OK;
    }
    IFACEMETHODIMP GetPatternProvider(PATTERNID,IUnknown** out)override{if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;}
    IFACEMETHODIMP GetPropertyValue(PROPERTYID p,VARIANT* out)override{
        if(!out)return E_POINTER;VariantInit(out);if(!live&&!(disconnecting&&p==UIA_NativeWindowHandlePropertyId))return UIA_E_ELEMENTNOTAVAILABLE;
        switch(p){
        case UIA_AutomationIdPropertyId:case UIA_NamePropertyId:case UIA_ClassNamePropertyId:
            out->vt=VT_BSTR;out->bstrVal=SysAllocString(p==UIA_AutomationIdPropertyId?L"pianino.studio":p==UIA_NamePropertyId?L"Native search capability":L"Pianino.NativeSearch.Root");return out->bstrVal?S_OK:E_OUTOFMEMORY;
        case UIA_ControlTypePropertyId:out->vt=VT_I4;out->lVal=UIA_WindowControlTypeId;break;
        case UIA_ProcessIdPropertyId:out->vt=VT_I4;out->lVal=GetCurrentProcessId();break;
        case UIA_NativeWindowHandlePropertyId:out->vt=VT_I4;out->lVal=static_cast<LONG>(reinterpret_cast<LONG_PTR>(host));break;
        case UIA_IsControlElementPropertyId:case UIA_IsContentElementPropertyId:out->vt=VT_BOOL;out->boolVal=VARIANT_TRUE;break;
        case UIA_IsEnabledPropertyId:out->vt=VT_BOOL;out->boolVal=IsWindowEnabled(host)?VARIANT_TRUE:VARIANT_FALSE;break;
        }
        return S_OK;
    }
    IFACEMETHODIMP get_HostRawElementProvider(IRawElementProviderSimple** out)override{
        if(!out)return E_POINTER;*out=nullptr;return (live||disconnecting)?UiaHostProviderFromHwnd(host,out):UIA_E_ELEMENTNOTAVAILABLE;
    }
    // There are deliberately NO custom child provider objects. Windows'
    // own HWND providers must expose real children via its host structure.
    IFACEMETHODIMP Navigate(NavigateDirection,IRawElementProviderFragment** out)override{
        if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;
    }
    IFACEMETHODIMP GetRuntimeId(SAFEARRAY** out)override{if(!out)return E_POINTER;*out=nullptr;return (live||disconnecting)?S_OK:UIA_E_ELEMENTNOTAVAILABLE;}
    IFACEMETHODIMP get_BoundingRectangle(UiaRect* out)override{
        if(!out)return E_POINTER;if(!live)return UIA_E_ELEMENTNOTAVAILABLE;RECT r{};GetWindowRect(host,&r);*out={double(r.left),double(r.top),double(r.right-r.left),double(r.bottom-r.top)};return S_OK;
    }
    IFACEMETHODIMP GetEmbeddedFragmentRoots(SAFEARRAY** out)override{if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;}
    IFACEMETHODIMP SetFocus()override{if(!live)return UIA_E_ELEMENTNOTAVAILABLE;if(!IsWindowEnabled(host))return UIA_E_ELEMENTNOTENABLED;::SetFocus(host);return S_OK;}
    IFACEMETHODIMP get_FragmentRoot(IRawElementProviderFragmentRoot** out)override{
        if(!out)return E_POINTER;*out=nullptr;if(!live&&!disconnecting)return UIA_E_ELEMENTNOTAVAILABLE;*out=this;AddRef();return S_OK;
    }
    IFACEMETHODIMP ElementProviderFromPoint(double,double,IRawElementProviderFragment** out)override{if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;}
    IFACEMETHODIMP GetFocus(IRawElementProviderFragment** out)override{if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;}
};
static Root* root=nullptr;

static bool highContrast(){
    HIGHCONTRASTW hc{sizeof(HIGHCONTRASTW)};
    return SystemParametersInfoW(SPI_GETHIGHCONTRAST,sizeof hc,&hc,0)&&(hc.dwFlags&HCF_HIGHCONTRASTON);
}
static void paintButton(HWND h,HDC dc){
    RECT rc{};if(!dc||!GetClientRect(h,&rc))return;
    FillRect(dc,&rc,bg);int saved=SaveDC(dc);
    SelectObject(dc,GetStockObject(DC_BRUSH));SelectObject(dc,GetStockObject(DC_PEN));
    bool focused=GetFocus()==h;bool enabled=IsWindowEnabled(h)!=FALSE;
    bool pressed=(SendMessageW(h,BM_GETSTATE,0,0)&BST_PUSHED)!=0;
    SetDCBrushColor(dc,pressed?RGB(27,67,81):RGB(20,48,61));
    SetDCPenColor(dc,focused?RGB(175,128,255):RGB(43,54,73));
    RoundRect(dc,rc.left,rc.top,rc.right,rc.bottom,9,9);
    wchar_t label[256]{};GetWindowTextW(h,label,256);
    SelectObject(dc,font);SetBkMode(dc,TRANSPARENT);
    SetTextColor(dc,enabled?RGB(98,230,238):RGB(120,129,158));
    DrawTextW(dc,label,-1,&rc,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);
    if(focused){RECT focus=rc;InflateRect(&focus,-4,-4);DrawFocusRect(dc,&focus);}
    if(saved)RestoreDC(dc,saved);
}
static LRESULT CALLBACK PushPaint(HWND h,UINT m,WPARAM w,LPARAM l,UINT_PTR id,DWORD_PTR){
    // The stock BUTTON owns all accessibility, BM_CLICK, keyboard, focus,
    // and state messages. The subclass only replaces paint, never WM_GETOBJECT.
    bool hc=highContrast();
    if(m==WM_NCDESTROY){RemoveWindowSubclass(h,PushPaint,id);}
    else if(!hc){
        if(m==WM_PAINT){++paintCount;PAINTSTRUCT ps{};auto dc=BeginPaint(h,&ps);paintButton(h,dc);EndPaint(h,&ps);return 0;}
        if(m==WM_PRINTCLIENT&&(!(l&PRF_CHECKVISIBLE)||IsWindowVisible(h))){paintButton(h,reinterpret_cast<HDC>(w));return 0;}
        if(m==WM_ERASEBKGND)return 1;
    }
    auto r=DefSubclassProc(h,m,w,l);
    if(!hc&&(m==WM_SETFOCUS||m==WM_KILLFOCUS||m==WM_ENABLE||m==WM_SETTEXT||m==WM_SETFONT||
        m==BM_SETSTATE||m==WM_KEYDOWN||m==WM_KEYUP||m==WM_LBUTTONDOWN||m==WM_LBUTTONUP))
       InvalidateRect(h,nullptr,TRUE);
    return r;
}

static LRESULT CALLBACK Proc(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_GETOBJECT&&static_cast<LONG>(l)==UiaRootObjectId&&root){
        root->AddRef();auto r=UiaReturnRawElementProvider(h,w,l,static_cast<IRawElementProviderSimple*>(root));root->Release();return r;
    }
    if(m==METRIC){switch(w){
        case 0:return mode;
        case 1:return reinterpret_cast<LRESULT>(findWnd);
        case 2:return actions;
        case 3:return annotationOk;
        case 4:return paintCount;
        default:return -1;
    }}
    if(m==WM_COMMAND&&LOWORD(w)==101&&HIWORD(w)==BN_CLICKED&&reinterpret_cast<HWND>(l)==findWnd){++actions;return 0;}
    if(m==WM_CLOSE){PostQuitMessage(0);return 0;}
    if(m==WM_DESTROY){UiaReturnRawElementProvider(h,0,0,nullptr);PostQuitMessage(0);return 0;}
    return DefWindowProcW(h,m,w,l);
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2)return 1;mode=_wtoi(argv[1]);if(mode<0||mode>31||((mode&4)&&(mode&24))||((mode&24)==24))return 1;
    INITCOMMONCONTROLSEX cc{sizeof cc,ICC_STANDARD_CLASSES};if(!InitCommonControlsEx(&cc))return 2;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 3;
    if((mode&28)&&FAILED(CoCreateInstance(CLSID_AccPropServices,nullptr,CLSCTX_INPROC_SERVER,IID_IAccPropServices,reinterpret_cast<void**>(&props))))return 4;
    bg=CreateSolidBrush(RGB(16,20,37));
    font=CreateFontW(-16,0,0,0,600,FALSE,FALSE,FALSE,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,0,L"Segoe UI");
    WNDCLASSW wc{};wc.lpfnWndProc=Proc;wc.hInstance=GetModuleHandleW(nullptr);wc.lpszClassName=L"Pianino.NativeSearch.Root";wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);wc.hbrBackground=bg;
    if(!RegisterClassW(&wc))return 5;
    host=CreateWindowW(wc.lpszClassName,L"Native search capability",WS_OVERLAPPEDWINDOW,CW_USEDEFAULT,CW_USEDEFAULT,560,360,nullptr,nullptr,wc.hInstance,nullptr);
    if(!host)return 6;
    if(mode&1)root=new Root();
    findWnd=CreateWindowExW(0,L"BUTTON",L"Команды и настройки · Ctrl+K",WS_CHILD|WS_TABSTOP|BS_PUSHBUTTON,220,24,270,34,host,
        reinterpret_cast<HMENU>(static_cast<INT_PTR>(101)),wc.hInstance,nullptr);
    if(!findWnd)return 7;
    if(mode&28){
        HRESULT a=(mode&12)?props->SetHwndPropStr(findWnd,OBJID_CLIENT,CHILDID_SELF,AutomationId_Property_GUID,L"controls.find"):S_OK;
        HRESULT b=(mode&20)?props->SetHwndPropStr(findWnd,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_NAME,L"Поиск команд и настроек"):S_OK;
        if(FAILED(a)||FAILED(b))return 8;annotationOk=1;
    }
    if((mode&2)&&!SetWindowSubclass(findWnd,PushPaint,2,0))return 9;
    SendMessageW(findWnd,WM_SETFONT,reinterpret_cast<WPARAM>(font),FALSE);
    ShowWindow(findWnd,SW_SHOW);ShowWindow(host,SW_SHOW);SetForegroundWindow(host);SetFocus(findWnd);UpdateWindow(findWnd);
    int code=0;MSG msg{};
    while(true){BOOL r=GetMessageW(&msg,nullptr,0,0);if(r<=0){if(r<0)code=10;break;}TranslateMessage(&msg);DispatchMessageW(&msg);}
    if(props){MSAAPROPID ids[]={AutomationId_Property_GUID,PROPID_ACC_NAME};if(SUCCEEDED(props->ClearHwndProps(findWnd,OBJID_CLIENT,CHILDID_SELF,ids,2)))clearOk=1;}
    if(IsWindow(findWnd))DestroyWindow(findWnd);findWnd=nullptr;
    if(root){auto* p=root;root=nullptr;p->live=false;p->disconnecting=true;
        if(SUCCEEDED(UiaDisconnectProvider(static_cast<IRawElementProviderSimple*>(p))))++rootDisconnected;else ++rootErrors;
        p->disconnecting=false;p->Release();}
    if(IsWindow(host))DestroyWindow(host);
    if(props)props->Release();DeleteObject(font);DeleteObject(bg);CoUninitialize();
    std::printf("final %d %d %d %d %d %d %d %d\n",rootCreated.load(),rootDropped.load(),rootDisconnected.load(),rootErrors.load(),annotationOk,clearOk,actions,paintCount);
    return code;
}
