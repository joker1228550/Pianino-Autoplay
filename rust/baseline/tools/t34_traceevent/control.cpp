#include <windows.h>
#include <cstdio>
#include <array>
#include <cstdlib>
static LONGLONG qpc(){ LARGE_INTEGER n; if(!QueryPerformanceCounter(&n))std::abort(); return n.QuadPart; }
int wmain(int argc, wchar_t** argv){
 if(argc!=2)return 2;
 FILE* out=nullptr;
 if(_wfopen_s(&out,argv[1],L"wt")||!out)return 3;
 fprintf(out,"%lu %lu\n",GetCurrentProcessId(),GetCurrentThreadId());
 std::array<HANDLE,17> handles{};
 for(int round=0;round<2;round++){
  for(auto &h:handles){
   auto a=qpc(); h=CreateEventW(nullptr,TRUE,FALSE,nullptr); auto b=qpc();
   if(!h)return 4;
   fprintf(out,"C %llu %lld %lld\n",(unsigned long long)(ULONG_PTR)h,a,b);
  }
  Sleep(250);
  for(auto h:handles){
   auto a=qpc(); BOOL ok=CloseHandle(h); auto b=qpc();
   if(!ok)return 5;
   fprintf(out,"X %llu %lld %lld\n",(unsigned long long)(ULONG_PTR)h,a,b);
  }
 }
 return fclose(out)!=0;
}
