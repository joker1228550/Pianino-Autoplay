// Native fixture only. Both processes belong to this controlled test.
#include <windows.h>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>
static LONGLONG now(){LARGE_INTEGER q;if(!QueryPerformanceCounter(&q))std::abort();return q.QuadPart;}
static unsigned long long number(HANDLE h){return (unsigned long long)(ULONG_PTR)h;}
static void need(bool b){if(!b)std::exit(30);}
static FILE* receipt_file;
static void openlog(const std::wstring& p){need(!_wfopen_s(&receipt_file,p.c_str(),L"wt")&&receipt_file);}
static HANDLE make(){
 auto a=now();auto h=CreateEventW(nullptr,TRUE,TRUE,nullptr);auto b=now();need(h!=nullptr);
 fprintf(receipt_file,"C %lu %lu %llu %lld %lld\n",GetCurrentProcessId(),GetCurrentThreadId(),number(h),a,b);
 return h;
}
static void closeown(HANDLE h){
 need(WaitForSingleObject(h,0)==WAIT_OBJECT_0);
 auto a=now();BOOL ok=CloseHandle(h);auto b=now();need(ok!=FALSE);
 fprintf(receipt_file,"X %lu %lu %llu %lld %lld\n",GetCurrentProcessId(),GetCurrentThreadId(),number(h),a,b);
}
static HANDLE dup(HANDLE srcProcess,DWORD srcPID,HANDLE src,HANDLE destProcess,DWORD destPID,bool closeSource){
 HANDLE dest=nullptr;auto a=now();
 BOOL ok=DuplicateHandle(srcProcess,src,destProcess,&dest,0,FALSE,DUPLICATE_SAME_ACCESS|(closeSource?DUPLICATE_CLOSE_SOURCE:0));auto b=now();
 need(ok&&dest);
 fprintf(receipt_file,"D %lu %lu %lu %llu %lu %llu %d %lld %lld\n",GetCurrentProcessId(),GetCurrentThreadId(),srcPID,number(src),destPID,number(dest),closeSource?1:0,a,b);
 if(closeSource && srcPID==GetCurrentProcessId() && (destPID!=srcPID||dest!=src)){
   DWORD f=0;SetLastError(0);need(!GetHandleInformation(src,&f)&&GetLastError()==ERROR_INVALID_HANDLE);
 }
 return dest;
}
static void send(const std::wstring& p,const std::vector<unsigned long long>& vals){
 auto tmp=p+L".tmp"; FILE* f=nullptr;need(!_wfopen_s(&f,tmp.c_str(),L"wt")&&f);
 for(auto v:vals)fprintf(f,"%llu\n",v);
 need(fclose(f)==0);need(MoveFileExW(tmp.c_str(),p.c_str(),MOVEFILE_REPLACE_EXISTING)!=FALSE);
}
static std::vector<unsigned long long> recv(const std::wstring& p,int n){
 for(int i=0;i<500;i++){
  FILE* f=nullptr;if(!_wfopen_s(&f,p.c_str(),L"rt")&&f){
   std::vector<unsigned long long> r;unsigned long long a=0;
   while(fscanf_s(f,"%llu",&a)==1)r.push_back(a);
   fclose(f);need((int)r.size()==n);return r;
  }
  Sleep(20);
 }
 std::exit(31);
}
static HANDLE hval(unsigned long long x){return (HANDLE)(ULONG_PTR)x;}
static int child(DWORD parent,const std::wstring& folder){
 DWORD me=GetCurrentProcessId();openlog(folder+L"\\child.txt");
 auto in=recv(folder+L"\\incoming.txt",2);
 closeown(hval(in[0]));closeown(hval(in[1]));
 auto src=make();auto back=make();
 HANDLE pp=OpenProcess(PROCESS_DUP_HANDLE,FALSE,parent);need(pp!=nullptr);
 auto remote=dup(GetCurrentProcess(),me,back,pp,parent,true);
 // Parent calls DuplicateHandle with child source: verifies source PID != caller PID.
 send(folder+L"\\return.txt",{number(src),number(remote)});
 recv(folder+L"\\done.txt",1);
 closeown(src);
 CloseHandle(pp);
 need(fclose(receipt_file)==0);return 0;
}
int wmain(int argc,wchar_t** argv){
 if(argc==4&&std::wstring(argv[1])==L"--child")return child(wcstoul(argv[2],nullptr,10),argv[3]);
 if(argc!=2)return 2;
 std::wstring folder=argv[1];DWORD me=GetCurrentProcessId();openlog(folder+L"\\parent.txt");
 auto self=GetCurrentProcess();
 auto a=make(),b=dup(self,me,a,self,me,false);
 closeown(a);closeown(b);
 a=make();b=dup(self,me,a,self,me,true);closeown(b);
 wchar_t exe[MAX_PATH];need(GetModuleFileNameW(nullptr,exe,MAX_PATH)>0);
 std::wstring cmd=L"\""+std::wstring(exe)+L"\" --child "+std::to_wstring(me)+L" \""+folder+L"\"";
 STARTUPINFOW si{};si.cb=sizeof(si);PROCESS_INFORMATION pi{};
 need(CreateProcessW(exe,cmd.data(),nullptr,nullptr,FALSE,0,nullptr,nullptr,&si,&pi)!=FALSE);
 CloseHandle(pi.hThread);
 a=make();b=dup(self,me,a,pi.hProcess,pi.dwProcessId,false);closeown(a);
 auto c=make(),d=dup(self,me,c,pi.hProcess,pi.dwProcessId,true);
 send(folder+L"\\incoming.txt",{number(b),number(d)});
 auto returned=recv(folder+L"\\return.txt",2);
 auto borrowed=dup(pi.hProcess,pi.dwProcessId,hval(returned[0]),self,me,false);
 closeown(borrowed);closeown(hval(returned[1]));
 send(folder+L"\\done.txt",{1});
 need(WaitForSingleObject(pi.hProcess,10000)==WAIT_OBJECT_0);
 DWORD code=1;need(GetExitCodeProcess(pi.hProcess,&code)&&code==0);
 CloseHandle(pi.hProcess);
 need(fclose(receipt_file)==0);return 0;
}
