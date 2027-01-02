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
constexpr UINT METRIC=WM_APP+1, FIND_LATER=WM_APP+2, UPDATE_LATER=WM_APP+3, RESET_LATER=WM_APP+4,
    OPEN_LATER=WM_APP+5, CLOSE_LATER=WM_APP+6, CANCEL_LATER=WM_APP+7;
constexpr int FIND_ID=101,EDIT_ID=102,RESULT_ID=103,BIND1_ID=104,BIND2_ID=105,MODAL_CLOSE=114;
static HWND host=nullptr, findWnd=nullptr, editWnd=nullptr, resultWnd=nullptr, modal=nullptr;
static HWND bind1=nullptr,bind2=nullptr;
static IAccPropServices* props=nullptr;
static HFONT font=nullptr;
static HBRUSH bg=nullptr,editBrush=nullptr;
static bool searching=false, updating=false, modalOpening=false, closing=false, quit=false;
static int generation=0, annotationOk=0, annotationFail=0, clears=0, opens=0, closes=0, guardBlocks=0, valueChanges=0;
static std::wstring query;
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

static bool annotate(HWND h,const wchar_t* id,const wchar_t* name){
    HRESULT a=props->SetHwndPropStr(h,OBJID_CLIENT,CHILDID_SELF,AutomationId_Property_GUID,id);
    HRESULT b=props->SetHwndPropStr(h,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_NAME,name);
    std::printf("annotation %llu %08lx %08lx\n",static_cast<unsigned long long>(reinterpret_cast<ULONG_PTR>(h)),a,b);std::fflush(stdout);
    if(FAILED(a)||FAILED(b)){++annotationFail;return false;}++annotationOk;return true;
}
static void destroy(HWND& h){
    if(!h)return;
    MSAAPROPID ids[]={AutomationId_Property_GUID,PROPID_ACC_NAME};
    if(SUCCEEDED(props->ClearHwndProps(h,OBJID_CLIENT,CHILDID_SELF,ids,2)))++clears;
    // Real controls are destroyed as soon as authority is retired. Never hide
    // a ghost or re-label/rebind an old HWND to a different command.
    DestroyWindow(h);h=nullptr;
}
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
        if(m==WM_PAINT){PAINTSTRUCT ps{};auto dc=BeginPaint(h,&ps);paintButton(h,dc);EndPaint(h,&ps);return 0;}
        if(m==WM_PRINTCLIENT&&(!(l&PRF_CHECKVISIBLE)||IsWindowVisible(h))){paintButton(h,reinterpret_cast<HDC>(w));return 0;}
        if(m==WM_ERASEBKGND)return 1;
    }
    auto r=DefSubclassProc(h,m,w,l);
    if(!hc&&(m==WM_SETFOCUS||m==WM_KILLFOCUS||m==WM_ENABLE||m==WM_SETTEXT||m==WM_SETFONT||
        m==BM_SETSTATE||m==WM_KEYDOWN||m==WM_KEYUP||m==WM_LBUTTONDOWN||m==WM_LBUTTONUP))
       InvalidateRect(h,nullptr,TRUE);
    return r;
}
static HWND child(const wchar_t* cls,const wchar_t* text,int id,int x,int y,int w,int h,DWORD style,const wchar_t* semantic,const wchar_t* accessibleName){
    HWND c=CreateWindowExW(0,cls,text,WS_CHILD|WS_TABSTOP|style,x,y,w,h,host,
        reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)),GetModuleHandleW(nullptr),nullptr);
    if(!c)return nullptr;
    if(!annotate(c,semantic,accessibleName)){DestroyWindow(c);return nullptr;}
    if(lstrcmpiW(cls,L"BUTTON")==0){
        if((GetWindowLongPtrW(c,GWL_STYLE)&0xf)!=BS_PUSHBUTTON||!SetWindowSubclass(c,PushPaint,2,0)){
            DestroyWindow(c);return nullptr;
        }
    }
    SendMessageW(c,WM_SETFONT,reinterpret_cast<WPARAM>(font),FALSE);
    ShowWindow(c,SW_SHOW);return c;
}
static void redraw(){InvalidateRect(host,nullptr,TRUE);}
static bool createFind(){
    findWnd=child(L"BUTTON",L"Команды и настройки · Ctrl+K",FIND_ID,220,24,270,34,BS_PUSHBUTTON,L"controls.find",L"Поиск команд и настроек");
    return findWnd!=nullptr;
}
static void updateResults(){
    destroy(resultWnd);destroy(bind1);destroy(bind2);
    if(query==L"диагностика отчёт"){
        resultWnd=child(L"BUTTON",L"Диагностика и отчёт…",RESULT_ID,50,110,440,40,BS_PUSHBUTTON,L"controls.open-diagnostics",L"Диагностика и отчёт");
    }else if(query.empty()){
        bind1=child(L"BUTTON",L"Назначить: действие 1",BIND1_ID,300,110,190,40,BS_PUSHBUTTON,L"controls.bind.1",L"Назначить: действие 1");
        bind2=child(L"BUTTON",L"Назначить: действие 2",BIND2_ID,300,166,190,40,BS_PUSHBUTTON,L"controls.bind.2",L"Назначить: действие 2");
    }
    redraw();
}
static int scalars(const std::wstring& s){
    int n=0;for(size_t i=0;i<s.size();++i){
        wchar_t c=s[i];if(c<32||(c>=127&&c<=159))return -1;
        if(c>=0xd800&&c<=0xdbff){if(i+1>=s.size()||s[i+1]<0xdc00||s[i+1]>0xdfff)return -1;++i;}
        else if(c>=0xdc00&&c<=0xdfff)return -1;
        if(++n>64)return -1;
    }return n;
}
static void readEdit(){
    if(updating||!searching||!editWnd)return;
    wchar_t buf[513]{};int n=GetWindowTextW(editWnd,buf,513);std::wstring next(buf,n);
    if(scalars(next)<0){
        updating=true;SetWindowTextW(editWnd,query.c_str());SendMessageW(editWnd,EM_SETSEL,query.size(),query.size());updating=false;
        return;
    }
    if(next==query)return;query=next;++valueChanges;
    PostMessageW(host,UPDATE_LATER,generation,0);
}
static LRESULT CALLBACK EditProc(HWND h,UINT m,WPARAM w,LPARAM l,UINT_PTR id,DWORD_PTR){
    if(m==WM_NCDESTROY)RemoveWindowSubclass(h,EditProc,id);
    // Reject invalid UIA/native whole-value attempts before Windows mutates
    // text (EM_LIMITTEXT applies only to typed input). No silent restore.
    if(m==WM_SETTEXT){
        const wchar_t* v=reinterpret_cast<const wchar_t*>(l);
        if(!v)return FALSE;
        size_t n=wcsnlen_s(v,513);
        if(n>=513||scalars(std::wstring(v,n))<0)return FALSE;
    }
    if(m==WM_KEYDOWN){
        if(w==VK_RETURN&&resultWnd){PostMessageW(host,OPEN_LATER,generation,0);return 0;}
        if(w==VK_ESCAPE){PostMessageW(host,CANCEL_LATER,generation,0);return 0;}
    }
    return DefSubclassProc(h,m,w,l);
}
static bool beginFind(){
    if(searching||modal)return false;
    destroy(findWnd);++generation;searching=true;query.clear();
    editWnd=child(L"EDIT",L"",EDIT_ID,220,26,220,30,ES_AUTOHSCROLL,L"controls.find",L"Поиск команд и настроек");
    if(!editWnd)return false;
    SendMessageW(editWnd,EM_LIMITTEXT,128,0); // UTF16 capacity; scalar validation remains explicit
    if(!SetWindowSubclass(editWnd,EditProc,1,0))return false;
    SetFocus(editWnd);updateResults();return true;
}
static bool endFind(){
    destroy(editWnd);destroy(resultWnd);destroy(bind1);destroy(bind2);searching=false;query.clear();
    if(!createFind())return false;SetFocus(findWnd);redraw();return true;
}
static LRESULT CALLBACK ModalProc(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_COMMAND&&LOWORD(w)==MODAL_CLOSE&&HIWORD(w)==BN_CLICKED&&reinterpret_cast<HWND>(l)==GetDlgItem(h,MODAL_CLOSE)
      ||m==WM_CLOSE){PostMessageW(host,CLOSE_LATER,0,0);return 0;}
    return DefWindowProcW(h,m,w,l);
}
static bool openModal(int gen){
    if(!searching||!resultWnd||gen!=generation||modal){++guardBlocks;return true;}
    if(!endFind())return false;
    modal=CreateWindowExW(WS_EX_DLGMODALFRAME,L"Pianino.Neon.Diagnostics",L"Диагностика и отчёт",WS_OVERLAPPED|WS_CAPTION|WS_SYSMENU,
        CW_USEDEFAULT,CW_USEDEFAULT,360,150,host,nullptr,GetModuleHandleW(nullptr),nullptr);
    if(!modal)return false;
    if(!CreateWindowExW(0,L"BUTTON",L"Закрыть",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,30,25,180,36,
        modal,reinterpret_cast<HMENU>(static_cast<INT_PTR>(MODAL_CLOSE)),GetModuleHandleW(nullptr),nullptr))return false;
    EnableWindow(host,FALSE);ShowWindow(modal,SW_SHOW);SetForegroundWindow(modal);++opens;return true;
}
static void closeModal(){
    if(!modal)return;EnableWindow(host,TRUE);DestroyWindow(modal);modal=nullptr;++closes;
    SetForegroundWindow(host);SetFocus(findWnd);
}
static LRESULT CALLBACK Proc(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_GETOBJECT&&static_cast<LONG>(l)==UiaRootObjectId&&root){root->AddRef();auto r=UiaReturnRawElementProvider(h,w,l,static_cast<IRawElementProviderSimple*>(root));root->Release();return r;}
    if(m==METRIC){
        switch(w){
        case 0:return generation;case 1:return searching;case 2:return reinterpret_cast<LRESULT>(findWnd);case 3:return reinterpret_cast<LRESULT>(editWnd);
        case 4:return reinterpret_cast<LRESULT>(resultWnd);case 5:return reinterpret_cast<LRESULT>(bind1);case 6:return reinterpret_cast<LRESULT>(bind2);
        case 7:return reinterpret_cast<LRESULT>(modal);case 8:return annotationOk;case 9:return annotationFail;case 10:return clears;
        case 11:return opens;case 12:return closes;case 13:return guardBlocks;case 14:return valueChanges;default:return -1;}
    }
    if(m==WM_COMMAND){
        HWND c=reinterpret_cast<HWND>(l);int id=LOWORD(w),code=HIWORD(w);
        if(id==EDIT_ID&&c==editWnd&&code==EN_CHANGE){readEdit();return 0;}
        if(code==BN_CLICKED&&c&&IsWindowEnabled(host)&&!modal){
            if(id==FIND_ID&&c==findWnd)PostMessageW(h,FIND_LATER,0,0);
            else if(id==RESULT_ID&&c==resultWnd)PostMessageW(h,OPEN_LATER,generation,0);
            return 0;
        }
    }
    if(m==WM_CTLCOLOREDIT&&!highContrast()){SetBkColor(reinterpret_cast<HDC>(w),RGB(20,48,61));SetTextColor(reinterpret_cast<HDC>(w),RGB(220,232,254));return reinterpret_cast<LRESULT>(editBrush);}
    if(m==WM_PAINT){
        PAINTSTRUCT ps{};auto dc=BeginPaint(h,&ps);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,RGB(98,230,238));auto old=SelectObject(dc,font);
        RECT line{50,70,490,104};DrawTextW(dc,L"Настройки / поиск",-1,&line,DT_SINGLELINE);
        if(searching&&!resultWnd&&!bind1){RECT status{50,110,490,150};DrawTextW(dc,L"Ничего не найдено",-1,&status,DT_SINGLELINE);}
        if(searching){RECT count{442,24,490,58};DrawTextW(dc,resultWnd?L"1/1":bind1?L"1/2":L"0/0",-1,&count,DT_CENTER|DT_VCENTER|DT_SINGLELINE);}
        SelectObject(dc,old);EndPaint(h,&ps);return 0;
    }
    if(m==WM_CLOSE){if(modal){++guardBlocks;return 0;}quit=true;PostQuitMessage(0);return 0;}
    if(m==WM_DESTROY){UiaReturnRawElementProvider(h,0,0,nullptr);PostQuitMessage(0);return 0;}
    return DefWindowProcW(h,m,w,l);
}
int wmain(){
    INITCOMMONCONTROLSEX cc{sizeof cc,ICC_STANDARD_CLASSES};if(!InitCommonControlsEx(&cc))return 1;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 2;
    if(FAILED(CoCreateInstance(CLSID_AccPropServices,nullptr,CLSCTX_INPROC_SERVER,IID_IAccPropServices,reinterpret_cast<void**>(&props)))){CoUninitialize();return 3;}
    bg=CreateSolidBrush(RGB(16,20,37));editBrush=CreateSolidBrush(RGB(20,48,61));
    font=CreateFontW(-16,0,0,0,600,FALSE,FALSE,FALSE,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,0,L"Segoe UI");
    WNDCLASSW wc{};wc.lpfnWndProc=Proc;wc.hInstance=GetModuleHandleW(nullptr);wc.lpszClassName=L"Pianino.NativeSearch.Root";wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);wc.hbrBackground=bg;
    if(!RegisterClassW(&wc))return 4;
    wc.lpfnWndProc=ModalProc;wc.lpszClassName=L"Pianino.Neon.Diagnostics";wc.hbrBackground=reinterpret_cast<HBRUSH>(COLOR_WINDOW+1);
    if(!RegisterClassW(&wc))return 4;
    host=CreateWindowW(L"Pianino.NativeSearch.Root",L"Native search capability",WS_OVERLAPPEDWINDOW,CW_USEDEFAULT,CW_USEDEFAULT,560,360,nullptr,nullptr,wc.hInstance,nullptr);
    if(!host)return 5;
    root=new Root();
    if(!createFind())return 6;ShowWindow(host,SW_SHOW);SetForegroundWindow(host);SetFocus(findWnd);
    int code=0;MSG msg{};
    while(true){
        BOOL r=GetMessageW(&msg,nullptr,0,0);if(r<=0){if(r<0)code=7;break;}
        if(msg.hwnd==host&&msg.message==FIND_LATER){if(!beginFind()){code=8;break;}}
        else if(msg.hwnd==host&&msg.message==UPDATE_LATER){if(searching&&int(msg.wParam)==generation)updateResults();}
        else if(msg.hwnd==host&&msg.message==OPEN_LATER){if(!openModal(int(msg.wParam))){code=9;break;}}
        else if(msg.hwnd==host&&msg.message==CLOSE_LATER)closeModal();
        else if(msg.hwnd==host&&msg.message==CANCEL_LATER){if(searching&&int(msg.wParam)==generation&&!endFind()){code=10;break;}}
        else{TranslateMessage(&msg);DispatchMessageW(&msg);}
        if(annotationFail){code=11;break;}
    }
    if(modal)closeModal();destroy(findWnd);destroy(editWnd);destroy(resultWnd);destroy(bind1);destroy(bind2);
    if(root){auto* p=root;root=nullptr;p->live=false;p->disconnecting=true;
        if(SUCCEEDED(UiaDisconnectProvider(static_cast<IRawElementProviderSimple*>(p))))++rootDisconnected;else ++rootErrors;
        p->disconnecting=false;p->Release();}
    if(IsWindow(host))DestroyWindow(host);
    props->Release();DeleteObject(font);DeleteObject(editBrush);DeleteObject(bg);CoUninitialize();
    std::printf("final %d %d %d %d %d %d %d %d %d %d\n",rootCreated.load(),rootDropped.load(),rootDisconnected.load(),rootErrors.load(),annotationOk,annotationFail,clears,opens,closes,guardBlocks);
    return code;
}
