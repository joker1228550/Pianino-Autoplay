using Microsoft.Diagnostics.Tracing;
using Microsoft.Diagnostics.Tracing.Etlx;
using Microsoft.Diagnostics.Tracing.Parsers.Kernel;
using System.Text.Json;
using System.Globalization;

record Expected(bool Create, int Handle, long Start, long End);
record Seen(bool Create, int Handle, ulong Object, int Type, long Time, string[] Modules);
static class Program
{
 static void Need(bool condition, string message) { if(!condition) throw new InvalidDataException(message); }
 static string SafeModule(TraceCodeAddress address)
 {
   var x=address.ModuleFilePath;
   if(string.IsNullOrEmpty(x)) return "[unresolved]";
   var basename=Path.GetFileName(x).ToLowerInvariant();
   // Only known binaries may leave the private trace. No private path, function, address or name.
   return basename switch {
      "ntdll.dll" or "kernelbase.dll" or "kernel32.dll" or "ntoskrnl.exe" or "ntkrnlmp.exe"
      or "t34-etw-control.exe" or "pianino_studio.exe" or "uiautomationcore.dll"
      or "combase.dll" or "ole32.dll" or "oleaut32.dll" or "rpcrt4.dll"
      or "user32.dll" or "win32u.dll" or "win32kbase.sys" or "win32kfull.sys"
      or "ucrtbase.dll" or "vcruntime140.dll" => basename,
      _ => "[other-module]"
   };
 }
 static string[] Modules(TraceEvent e)
 {
   var frames=new List<string>();
   for(var s=e.CallStack();s!=null;s=s.Caller)
   {
      Need(frames.Count<512,"stack depth");
      frames.Add(s.CodeAddress==null?"[unresolved]":SafeModule(s.CodeAddress));
   }
   return frames.ToArray();
 }
 static int Main(string[] args)
 {
  try {
   Need(args.Length==2,"arguments");
   var lines=File.ReadAllLines(args[1]);
   var who=lines[0].Split(' ');
   var pid=int.Parse(who[0]); var tid=int.Parse(who[1]);
   var expected=lines.Skip(1).Select(l=>{
      var v=l.Split(' ');
      return new Expected(v[0]=="C",int.Parse(v[1]),long.Parse(v[2]),long.Parse(v[3]));
   }).ToArray();
   Need(expected.Length==68&&expected.Count(x=>x.Create)==34,"known control operations");
   var seen=new List<Seen>();
   var options=new TraceLogOptions{ConversionLog=TextWriter.Null};
   using var log=new TraceLog(TraceLog.CreateFromEventTraceLogFile(args[0],args[0]+".etlx",options));
   Console.WriteLine("TRACE_EVENT_LOST "+log.EventsLost);
   Need(log.EventsLost==0,"trace lost events");
   using var source=log.Events.GetSource();
   int rawCreates=0, rawCloses=0;
   void Observe(ObjectHandleTraceData e,bool create){
      if(e.ProcessID!=pid || e.ThreadID!=tid)return;
      if(create)rawCreates++;else rawCloses++;
      #pragma warning disable CS0618
      var time=e.TimeStampQPC;
      #pragma warning restore CS0618
      if(!expected.Any(x=>x.Create==create&&x.Handle==e.Handle&&time>=x.Start&&time<=x.End))return;
      seen.Add(new Seen(create,e.Handle,e.Object,e.ObjectType,time,Modules(e)));
   }
   source.Kernel.ObjectCreateHandle+=e=>Observe(e,true);
   source.Kernel.ObjectCloseHandle+=e=>Observe(e,false);
   source.Process();
   Need(source.EventsLost==0,"read lost events");
   var matched=new List<Seen>();
   foreach(var exp in expected){
      var hits=seen.Where(x=>x.Create==exp.Create&&x.Handle==exp.Handle&&x.Time>=exp.Start&&x.Time<=exp.End).ToArray();
      if(hits.Length!=1) {
         Console.WriteLine(JsonSerializer.Serialize(new{stage="match",rawCreates,rawCloses,matched=matched.Count,seen=seen.Count,hits=hits.Length}));
         throw new InvalidDataException("exact QPC/PID/TID/handle identity mismatch");
      }
      matched.Add(hits[0]);
   }
   var live=new Dictionary<int,Seen>(); var used=new HashSet<int>(); int reused=0,createStacks=0,closeStacks=0;
   var createModules=new SortedDictionary<string,int>();var closeModules=new SortedDictionary<string,int>();
   foreach(var x in matched){
      Need(x.Object!=0,"object identity");
      bool hasControl=x.Modules.Contains("t34-etw-control.exe");
      bool hasNative=x.Modules.Contains("ntdll.dll")||x.Modules.Contains("kernelbase.dll");
      var histogram=x.Create?createModules:closeModules;
      foreach(var mod in x.Modules.Distinct())histogram[mod]=histogram.GetValueOrDefault(mod)+1;
      if(x.Create){
         Need(live.TryAdd(x.Handle,x),"duplicate live handle");
         if(!used.Add(x.Handle))reused++;
         if(hasControl&&hasNative)createStacks++;
      } else {
         Need(live.Remove(x.Handle,out var old)&&old.Object==x.Object&&old.Type==x.Type&&old.Time<=x.Time,"close object/generation mismatch");
         if(hasControl&&hasNative)closeStacks++;
      }
   }
   Console.WriteLine(JsonSerializer.Serialize(new{stage="aggregate",expected=68,matched=matched.Count,opens=34,closes=34,live=live.Count,reused,createStacks,closeStacks,createModules,closeModules,lost=log.EventsLost}));
   Need(live.Count==0&&reused>0&&createStacks==34&&closeStacks==34,"complete calibrated lifecycle and stack modules required");
   return 0;
  } catch(Exception e) { Console.WriteLine("TRACE_EVENT_PROBE_FAIL "+e.GetType().Name+": "+(e is InvalidDataException?e.Message:"private diagnostic error")); return 1; }
 }
}
