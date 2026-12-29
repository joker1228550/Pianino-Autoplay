// Standalone CI-only contrast. The real HWND remains STA in BOTH arms.
// MTA arm owns provider objects/retirement on a dedicated MTA service;
// standard COM stream marshaling exposes only a root proxy to the STA.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <UIAutomation.h>
#include <atomic>
#include <array>
#include <string>
#include <mutex>
#include <condition_variable>
#include <deque>
#include <thread>
#include <future>
#include <map>
#include <tuple>
#include <cstdio>
#include <new>
constexpr int N=33, TOTAL=100;
constexpr UINT OpenMsg=WM_APP+1, CloseMsg=WM_APP+2, MetricMsg=WM_APP+3, FocusMsg=WM_APP+4,
               ModalMsg=WM_APP+5, ModalCloseMsg=WM_APP+6, EventMsg=WM_APP+7, OpenLater=WM_APP+11;
static HWND host=nullptr, modalHwnd=nullptr;
static DWORD ownerThread=0, serviceThread=0;
static bool mtaMode=false;
static bool quit=false, closeRequested=false, modalCloseRequested=false;
static std::atomic<int> created{0}, dropped{0}, disconnected{0}, disconnectFailed{0};
static std::atomic<int> modalBlocks{0}, staleBlocks{0}, ownerBlocks{0}, mutations{0}, acceptedCloses{0};
struct Provider;
static std::mutex stateLock;
static Provider* root=nullptr; // actual provider, only accessed under stateLock
static std::array<Provider*,N> nodes{};
static bool opened=false, transition=false, modal=false, stopped=false;
static int generation=0, focusIndex=-1;
static std::wstring value;
struct Change{int gen;std::wstring before,after;};
static std::deque<Change> changes;
static IRawElementProviderSimple* uiRoot=nullptr; // STA-only proxy/direct ref
static std::mutex traceLock;
static std::map<std::tuple<int,DWORD,int,int,LONG>,unsigned long long> traces;

