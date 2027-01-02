// Diagnostic-only independent native UIA consumer with explicit lifetime barriers.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <UIAutomation.h>
#include <wrl/client.h>
#include <iostream>
#include <sstream>
#include <array>
#include <string>
#include <stdexcept>
using Microsoft::WRL::ComPtr;
static void check(HRESULT hr){if(FAILED(hr))throw std::runtime_error("HRESULT "+std::to_string(static_cast<unsigned>(hr)));}
static void need(bool ok){if(!ok)throw std::runtime_error("semantic control mismatch");}
static std::wstring prop(IUIAutomationElement* e,bool name){
    BSTR v=nullptr;HRESULT hr=name?e->get_CurrentName(&v):e->get_CurrentAutomationId(&v);
    std::wstring s=v?std::wstring(v,SysStringLen(v)):L"";SysFreeString(v);check(hr);return s;
}
static std::string runtime(IUIAutomationElement* e){
    SAFEARRAY* a=nullptr;check(e->GetRuntimeId(&a));need(a!=nullptr);
    LONG lo=0,hi=0;HRESULT hr=SafeArrayGetLBound(a,1,&lo);if(SUCCEEDED(hr))hr=SafeArrayGetUBound(a,1,&hi);
    if(FAILED(hr)||hi<lo||hi-lo>31){SafeArrayDestroy(a);throw std::runtime_error("bad runtime id");}
    std::ostringstream s;
    for(LONG i=lo;i<=hi;++i){int v=0;hr=SafeArrayGetElement(a,&i,&v);if(FAILED(hr)){SafeArrayDestroy(a);check(hr);}s<<v<<',';}
    SafeArrayDestroy(a);return s.str();
}
int main(int argc,char** argv){
    if(argc!=4)return 2;
    HWND hwnd=reinterpret_cast<HWND>(static_cast<UINT_PTR>(std::stoull(argv[1])));
    int expected=std::stoi(argv[2]);bool custom=std::string(argv[3])=="custom";
    DWORD owned=0;GetWindowThreadProcessId(hwnd,&owned);if(owned!=static_cast<DWORD>(expected))return 3;
    HRESULT hr=CoInitializeEx(nullptr,COINIT_MULTITHREADED);if(FAILED(hr))return 4;
    bool initialized=true;
    ComPtr<IUIAutomation> uia;ComPtr<IUIAutomationElement> root,leaf;
    ComPtr<IUIAutomationElementArray> all;ComPtr<IUIAutomationCondition> condition;
    ComPtr<IUIAutomationInvokePattern> invoke;
    auto release_elements=[&](){invoke.Reset();leaf.Reset();all.Reset();condition.Reset();root.Reset();};
    try{
        check(CoCreateInstance(CLSID_CUIAutomation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(uia.GetAddressOf())));
        std::cout<<"ready"<<std::endl;
        std::string command;int cycles=0,stage=0;
        while(std::getline(std::cin,command)){
            if(command=="cycle"&&stage==0&&cycles<50){
                release_elements();
                check(uia->ElementFromHandle(hwnd,root.GetAddressOf()));
                int pid=0;check(root->get_CurrentProcessId(&pid));need(pid==expected);
                if(custom)need(prop(root.Get(),false)==L"pianino.studio");
                check(uia->CreateTrueCondition(condition.GetAddressOf()));
                check(root->FindAll(TreeScope_Subtree,condition.Get(),all.GetAddressOf()));
                int n=0;check(all->get_Length(&n));need(n>=33&&n<=512);
                std::array<std::string,33> ids{};
                for(int j=0;j<n;++j){
                    ComPtr<IUIAutomationElement> e;check(all->GetElement(j,e.GetAddressOf()));
                    auto id=prop(e.Get(),false);std::wstring prefix=custom?L"controls.contrast.":L"";
                    if(custom&&id.rfind(prefix,0)!=0)continue;
                    auto suffix=id.substr(prefix.size());
                    if(suffix.size()!=3||suffix.find_first_not_of(L"0123456789")!=std::wstring::npos)continue;
                    int k=std::stoi(suffix)-101;if(k<0||k>=33)continue;
                    need(ids[k].empty());CONTROLTYPEID type=0;BOOL enabled=FALSE;
                    check(e->get_CurrentProcessId(&pid));check(e->get_CurrentControlType(&type));check(e->get_CurrentIsEnabled(&enabled));
                    need(pid==expected&&type==UIA_ButtonControlTypeId&&enabled&&prop(e.Get(),true)==L"Cycle 1 item "+std::to_wstring(k+1));
                    ComPtr<IUIAutomationInvokePattern> p;
                    check(e->GetCurrentPatternAs(UIA_InvokePatternId,IID_PPV_ARGS(p.GetAddressOf())));
                    need(p.Get()!=nullptr);ids[k]=runtime(e.Get());
                    if(k==0){leaf=e;invoke=p;}
                }
                for(auto& id:ids)need(!id.empty());
                need(invoke.Get()!=nullptr);check(invoke->Invoke());++cycles;
                std::cout<<"cycle "<<cycles;for(auto& id:ids)std::cout<<" "<<id;std::cout<<std::endl;
            }else if(command=="elements"&&stage==0&&cycles==50){
                release_elements();stage=1;std::cout<<"elements"<<std::endl;
            }else if(command=="automation"&&stage==1){
                uia.Reset();stage=2;std::cout<<"automation"<<std::endl;
            }else if(command=="com"&&stage==2){
                CoUninitialize();initialized=false;stage=3;std::cout<<"com"<<std::endl;
            }else if(command=="exit"&&stage==3){
                std::cout<<"exit"<<std::endl;return 0;
            }else throw std::runtime_error("invalid command or stage");
        }
        throw std::runtime_error("unexpected EOF");
    }catch(const std::exception& e){
        std::cerr<<e.what()<<std::endl;release_elements();uia.Reset();if(initialized)CoUninitialize();return 5;
    }
}
