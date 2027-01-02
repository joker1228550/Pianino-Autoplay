// Standalone CI-only COM apartment contrast. Same visible custom fragment contract; not product acceptance.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <UIAutomation.h>
#include <atomic>
#include <array>
#include <string>
#include <cstdio>
#include <new>
#include <mutex>
constexpr int N=33;
constexpr UINT OpenMsg=WM_APP+1, CloseMsg=WM_APP+2, MetricMsg=WM_APP+3;
static HWND host;
static bool custom=false, mta=false, opened=false, closing=false;
static std::recursive_mutex state;
static DWORD ownerThread=0;
static std::atomic<int> ownerCallbacks{0}, foreignCallbacks{0};
static void noteCallback(){if(GetCurrentThreadId()==ownerThread)++ownerCallbacks;else ++foreignCallbacks;}
static int generation=0, disconnected=0, disconnectFailed=0;
static std::atomic<int> created{0}, dropped{0}, nonClosingInvokes{0};
struct Provider;
static Provider* root=nullptr;
static std::array<Provider*,N> nodes{};
static std::array<HWND,N> buttons{};

struct Provider final : IRawElementProviderSimple, IRawElementProviderFragment,
                        IRawElementProviderFragmentRoot, IInvokeProvider {
    std::atomic<ULONG> refs{1};
    const int index, gen;
    std::atomic<bool> live{true}, disconnecting{false};
    Provider(int i,int g):index(i),gen(g){++created;}
    ~Provider(){++dropped;}
    IFACEMETHODIMP QueryInterface(REFIID iid,void** out) override {
        if(!out)return E_POINTER;
        *out=nullptr;
        if(iid==IID_IUnknown||iid==__uuidof(IRawElementProviderSimple))
            *out=static_cast<IRawElementProviderSimple*>(this);
        else if(iid==__uuidof(IRawElementProviderFragment))
            *out=static_cast<IRawElementProviderFragment*>(this);
        else if(index<0&&iid==__uuidof(IRawElementProviderFragmentRoot))
            *out=static_cast<IRawElementProviderFragmentRoot*>(this);
        else if(index>=0&&iid==__uuidof(IInvokeProvider))
            *out=static_cast<IInvokeProvider*>(this);
        if(!*out)return E_NOINTERFACE;
        AddRef();return S_OK;
    }
    IFACEMETHODIMP_(ULONG) AddRef() override {return ++refs;}
    IFACEMETHODIMP_(ULONG) Release() override {ULONG n=--refs;if(!n)delete this;return n;}
    IFACEMETHODIMP get_ProviderOptions(ProviderOptions* out) override {
        if(!out)return E_POINTER;
        *out=static_cast<ProviderOptions>(ProviderOptions_ServerSideProvider|ProviderOptions_UseComThreading);
        return S_OK;
    }
    IFACEMETHODIMP GetPatternProvider(PATTERNID id,IUnknown** out) override {
        if(!out)return E_POINTER;
        *out=nullptr;if(!live)return UIA_E_ELEMENTNOTAVAILABLE;
        if(index>=0&&id==UIA_InvokePatternId){*out=static_cast<IInvokeProvider*>(this);AddRef();}
        return S_OK;
    }
    std::wstring id() const {return index<0?L"pianino.studio":L"controls.contrast."+std::to_wstring(101+index);}
    std::wstring label() const {return index<0?L"Standalone contrast":L"Cycle "+std::to_wstring(gen)+L" item "+std::to_wstring(index+1);}
    IFACEMETHODIMP GetPropertyValue(PROPERTYID idp,VARIANT* out) override {
        noteCallback();
        if(!out)return E_POINTER;VariantInit(out);if(!live&&!(disconnecting&&idp==UIA_NativeWindowHandlePropertyId))return UIA_E_ELEMENTNOTAVAILABLE;
        switch(idp){
        case UIA_AutomationIdPropertyId:case UIA_NamePropertyId:case UIA_ClassNamePropertyId:
            out->vt=VT_BSTR;out->bstrVal=SysAllocString((idp==UIA_AutomationIdPropertyId?id():
                idp==UIA_NamePropertyId?label():std::wstring(index<0?L"Pianino.Neon.Diagnostics":L"ContrastButton")).c_str());
            return out->bstrVal?S_OK:E_OUTOFMEMORY;
        case UIA_ControlTypePropertyId:out->vt=VT_I4;out->lVal=index<0?UIA_WindowControlTypeId:UIA_ButtonControlTypeId;break;
        case UIA_ProcessIdPropertyId:out->vt=VT_I4;out->lVal=static_cast<LONG>(GetCurrentProcessId());break;
        case UIA_IsControlElementPropertyId:case UIA_IsContentElementPropertyId:case UIA_IsEnabledPropertyId:
            out->vt=VT_BOOL;out->boolVal=VARIANT_TRUE;break;
        case UIA_IsInvokePatternAvailablePropertyId:out->vt=VT_BOOL;out->boolVal=index>=0?VARIANT_TRUE:VARIANT_FALSE;break;
        case UIA_IsOffscreenPropertyId:case UIA_HasKeyboardFocusPropertyId:case UIA_IsKeyboardFocusablePropertyId:
            out->vt=VT_BOOL;out->boolVal=VARIANT_FALSE;break;
        case UIA_NativeWindowHandlePropertyId:out->vt=VT_I4;out->lVal=index<0?static_cast<LONG>(reinterpret_cast<LONG_PTR>(host)):0;break;
        }
        return S_OK;
    }
    IFACEMETHODIMP get_HostRawElementProvider(IRawElementProviderSimple** out) override {
        if(!out)return E_POINTER;*out=nullptr;
        if(!live&&!disconnecting)return UIA_E_ELEMENTNOTAVAILABLE;
        return index<0?UiaHostProviderFromHwnd(host,out):S_OK;
    }
    IFACEMETHODIMP Navigate(NavigateDirection d,IRawElementProviderFragment** out) override {
        noteCallback();
        std::lock_guard<std::recursive_mutex> guard(state);
        if(!out)return E_POINTER;*out=nullptr;if(!live)return UIA_E_ELEMENTNOTAVAILABLE;
        Provider* p=nullptr;
        if(index<0){if(opened&&d==NavigateDirection_FirstChild)p=nodes[0];
            if(opened&&d==NavigateDirection_LastChild)p=nodes[N-1];}
        else if(d==NavigateDirection_Parent)p=root;
        else if(d==NavigateDirection_NextSibling&&index+1<N)p=nodes[index+1];
        else if(d==NavigateDirection_PreviousSibling&&index>0)p=nodes[index-1];
        if(p){*out=static_cast<IRawElementProviderFragment*>(p);p->AddRef();}
        return S_OK;
    }
    IFACEMETHODIMP GetRuntimeId(SAFEARRAY** out) override {
        if(!out)return E_POINTER;*out=nullptr;
        if(!live&&!disconnecting)return UIA_E_ELEMENTNOTAVAILABLE;
        if(index<0)return S_OK;
        SAFEARRAY* a=SafeArrayCreateVector(VT_I4,0,2);
        if(!a)return E_OUTOFMEMORY;
        LONG values[2]={UiaAppendRuntimeId,gen*N+index+1};
        for(LONG i=0;i<2;i++){HRESULT hr=SafeArrayPutElement(a,&i,&values[i]);if(FAILED(hr)){SafeArrayDestroy(a);return hr;}}
        *out=a;return S_OK;
    }
    IFACEMETHODIMP get_BoundingRectangle(UiaRect* out) override {
        if(!out)return E_POINTER;if(!live)return UIA_E_ELEMENTNOTAVAILABLE;
        RECT r{};GetWindowRect(host,&r);
        if(index<0)*out={double(r.left),double(r.top),double(r.right-r.left),double(r.bottom-r.top)};
        else {POINT p{10+(index%3)*192,10+(index/3)*28};ClientToScreen(host,&p);*out={double(p.x),double(p.y),185.,24.};}
        return S_OK;
    }
    IFACEMETHODIMP GetEmbeddedFragmentRoots(SAFEARRAY** out) override {
        if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;
    }
    IFACEMETHODIMP SetFocus() override {return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;}
    IFACEMETHODIMP get_FragmentRoot(IRawElementProviderFragmentRoot** out) override {
        noteCallback();
        std::lock_guard<std::recursive_mutex> guard(state);
        if(!out)return E_POINTER;*out=nullptr;
        if(!live&&!disconnecting)return UIA_E_ELEMENTNOTAVAILABLE;
        if(root){*out=static_cast<IRawElementProviderFragmentRoot*>(root);root->AddRef();}
        return S_OK;
    }
    IFACEMETHODIMP ElementProviderFromPoint(double x,double y,IRawElementProviderFragment** out) override {
        noteCallback();
        std::lock_guard<std::recursive_mutex> guard(state);
        if(!out)return E_POINTER;*out=nullptr;if(!live)return UIA_E_ELEMENTNOTAVAILABLE;
        Provider* p=root;
        if(opened)for(auto* n:nodes){UiaRect r{};if(n&&SUCCEEDED(n->get_BoundingRectangle(&r))&&x>=r.left&&x<r.left+r.width&&y>=r.top&&y<r.top+r.height){p=n;break;}}
        if(p){*out=static_cast<IRawElementProviderFragment*>(p);p->AddRef();}return S_OK;
    }
    IFACEMETHODIMP GetFocus(IRawElementProviderFragment** out) override {
        if(!out)return E_POINTER;*out=nullptr;return live?S_OK:UIA_E_ELEMENTNOTAVAILABLE;
    }
    IFACEMETHODIMP Invoke() override {
        noteCallback();
        if(!live)return UIA_E_ELEMENTNOTAVAILABLE;
        if(index!=N-1){++nonClosingInvokes;return S_OK;}
        return PostMessageW(host,CloseMsg,gen,0)?S_OK:E_FAIL;
    }
};
static void releaseProvider(Provider* p){
    if(!p)return;
    p->live=false;p->disconnecting=true;
    HRESULT hr=UiaDisconnectProvider(static_cast<IRawElementProviderSimple*>(p));
    p->disconnecting=false;
    if(SUCCEEDED(hr))++disconnected;else ++disconnectFailed;
    p->Release();
}
static void changed(){
    if(root&&UiaClientsAreListening())
        UiaRaiseStructureChangedEvent(static_cast<IRawElementProviderSimple*>(root),StructureChangeType_ChildrenInvalidated,nullptr,0);
}
static bool openGeneration(){
    {
    std::lock_guard<std::recursive_mutex> guard(state);
    if(opened||generation>=50)return false;
    ++generation;
    for(int i=0;i<N;++i){
        if(custom){nodes[i]=new(std::nothrow) Provider(i,generation);if(!nodes[i])return false;}
        else {
            auto label=L"Cycle "+std::to_wstring(generation)+L" item "+std::to_wstring(i+1);
            buttons[i]=CreateWindowExW(0,L"BUTTON",label.c_str(),WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,
                10+(i%3)*192,10+(i/3)*28,185,24,host,reinterpret_cast<HMENU>(static_cast<INT_PTR>(101+i)),GetModuleHandleW(nullptr),nullptr);
            if(!buttons[i])return false;
        }
    }
    opened=true;
    }
    changed();return true;
}
static void closeGeneration(){
    std::array<Provider*,N> retired{};
    {
        std::lock_guard<std::recursive_mutex> guard(state);
        opened=false; retired=nodes;nodes.fill(nullptr);
        for(auto* p:retired)if(p){p->disconnecting=true;p->live=false;}
    }
    // No SendMessage or UIA callback stack is held at this pump boundary.
    for(auto* p:retired)releaseProvider(p);
    for(auto& b:buttons){if(b){DestroyWindow(b);b=nullptr;}}
    changed();
}
static LRESULT CALLBACK Proc(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_GETOBJECT&&custom&&static_cast<LONG>(l)==UiaRootObjectId&&root){
        root->AddRef();
        LRESULT v=UiaReturnRawElementProvider(h,w,l,static_cast<IRawElementProviderSimple*>(root));
        root->Release();return v;
    }
    if(m==OpenMsg){PostMessageW(h,OpenMsg+10,0,0);return 1;}
    if(m==CloseMsg){if(opened&&w==static_cast<WPARAM>(generation))closing=true;return 0;}
    if(m==WM_COMMAND&&LOWORD(w)==101&&HIWORD(w)==BN_CLICKED&&reinterpret_cast<HWND>(l)==buttons[0]&&opened){++nonClosingInvokes;return 0;}
    if(m==WM_COMMAND&&LOWORD(w)==101+N-1&&HIWORD(w)==BN_CLICKED&&reinterpret_cast<HWND>(l)==buttons[N-1]&&opened){
        PostMessageW(h,CloseMsg,generation,0);return 0;
    }
    if(m==MetricMsg){
        switch(w){case 0:return generation;case 1:return opened;case 2:return created.load();
        case 3:return dropped.load();case 4:return disconnected;case 5:return disconnectFailed;case 6:return custom;
        case 7:return opened?N:0;case 8:return mta;case 9:return ownerCallbacks.load();case 10:return foreignCallbacks.load();case 11:return nonClosingInvokes.load();default:return -1;}
    }
    if(m==WM_CLOSE){PostQuitMessage(0);return 0;}
    if(m==WM_DESTROY){UiaReturnRawElementProvider(h,0,0,nullptr);PostQuitMessage(0);return 0;}
    return DefWindowProcW(h,m,w,l);
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2)return 2;
    mta=std::wstring(argv[1])==L"custom-mta";
    custom=mta||std::wstring(argv[1])==L"custom-sta";
    if(!custom&&std::wstring(argv[1])!=L"native")return 3;
    ownerThread=GetCurrentThreadId();
    if(FAILED(CoInitializeEx(nullptr,mta?COINIT_MULTITHREADED:COINIT_APARTMENTTHREADED)))return 4;
    WNDCLASSW wc{};wc.lpfnWndProc=Proc;wc.hInstance=GetModuleHandleW(nullptr);wc.lpszClassName=L"Pianino.Neon.Diagnostics";
    wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);wc.hbrBackground=reinterpret_cast<HBRUSH>(COLOR_WINDOW+1);
    if(!RegisterClassW(&wc)){CoUninitialize();return 5;}
    host=CreateWindowW(wc.lpszClassName,L"Standalone CI UIA contrast",WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,CW_USEDEFAULT,640,410,nullptr,nullptr,wc.hInstance,nullptr);
    if(!host){CoUninitialize();return 6;}
    if(custom)root=new Provider(-1,0);
    ShowWindow(host,SW_SHOW);
    int code=0;MSG msg{};
    while(true){
        BOOL result=GetMessageW(&msg,nullptr,0,0);
        if(result<=0){if(result<0)code=7;break;}
        if(msg.hwnd==host&&msg.message==OpenMsg+10){if(!openGeneration()){code=8;break;}}
        else{TranslateMessage(&msg);DispatchMessageW(&msg);}
        if(closing){closing=false;closeGeneration();}
    }
    if(opened||nodes[0]||buttons[0])closeGeneration();
    Provider* retiredRoot=nullptr;
    {std::lock_guard<std::recursive_mutex> guard(state);retiredRoot=root;root=nullptr;}
    if(retiredRoot)releaseProvider(retiredRoot);
    if(IsWindow(host))DestroyWindow(host);
    CoUninitialize();
    std::printf("created=%d dropped=%d disconnected=%d errors=%d\n",created.load(),dropped.load(),disconnected,disconnectFailed);
    return code;
}