static void trace(int kind){
    APTTYPE a=APTTYPE_CURRENT;APTTYPEQUALIFIER q=APTTYPEQUALIFIER_NONE;
    HRESULT hr=CoGetApartmentType(&a,&q);
    std::lock_guard<std::mutex> lock(traceLock);
    ++traces[{kind,GetCurrentThreadId(),int(a),int(q),hr}];
}
static bool nativeFocus(){
    GUITHREADINFO info{};info.cbSize=sizeof(info);
    return GetGUIThreadInfo(ownerThread,&info)&&info.hwndFocus==host&&GetForegroundWindow()==host;
}
static HRESULT focusOnOwner(int gen,int index){
    {
        std::lock_guard<std::mutex> lock(stateLock);
        if(stopped||!opened||transition||generation!=gen){++staleBlocks;return UIA_E_ELEMENTNOTAVAILABLE;}
        if(modal||!IsWindowEnabled(host)){++modalBlocks;return UIA_E_ELEMENTNOTENABLED;}
    }
    if(GetForegroundWindow()!=host)SetForegroundWindow(host);
    SetFocus(host);
    if(!nativeFocus())return UIA_E_INVALIDOPERATION;
    {
        std::lock_guard<std::mutex> lock(stateLock);
        if(stopped||!opened||transition||generation!=gen)return UIA_E_ELEMENTNOTAVAILABLE;
        if(modal){++modalBlocks;return UIA_E_ELEMENTNOTENABLED;}
        focusIndex=index;
    }
    return S_OK;
}
struct Provider final : IRawElementProviderSimple,IRawElementProviderFragment,
                        IRawElementProviderFragmentRoot,IInvokeProvider,IValueProvider{
    std::atomic<ULONG> refs{1};
    const int index,gen;
    std::atomic<bool> live{true},disconnecting{false};
    Provider(int i,int g):index(i),gen(g){++created;}
    ~Provider(){++dropped;}
    bool validLocked()const{
        return live.load()&&!stopped&&(index<0||(opened&&!transition&&generation==gen&&nodes[index]==this));
    }
    HRESULT allowedLocked()const{
        if(!validLocked()){++staleBlocks;return UIA_E_ELEMENTNOTAVAILABLE;}
        if(modal){++modalBlocks;return UIA_E_ELEMENTNOTENABLED;}
        return S_OK;
    }
    IFACEMETHODIMP QueryInterface(REFIID iid,void** out)override{
        if(!out)return E_POINTER;*out=nullptr;
        if(iid==IID_IUnknown||iid==__uuidof(IRawElementProviderSimple))*out=static_cast<IRawElementProviderSimple*>(this);
        else if(iid==__uuidof(IRawElementProviderFragment))*out=static_cast<IRawElementProviderFragment*>(this);
        else if(index<0&&iid==__uuidof(IRawElementProviderFragmentRoot))*out=static_cast<IRawElementProviderFragmentRoot*>(this);
        else if(index>0&&iid==__uuidof(IInvokeProvider))*out=static_cast<IInvokeProvider*>(this);
        else if(index==0&&iid==__uuidof(IValueProvider))*out=static_cast<IValueProvider*>(this);
        if(!*out)return E_NOINTERFACE;
        AddRef();return S_OK;
    }
    IFACEMETHODIMP_(ULONG) AddRef()override{return ++refs;}
    IFACEMETHODIMP_(ULONG) Release()override{ULONG n=--refs;if(!n)delete this;return n;}
    IFACEMETHODIMP get_ProviderOptions(ProviderOptions* out)override{
        trace(1);if(!out)return E_POINTER;
        *out=static_cast<ProviderOptions>(ProviderOptions_ServerSideProvider|ProviderOptions_UseComThreading);
        return S_OK;
    }
    IFACEMETHODIMP GetPatternProvider(PATTERNID id,IUnknown** out)override{
        trace(2);if(!out)return E_POINTER;*out=nullptr;
        std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked())return UIA_E_ELEMENTNOTAVAILABLE;
        if(index>0&&id==UIA_InvokePatternId)*out=static_cast<IInvokeProvider*>(this);
        else if(index==0&&id==UIA_ValuePatternId)*out=static_cast<IValueProvider*>(this);
        if(*out)AddRef();return S_OK;
    }
    std::wstring id()const{return index<0?L"pianino.studio":L"controls.contrast."+std::to_wstring(101+index);}
    std::wstring label()const{return index<0?L"Standalone thread contrast":L"Cycle "+std::to_wstring(gen)+L" item "+std::to_wstring(index+1);}
    IFACEMETHODIMP GetPropertyValue(PROPERTYID p,VARIANT* out)override{
        trace(3);if(!out)return E_POINTER;VariantInit(out);
        std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked()&&!(disconnecting.load()&&p==UIA_NativeWindowHandlePropertyId))return UIA_E_ELEMENTNOTAVAILABLE;
        auto b=[&](bool x){out->vt=VT_BOOL;out->boolVal=x?VARIANT_TRUE:VARIANT_FALSE;};
        auto str=[&](const std::wstring& x){out->vt=VT_BSTR;out->bstrVal=SysAllocString(x.c_str());return out->bstrVal?S_OK:E_OUTOFMEMORY;};
        switch(p){
        case UIA_AutomationIdPropertyId:return str(id());
        case UIA_NamePropertyId:return str(label());
        case UIA_ClassNamePropertyId:return str(index<0?L"Pianino.ThreadContrast.Root":index==0?L"ContrastEdit":L"ContrastButton");
        case UIA_ControlTypePropertyId:out->vt=VT_I4;out->lVal=index<0?UIA_WindowControlTypeId:index==0?UIA_EditControlTypeId:UIA_ButtonControlTypeId;break;
        case UIA_ProcessIdPropertyId:out->vt=VT_I4;out->lVal=static_cast<LONG>(GetCurrentProcessId());break;
        case UIA_IsControlElementPropertyId:case UIA_IsContentElementPropertyId:b(true);break;
        case UIA_IsEnabledPropertyId:b(!modal);break;
        case UIA_IsKeyboardFocusablePropertyId:b(index>=0);break;
        case UIA_HasKeyboardFocusPropertyId:b(!modal&&index>=0&&focusIndex==index&&nativeFocus());break;
        case UIA_IsOffscreenPropertyId:b(false);break;
        case UIA_IsInvokePatternAvailablePropertyId:b(index>0);break;
        case UIA_IsValuePatternAvailablePropertyId:b(index==0);break;
        case UIA_ValueIsReadOnlyPropertyId:if(index==0)b(false);break;
        case UIA_ValueValuePropertyId:if(index==0)return str(value);break;
        case UIA_NativeWindowHandlePropertyId:out->vt=VT_I4;out->lVal=index<0?static_cast<LONG>(reinterpret_cast<LONG_PTR>(host)):0;break;
        }
        return S_OK;
    }
    IFACEMETHODIMP get_HostRawElementProvider(IRawElementProviderSimple** out)override{
        trace(4);if(!out)return E_POINTER;*out=nullptr;
        if(!live.load()&&!disconnecting.load())return UIA_E_ELEMENTNOTAVAILABLE;
        // Never cache a host provider across apartments. UIA owns this return ref.
        return index<0?UiaHostProviderFromHwnd(host,out):S_OK;
    }
    IFACEMETHODIMP Navigate(NavigateDirection d,IRawElementProviderFragment** out)override{
        trace(5);if(!out)return E_POINTER;*out=nullptr;
        std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked())return UIA_E_ELEMENTNOTAVAILABLE;Provider* p=nullptr;
        if(index<0){if(opened&&!transition&&d==NavigateDirection_FirstChild)p=nodes[0];
            if(opened&&!transition&&d==NavigateDirection_LastChild)p=nodes[N-1];}
        else if(d==NavigateDirection_Parent)p=root;
        else if(d==NavigateDirection_NextSibling&&index+1<N)p=nodes[index+1];
        else if(d==NavigateDirection_PreviousSibling&&index>0)p=nodes[index-1];
        if(p){p->AddRef();*out=static_cast<IRawElementProviderFragment*>(p);}return S_OK;
    }
    IFACEMETHODIMP GetRuntimeId(SAFEARRAY** out)override{
        trace(6);if(!out)return E_POINTER;*out=nullptr;
        if(!live.load()&&!disconnecting.load())return UIA_E_ELEMENTNOTAVAILABLE;
        if(index<0)return S_OK;auto* a=SafeArrayCreateVector(VT_I4,0,2);if(!a)return E_OUTOFMEMORY;
        LONG values[2]={UiaAppendRuntimeId,gen*N+index+1};
        for(LONG i=0;i<2;i++){HRESULT hr=SafeArrayPutElement(a,&i,&values[i]);if(FAILED(hr)){SafeArrayDestroy(a);return hr;}}
        *out=a;return S_OK;
    }
    UiaRect rect()const{
        RECT r{};GetWindowRect(host,&r);
        if(index<0)return {double(r.left),double(r.top),double(r.right-r.left),double(r.bottom-r.top)};
        POINT p{10+(index%3)*192,10+(index/3)*28};ClientToScreen(host,&p);
        return {double(p.x),double(p.y),185.,24.};
    }
    IFACEMETHODIMP get_BoundingRectangle(UiaRect* out)override{
        trace(7);if(!out)return E_POINTER;std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked())return UIA_E_ELEMENTNOTAVAILABLE;*out=rect();return S_OK;
    }
    IFACEMETHODIMP GetEmbeddedFragmentRoots(SAFEARRAY** out)override{
        if(!out)return E_POINTER;*out=nullptr;return live.load()?S_OK:UIA_E_ELEMENTNOTAVAILABLE;
    }
    IFACEMETHODIMP SetFocus()override{
        trace(8);
        {
            std::lock_guard<std::mutex> lock(stateLock);auto hr=allowedLocked();if(FAILED(hr))return hr;
            if(index<0)return UIA_E_INVALIDOPERATION;
        }
        if(GetCurrentThreadId()==ownerThread)return focusOnOwner(gen,index);
        // No provider/model lock or borrowed pointer crosses this bounded native call.
        DWORD_PTR answer=0;
        if(!SendMessageTimeoutW(host,FocusMsg,gen,index,SMTO_ABORTIFHUNG,4000,&answer))return E_FAIL;
        return static_cast<HRESULT>(answer);
    }
    IFACEMETHODIMP get_FragmentRoot(IRawElementProviderFragmentRoot** out)override{
        trace(9);if(!out)return E_POINTER;*out=nullptr;std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked()&&!disconnecting.load())return UIA_E_ELEMENTNOTAVAILABLE;
        if(root){root->AddRef();*out=static_cast<IRawElementProviderFragmentRoot*>(root);}return S_OK;
    }
    IFACEMETHODIMP ElementProviderFromPoint(double x,double y,IRawElementProviderFragment** out)override{
        trace(10);if(!out)return E_POINTER;*out=nullptr;std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked())return UIA_E_ELEMENTNOTAVAILABLE;Provider* p=root;
        if(opened&&!transition)for(auto* n:nodes){if(!n)continue;auto r=n->rect();if(x>=r.left&&x<r.left+r.width&&y>=r.top&&y<r.top+r.height){p=n;break;}}
        if(p){p->AddRef();*out=static_cast<IRawElementProviderFragment*>(p);}return S_OK;
    }
    IFACEMETHODIMP GetFocus(IRawElementProviderFragment** out)override{
        trace(11);if(!out)return E_POINTER;*out=nullptr;std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked())return UIA_E_ELEMENTNOTAVAILABLE;
        if(opened&&!transition&&!modal&&focusIndex>=0&&nativeFocus()){
            auto* p=nodes[focusIndex];if(p){p->AddRef();*out=static_cast<IRawElementProviderFragment*>(p);}
        }return S_OK;
    }
    IFACEMETHODIMP Invoke()override{
        trace(12);{
            std::lock_guard<std::mutex> lock(stateLock);auto hr=allowedLocked();if(FAILED(hr))return hr;
            if(index!=N-1)return S_OK;
        }
        return PostMessageW(host,CloseMsg,gen,0)?S_OK:E_FAIL;
    }
    IFACEMETHODIMP SetValue(LPCWSTR s)override{
        trace(13);if(!s)return E_POINTER;std::wstring next(s);
        if(next.size()>64)return E_INVALIDARG;
        {
            std::lock_guard<std::mutex> lock(stateLock);auto hr=allowedLocked();if(FAILED(hr))return hr;
            if(index!=0)return UIA_E_INVALIDOPERATION;if(next==value)return S_OK;
            if(changes.size()>=64)return E_FAIL;
            changes.push_back({gen,value,next});
            if(!PostMessageW(host,EventMsg,0,0)){changes.pop_back();return E_FAIL;}
            value=next;++mutations;
        }
        return S_OK;
    }
    IFACEMETHODIMP get_Value(BSTR* out)override{
        trace(14);if(!out)return E_POINTER;*out=nullptr;std::lock_guard<std::mutex> lock(stateLock);
        if(!validLocked())return UIA_E_ELEMENTNOTAVAILABLE;*out=SysAllocString(value.c_str());return *out?S_OK:E_OUTOFMEMORY;
    }
    IFACEMETHODIMP get_IsReadOnly(BOOL* out)override{
        trace(15);if(!out)return E_POINTER;*out=FALSE;return live.load()?S_OK:UIA_E_ELEMENTNOTAVAILABLE;
    }
};
static void releaseProvider(Provider* p){
    if(!p)return;p->live.store(false);p->disconnecting.store(true);
    HRESULT hr=UiaDisconnectProvider(static_cast<IRawElementProviderSimple*>(p));
    p->disconnecting.store(false);if(SUCCEEDED(hr))++disconnected;else ++disconnectFailed;p->Release();
}
static void changed(){
    Provider* p=nullptr;
    {std::lock_guard<std::mutex> lock(stateLock);p=root;if(p)p->AddRef();}
    if(p){if(UiaClientsAreListening())UiaRaiseStructureChangedEvent(static_cast<IRawElementProviderSimple*>(p),StructureChangeType_ChildrenInvalidated,nullptr,0);p->Release();}
}
static bool openGeneration(){
    {
        std::lock_guard<std::mutex> lock(stateLock);
        if(stopped||opened||!transition||generation>=TOTAL)return false;
        ++generation;value.clear();focusIndex=-1;changes.clear();
        for(int i=0;i<N;++i){nodes[i]=new(std::nothrow) Provider(i,generation);if(!nodes[i])return false;}
        opened=true;transition=false;
    }
    changed();return true;
}
static void closeGeneration(){
    std::array<Provider*,N> retired{};
    {
        std::lock_guard<std::mutex> lock(stateLock);
        if(!opened)return;
        opened=false;transition=true;focusIndex=-1;changes.clear();retired=nodes;nodes.fill(nullptr);
        for(auto* p:retired)if(p)p->live.store(false);
    }
    for(auto* p:retired)releaseProvider(p);
    {std::lock_guard<std::mutex> lock(stateLock);transition=false;}
    ++acceptedCloses;changed();
}
static void flushEvents(){
    for(;;){
        Change change;Provider* p=nullptr;
        {
            std::lock_guard<std::mutex> lock(stateLock);
            if(changes.empty())return;
            change=std::move(changes.front());changes.pop_front();
            if(opened&&!transition&&generation==change.gen){p=nodes[0];if(p)p->AddRef();}
        }
        if(!p)continue;
        if(UiaClientsAreListening()){
            VARIANT a{},b{};a.vt=b.vt=VT_BSTR;
            a.bstrVal=SysAllocString(change.before.c_str());b.bstrVal=SysAllocString(change.after.c_str());
            if(a.bstrVal&&b.bstrVal)UiaRaiseAutomationPropertyChangedEvent(static_cast<IRawElementProviderSimple*>(p),UIA_ValueValuePropertyId,a,b);
            VariantClear(&a);VariantClear(&b);
        }
        p->Release();
    }
}
static bool createRoot(){
    std::lock_guard<std::mutex> lock(stateLock);root=new(std::nothrow) Provider(-1,0);return root!=nullptr;
}
static void releaseRoot(){
    Provider* p=nullptr;
    {std::lock_guard<std::mutex> lock(stateLock);stopped=true;p=root;root=nullptr;if(p)p->live.store(false);}
    releaseProvider(p);
}
enum class Job{Open,Close,Events,Shutdown};
static std::mutex queueLock;static std::condition_variable queueCv;static std::deque<Job> queue;
static std::atomic<bool> serviceFailed{false},serviceDone{false};
static void submit(Job j){
    {std::lock_guard<std::mutex> lock(queueLock);if(queue.size()>=128){serviceFailed=true;return;}queue.push_back(j);}
    queueCv.notify_one();
}
static void service(std::promise<IStream*> ready){
    serviceThread=GetCurrentThreadId();
    if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED))){ready.set_value(nullptr);serviceDone=true;return;}
    IStream* stream=nullptr;
    if(!createRoot()||FAILED(CoMarshalInterThreadInterfaceInStream(__uuidof(IRawElementProviderSimple),
            static_cast<IRawElementProviderSimple*>(root),&stream))){
        serviceFailed=true;ready.set_value(nullptr);if(root)releaseRoot();CoUninitialize();serviceDone=true;return;
    }
    ready.set_value(stream);
    for(;;){
        Job j;{std::unique_lock<std::mutex> lock(queueLock);queueCv.wait(lock,[]{return !queue.empty();});j=queue.front();queue.pop_front();}
        if(j==Job::Open){if(!openGeneration())serviceFailed=true;}
        else if(j==Job::Close)closeGeneration();
        else if(j==Job::Events)flushEvents();
        else{closeGeneration();releaseRoot();break;}
    }
    CoUninitialize();serviceDone=true;
}
static void runJob(Job j){
    if(mtaMode){submit(j);return;}
    if(j==Job::Open){if(!openGeneration())serviceFailed=true;}
    else if(j==Job::Close)closeGeneration();
    else if(j==Job::Events)flushEvents();
    else{closeGeneration();releaseRoot();}
}
static LRESULT CALLBACK ModalProc(HWND h,UINT m,WPARAM w,LPARAM l){
    if((m==WM_COMMAND&&LOWORD(w)==114&&HIWORD(w)==BN_CLICKED&&reinterpret_cast<HWND>(l)==GetDlgItem(h,114))
       ||m==WM_CLOSE){PostMessageW(host,ModalCloseMsg,0,0);return 0;}
    return DefWindowProcW(h,m,w,l);
}
static bool openModal(){
    {
        std::lock_guard<std::mutex> lock(stateLock);if(modal||!opened||transition)return false;modal=true;
    }
    modalHwnd=CreateWindowExW(WS_EX_DLGMODALFRAME,L"Pianino.Neon.Diagnostics",L"Standalone modal guard",WS_OVERLAPPED|WS_CAPTION|WS_SYSMENU,
        CW_USEDEFAULT,CW_USEDEFAULT,380,170,host,nullptr,GetModuleHandleW(nullptr),nullptr);
    if(!modalHwnd)return false;
    if(!CreateWindowExW(0,L"BUTTON",L"Close",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,32,32,180,34,
        modalHwnd,reinterpret_cast<HMENU>(static_cast<INT_PTR>(114)),GetModuleHandleW(nullptr),nullptr))return false;
    EnableWindow(host,FALSE);ShowWindow(modalHwnd,SW_SHOW);SetForegroundWindow(modalHwnd);
    return true;
}
static void closeModal(){
    if(!modalHwnd)return;
    EnableWindow(host,TRUE);DestroyWindow(modalHwnd);modalHwnd=nullptr;
    {std::lock_guard<std::mutex> lock(stateLock);modal=false;}
    SetForegroundWindow(host);SetFocus(host);
}
static LRESULT CALLBACK Proc(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_GETOBJECT&&static_cast<LONG>(l)==UiaRootObjectId&&uiRoot){
        uiRoot->AddRef();auto v=UiaReturnRawElementProvider(h,w,l,uiRoot);uiRoot->Release();return v;
    }
    if(m==OpenMsg){PostMessageW(h,OpenLater,0,0);return 1;}
    if(m==CloseMsg){
        std::lock_guard<std::mutex> lock(stateLock);
        if(modal){++modalBlocks;return 0;}
        if(!opened||transition||w!=static_cast<WPARAM>(generation)){++staleBlocks;return 0;}
        transition=true;closeRequested=true;return 0;
    }
    if(m==FocusMsg)return focusOnOwner(int(w),int(l));
    if(m==ModalMsg){PostMessageW(h,ModalMsg+10,0,0);return 1;}
    if(m==ModalCloseMsg){modalCloseRequested=true;return 0;}
    if(m==MetricMsg){
        std::lock_guard<std::mutex> lock(stateLock);
        switch(w){
        case 0:return generation;case 1:return opened;case 2:return created.load();case 3:return dropped.load();
        case 4:return disconnected.load();case 5:return disconnectFailed.load();case 6:return mtaMode;
        case 7:return opened?N:0;case 8:return transition;case 9:return focusIndex;case 10:return modal;
        case 11:return mutations.load();case 12:return modalBlocks.load();case 13:return staleBlocks.load();case 14:return ownerBlocks.load();
        case 15:return acceptedCloses.load();case 16:return ownerThread;case 17:return serviceThread;
        case 18:return serviceFailed.load();case 19:return static_cast<LRESULT>(reinterpret_cast<LONG_PTR>(modalHwnd));default:return -1;}
    }
    if(m==WM_CLOSE){
        std::lock_guard<std::mutex> lock(stateLock);
        if(modal||opened||transition){++ownerBlocks;return 0;}
        quit=true;PostQuitMessage(0);return 0;
    }
    if(m==WM_DESTROY){UiaReturnRawElementProvider(h,0,0,nullptr);PostQuitMessage(0);return 0;}
    return DefWindowProcW(h,m,w,l);
}
int wmain(int argc,wchar_t**argv){
    if(argc!=2)return 2;
    mtaMode=std::wstring(argv[1])==L"mta";if(!mtaMode&&std::wstring(argv[1])!=L"sta")return 3;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 4;
    ownerThread=GetCurrentThreadId();
    WNDCLASSW wc{};wc.lpfnWndProc=Proc;wc.hInstance=GetModuleHandleW(nullptr);wc.lpszClassName=L"Pianino.ThreadContrast.Root";
    wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);wc.hbrBackground=reinterpret_cast<HBRUSH>(COLOR_WINDOW+1);
    if(!RegisterClassW(&wc)){CoUninitialize();return 5;}
    wc.lpfnWndProc=ModalProc;wc.lpszClassName=L"Pianino.Neon.Diagnostics";
    if(!RegisterClassW(&wc)){CoUninitialize();return 5;}
    host=CreateWindowW(L"Pianino.ThreadContrast.Root",L"Standalone UIA apartment contrast",WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,CW_USEDEFAULT,640,410,nullptr,nullptr,wc.hInstance,nullptr);
    if(!host){CoUninitialize();return 6;}
    std::thread t;
    if(mtaMode){
        std::promise<IStream*> ready;auto future=ready.get_future();t=std::thread(service,std::move(ready));
        auto* stream=future.get();
        if(!stream||FAILED(CoGetInterfaceAndReleaseStream(stream,__uuidof(IRawElementProviderSimple),reinterpret_cast<void**>(&uiRoot)))){
            if(stream)submit(Job::Shutdown);t.join();DestroyWindow(host);CoUninitialize();return 12;
        }
    }else{
        if(!createRoot()){DestroyWindow(host);CoUninitialize();return 12;}
        uiRoot=static_cast<IRawElementProviderSimple*>(root);uiRoot->AddRef();
    }
    ShowWindow(host,SW_SHOW);SetForegroundWindow(host);SetFocus(host);
    int code=0;MSG msg{};
    while(true){
        BOOL result=GetMessageW(&msg,nullptr,0,0);if(result<=0){if(result<0)code=7;break;}
        if(msg.hwnd==host&&msg.message==OpenLater){
            {std::lock_guard<std::mutex> lock(stateLock);if(opened||transition||generation>=TOTAL){code=8;break;}transition=true;}
            runJob(Job::Open);
        }else if(msg.hwnd==host&&msg.message==ModalMsg+10){if(!openModal()){code=9;break;}}
        else if(msg.hwnd==host&&msg.message==EventMsg)runJob(Job::Events);
        else{TranslateMessage(&msg);DispatchMessageW(&msg);}
        if(closeRequested){closeRequested=false;runJob(Job::Close);}
        if(modalCloseRequested){modalCloseRequested=false;closeModal();}
        if(serviceFailed.load()){code=10;break;}
    }
    if(modalHwnd)closeModal();
    // No owner App borrow or SendMessage callback. Release STA root proxy then
    // let the MTA owner disconnect its actual providers before CoUninitialize.
    if(uiRoot){uiRoot->Release();uiRoot=nullptr;}
    runJob(Job::Shutdown);
    if(t.joinable()){
        // The owner STA remains pumpable for COM callbacks during the MTA
        // retirement. Never join a worker performing outbound COM while
        // starving the STA. A bounded proof timeout is not a resource pass.
        auto deadline=GetTickCount64()+10000;
        while(!serviceDone.load()&&GetTickCount64()<deadline){
            MSG pending{};
            while(PeekMessageW(&pending,nullptr,0,0,PM_REMOVE)){
                if(pending.message!=WM_QUIT){TranslateMessage(&pending);DispatchMessageW(&pending);}
            }
            Sleep(5);
        }
        if(!serviceDone.load())return 13; // abnormal proof exit; no handle-force cleanup
        t.join();
    }
    if(IsWindow(host))DestroyWindow(host);
    CoUninitialize();
    std::printf("final %d %d %d %d %d %d %d %d %d %lu %lu\n",created.load(),dropped.load(),disconnected.load(),disconnectFailed.load(),
        modalBlocks.load(),staleBlocks.load(),ownerBlocks.load(),mutations.load(),acceptedCloses.load(),ownerThread,serviceThread);
    for(const auto& row:traces){
        auto [kind,tid,apt,qual,hr]=row.first;
        std::printf("trace %d %lu %d %d %ld %llu\n",kind,tid,apt,qual,hr,row.second);
    }
    return code;
}
