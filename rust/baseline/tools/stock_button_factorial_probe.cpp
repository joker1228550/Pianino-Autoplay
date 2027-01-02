// Diagnostic-only native MTA UIA client. Probe real child HWND plus root subtree.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <UIAutomation.h>
#include <wrl/client.h>
#include <iostream>
#include <sstream>
#include <iomanip>
#include <string>
#include <stdexcept>
#include <vector>
using Microsoft::WRL::ComPtr;
static void check(HRESULT hr){if(FAILED(hr))throw std::runtime_error("HRESULT "+std::to_string(static_cast<unsigned>(hr)));}
static void need(bool ok){if(!ok)throw std::runtime_error("identity mismatch");}
static std::wstring strprop(IUIAutomationElement* e,bool name){
    BSTR v=nullptr;HRESULT hr=name?e->get_CurrentName(&v):e->get_CurrentAutomationId(&v);
    std::wstring s=v?std::wstring(v,SysStringLen(v)):L"";SysFreeString(v);check(hr);return s;
}
static std::string quote(const std::wstring& s){
    std::ostringstream o;o<<'"';
    for(auto c:s)o<<"\\u"<<std::hex<<std::setw(4)<<std::setfill('0')<<static_cast<unsigned>(c);
    o<<'"';return o.str();
}
static std::string runtime(IUIAutomationElement* e){
    SAFEARRAY* a=nullptr;check(e->GetRuntimeId(&a));need(a!=nullptr);
    LONG lo=0,hi=0;HRESULT hr=SafeArrayGetLBound(a,1,&lo);if(SUCCEEDED(hr))hr=SafeArrayGetUBound(a,1,&hi);
    if(FAILED(hr)||hi<lo||hi-lo>31){SafeArrayDestroy(a);throw std::runtime_error("bad runtime id");}
    std::ostringstream s;s<<'[';
    for(LONG i=lo;i<=hi;++i){int v=0;hr=SafeArrayGetElement(a,&i,&v);if(FAILED(hr)){SafeArrayDestroy(a);check(hr);}if(i!=lo)s<<',';s<<v;}
    SafeArrayDestroy(a);s<<']';return s.str();
}
static UINT_PTR handle(IUIAutomationElement* e){UIA_HWND h{};check(e->get_CurrentNativeWindowHandle(&h));return reinterpret_cast<UINT_PTR>(h);}
struct Info{
    int pid=0;CONTROLTYPEID type=0;BOOL enabled=FALSE,offscreen=TRUE;
    UINT_PTR hwnd=0;std::wstring id,name;std::string rid;bool invoke=false;
    ComPtr<IUIAutomationInvokePattern> pattern;
    explicit Info(IUIAutomationElement* e){
        check(e->get_CurrentProcessId(&pid));check(e->get_CurrentControlType(&type));check(e->get_CurrentIsEnabled(&enabled));check(e->get_CurrentIsOffscreen(&offscreen));
        hwnd=handle(e);id=strprop(e,false);name=strprop(e,true);rid=runtime(e);
        auto hr=e->GetCurrentPatternAs(UIA_InvokePatternId,IID_PPV_ARGS(pattern.GetAddressOf()));
        invoke=SUCCEEDED(hr)&&pattern.Get()!=nullptr;
    }
    std::string json()const{
        std::ostringstream o;o<<"{\"pid\":"<<pid<<",\"hwnd\":"<<hwnd<<",\"type\":"<<type<<",\"enabled\":"<<(enabled?"true":"false")<<",\"offscreen\":"<<(offscreen?"true":"false")
        <<",\"id\":"<<quote(id)<<",\"name\":"<<quote(name)<<",\"runtime\":"<<rid<<",\"invoke\":"<<(invoke?"true":"false")<<"}";return o.str();
    }
};
int main(int argc,char** argv){
    if(argc!=4)return 2;auto rootH=reinterpret_cast<HWND>(static_cast<UINT_PTR>(std::stoull(argv[1])));auto childH=reinterpret_cast<HWND>(static_cast<UINT_PTR>(std::stoull(argv[2])));int pid=std::stoi(argv[3]);
    DWORD a=0,b=0;GetWindowThreadProcessId(rootH,&a);GetWindowThreadProcessId(childH,&b);if(a!=static_cast<DWORD>(pid)||a!=b||GetParent(childH)!=rootH)return 3;
    if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return 4;
    int code=0;
    try{
        ComPtr<IUIAutomation> automation;check(CoCreateInstance(CLSID_CUIAutomation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(automation.GetAddressOf())));
        ComPtr<IUIAutomationElement> root,direct;check(automation->ElementFromHandle(rootH,root.GetAddressOf()));check(automation->ElementFromHandle(childH,direct.GetAddressOf()));
        Info rt(root.Get()),dt(direct.Get());need(rt.pid==pid&&dt.pid==pid&&dt.hwnd==reinterpret_cast<UINT_PTR>(childH));
        ComPtr<IUIAutomationElementArray> all;ComPtr<IUIAutomationCondition> cond;check(automation->CreateTrueCondition(cond.GetAddressOf()));check(root->FindAll(TreeScope_Subtree,cond.Get(),all.GetAddressOf()));
        int n=0;check(all->get_Length(&n));need(n>=1&&n<=64);
        int exact=0;std::vector<std::string> matches;
        for(int j=0;j<n;++j){
            ComPtr<IUIAutomationElement> e;check(all->GetElement(j,e.GetAddressOf()));Info v(e.Get());
            if(v.pid==pid&&v.id==L"controls.find")++exact;
            if(v.pid==pid&&v.hwnd==reinterpret_cast<UINT_PTR>(childH)&&!v.offscreen)matches.push_back(v.json());
        }
        bool attempted=dt.type==UIA_ButtonControlTypeId&&dt.invoke&&dt.enabled&&!dt.offscreen;
        HRESULT call=attempted?dt.pattern->Invoke():S_FALSE;
        std::cout<<"{\"root\":"<<rt.json()<<",\"direct\":"<<dt.json()<<",\"tree_count\":"<<n<<",\"exact_id_count\":"<<exact<<",\"matches\":[";
        for(size_t i=0;i<matches.size();++i){if(i)std::cout<<',';std::cout<<matches[i];}
        std::cout<<"],\"attempted\":"<<(attempted?"true":"false")<<",\"invoke_hr\":"<<static_cast<unsigned>(call)<<"}"<<std::endl;
        if(attempted&&FAILED(call))code=5;
    }catch(const std::exception& e){std::cerr<<e.what()<<std::endl;code=6;}
    CoUninitialize();return code;
}
