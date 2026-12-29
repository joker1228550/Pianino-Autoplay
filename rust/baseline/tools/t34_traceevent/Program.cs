using Microsoft.Diagnostics.Tracing;
using Microsoft.Diagnostics.Tracing.Etlx;
using Microsoft.Diagnostics.Tracing.Parsers.Kernel;
using System.Text.Json;
using System.Globalization;

record Expected(bool Create, int Handle, long Start, long End);
record Seen(bool Create, int Handle, ulong Object, int Type, long Time, string[] Modules, string Origin="direct");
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
      or "t34-etw-control.exe" or "t34-etw-duplicate.exe" or "pianino_studio.exe" or "uiautomationcore.dll"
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

 static int App(string etl,string identity)
 {
   using var doc=JsonDocument.Parse(File.ReadAllText(identity));
   var pid=doc.RootElement.GetProperty("pid").GetInt32();
   var snapshots=doc.RootElement.GetProperty("snapshots").EnumerateArray().Select(x=>new{
      Phase=x.GetProperty("phase").GetString(),
      Index=x.GetProperty("index").GetInt32(),
      Start=x.GetProperty("start").GetInt64(),
      End=x.GetProperty("end").GetInt64(),
      Handles=x.GetProperty("handles").EnumerateObject().ToDictionary(y=>int.Parse(y.Name),y=>y.Value.GetInt32())
   }).ToArray();
   Need(snapshots.Length==7&&snapshots[0].Index==4&&snapshots[2].Index==6&&snapshots[5].Index==50,"snapshot sequence");
   using var log=new TraceLog(TraceLog.CreateFromEventTraceLogFile(etl,etl+".etlx",new TraceLogOptions{ConversionLog=TextWriter.Null}));
   Console.WriteLine("APP_EVENTS_LOST "+log.EventsLost);
   Need(log.EventsLost==0,"trace lost events");
   using var source=log.Events.GetSource();
   var events=new List<Seen>();var duplicateEvents=new List<(long Time,int SourceHandle,int TargetHandle,int Source,int Target,int Caller,bool Recorded)>();
   #pragma warning disable CS0618
   void Record(ObjectHandleTraceData e,bool opens){
      if(e.ProcessID==pid)events.Add(new Seen(opens,e.Handle,e.Object,e.ObjectType,e.TimeStampQPC,opens?Modules(e):Array.Empty<string>()));
   }
   source.Kernel.ObjectCreateHandle+=e=>Record(e,true);
   source.Kernel.ObjectCloseHandle+=e=>Record(e,false);
   source.Kernel.ObjectDuplicateHandle+=e=>{
      if(e.TargetProcessID!=pid&&e.SourceProcessID!=pid)return;
      // Native independent control confirmed no separate HandleCreate for
      // duplicate targets; the typed event installs the target generation.
      // Third-party caller is not calibrated, so keep explicit ambiguity.
      bool install=e.TargetProcessID==pid&&(e.ProcessID==e.SourceProcessID||e.ProcessID==e.TargetProcessID)
                   &&e.Object!=0&&e.TargetHandle>0&&e.ObjectType>0;
      duplicateEvents.Add((e.TimeStampQPC,e.SourceHandle,e.TargetHandle,e.SourceProcessID,e.TargetProcessID,e.ProcessID,install));
      if(install)events.Add(new Seen(true,e.TargetHandle,e.Object,e.ObjectType,e.TimeStampQPC,
                              Modules(e),e.ProcessID==pid?"duplicate-local-emitter":"duplicate-remote-emitter"));
   };
   #pragma warning restore CS0618
   source.Process();
   Need(source.EventsLost==0,"trace read lost events");
   var byHandle=events.GroupBy(e=>e.Handle).ToDictionary(g=>g.Key,g=>g.OrderBy(e=>e.Time).ToArray());
   var initial=snapshots[2]; // cycle 6, same no-panel settled state as last three
   var comparisons=new List<object>();
   foreach(var end in snapshots.Skip(3)){
      var newlyNumbered=end.Handles.Keys.Except(initial.Handles.Keys).ToArray();
      var removed=initial.Handles.Keys.Except(end.Handles.Keys).Count();
      int attributed=0,unresolved=0,replaced=0;
      var histogram=new SortedDictionary<string,int>();
      var modules=new SortedDictionary<string,int>();
      var unresolvedReasons=new SortedDictionary<string,int>();
      var origins=new SortedDictionary<string,int>();
      void Refusal(string why){unresolved++;unresolvedReasons[why]=unresolvedReasons.GetValueOrDefault(why)+1;}
      foreach(var h in end.Handles.Keys){
         if(!byHandle.TryGetValue(h,out var all)) {
            if(!initial.Handles.ContainsKey(h))Refusal("no_event");
            continue;
         }
         var lastStart=all.LastOrDefault(e=>e.Time<initial.Start);
         var lastEnd=all.LastOrDefault(e=>e.Time<end.Start);
         bool newNumber=!initial.Handles.ContainsKey(h);
         bool newGeneration=lastEnd!=null&&lastEnd.Create&&lastEnd.Time>initial.End;
         if(!newNumber) {
            // Record replacements separately, never count as net new handle number.
            if(newGeneration)replaced++;
            continue;
         }
         if(lastEnd==null||!lastEnd.Create||!newGeneration){Refusal("no_current_create_after_initial");continue;}
         if(lastEnd.Object==0||lastEnd.Type!=end.Handles[h]){Refusal("object_type_mismatch");continue;}
         if(all.Any(e=>e.Time>=end.Start&&e.Time<=end.End)||all.Any(e=>e.Time>=initial.Start&&e.Time<=initial.End)){Refusal("snapshot_race");continue;}
         if(duplicateEvents.Any(e=>e.Target==pid&&e.TargetHandle==h&&!e.Recorded&&e.Time>=lastEnd.Time&&e.Time<=end.End)){Refusal("duplicate_install_unverified");continue;}
         // CLOSE_SOURCE has no flag in the ETW payload; our native fixture
         // validated caller-source closes only. A remote caller using this
         // source slot might have closed it; do not infer its lifecycle.
         if(duplicateEvents.Any(e=>e.Source==pid&&e.SourceHandle==h&&e.Caller!=pid&&e.Time>=lastEnd.Time&&e.Time<=end.End)){Refusal("remote_source_close_ambiguous");continue;}
         var sameTime=all.Count(e=>e.Time==lastEnd.Time);
         if(sameTime!=1){Refusal("duplicate_timestamp");continue;}
         var prior=all.Where(e=>e.Time<lastEnd.Time).LastOrDefault();
         if(prior!=null&&prior.Create){Refusal("unclosed_prior_generation");continue;}
         // Validate any previously observed close paired with its preceding create.
         bool bad=false; Seen? prev=null;
         foreach(var ev in all.Where(e=>e.Time<=lastEnd.Time)){
            if(prev!=null&&prev.Create&&(ev.Create||prev.Object!=ev.Object||prev.Type!=ev.Type)){bad=true;break;}
            prev=ev;
         }
         if(bad){Refusal("prior_lifetime_mismatch");continue;}
         if(lastEnd.Modules.Length==0||lastEnd.Modules.All(x=>x.StartsWith("["))){Refusal("no_module_stack");continue;}
         attributed++;
         origins[lastEnd.Origin]=origins.GetValueOrDefault(lastEnd.Origin)+1;
         string key="type="+end.Handles[h]+"; origin="+lastEnd.Origin+"; "+string.Join(">",lastEnd.Modules);
         histogram[key]=histogram.GetValueOrDefault(key)+1;
         foreach(var m in lastEnd.Modules.Distinct())modules[m]=modules.GetValueOrDefault(m)+1;
      }
      Need(attributed+unresolved==newlyNumbered.Length,"attribution conservation");
      comparisons.Add(new{end.Phase,end.Index,initialCount=initial.Handles.Count,finalCount=end.Handles.Count,newNumbers=newlyNumbered.Length,removed,replaced,attributed,unresolved,unresolvedReasons,origins,modules,stackSignatures=histogram});
   }
   Console.WriteLine(JsonSerializer.Serialize(new{stage="app",initialCycle=6,comparisons,
      directCreates=events.Count(e=>e.Create&&e.Origin=="direct"),duplicateTargetInstalls=events.Count(e=>e.Create&&e.Origin!="direct"),closes=events.Count(e=>!e.Create),duplicatePathEvents=duplicateEvents.Count,lost=log.EventsLost,production_acceptance=false}));
   // Diagnostic completeness is bounded to explicit accounted new handles, not gate acceptance.
   return 0;
 }

 record Op(char Kind,int Caller,int Tid,int Source,int SourceHandle,int Target,int TargetHandle,bool CloseSource,long Start,long End);
 record Raw(bool Create,int Pid,int Tid,int Handle,ulong Object,int Type,long Time,string[] Modules);
 record Dup(int Pid,int Tid,int Source,int SourceHandle,int Target,int TargetHandle,ulong Object,int Type,long Time,string[] Modules);
 static int DuplicateControl(string etl,string folder)
 {
   var operations=new List<Op>();
   foreach(var name in new[]{"parent.txt","child.txt"}){
      foreach(var line in File.ReadAllLines(Path.Combine(folder,name))){
         var v=line.Split(' ');char k=v[0][0];
         int I(int i)=>int.Parse(v[i]);long L(int i)=>long.Parse(v[i]);
         if(k=='D')operations.Add(new(k,I(1),I(2),I(3),I(4),I(5),I(6),I(7)==1,L(8),L(9)));
         else {Need(k=='C'||k=='X',"fixture op");operations.Add(new(k,I(1),I(2),I(1),I(3),I(1),I(3),false,L(4),L(5)));}
      }
   }
   operations=operations.OrderBy(x=>x.Start).ToList();
   Need(operations.Count(x=>x.Kind=='C')==6&&operations.Count(x=>x.Kind=='D')==6&&operations.Count(x=>x.Kind=='X')==9&&operations.Count(x=>x.CloseSource)==3,"fixture operation geometry");
   var pids=operations.Select(x=>x.Caller).Distinct().ToHashSet();
   Need(pids.Count==2,"fixture owned processes");
   using var log=new TraceLog(TraceLog.CreateFromEventTraceLogFile(etl,etl+".etlx",new TraceLogOptions{ConversionLog=TextWriter.Null}));
   Console.WriteLine("DUP_TRACE_LOST "+log.EventsLost);
   Need(log.EventsLost==0,"trace lost events");
   using var source=log.Events.GetSource();
   var rows=new List<Raw>();var dups=new List<Dup>();
   #pragma warning disable CS0618
   void Observe(ObjectHandleTraceData e,bool create){
      if(pids.Contains(e.ProcessID))rows.Add(new(create,e.ProcessID,e.ThreadID,e.Handle,e.Object,e.ObjectType,e.TimeStampQPC,Modules(e)));
   }
   source.Kernel.ObjectCreateHandle+=e=>Observe(e,true);
   source.Kernel.ObjectCloseHandle+=e=>Observe(e,false);
   source.Kernel.ObjectDuplicateHandle+=e=>{
      if(pids.Contains(e.SourceProcessID)||pids.Contains(e.TargetProcessID)||pids.Contains(e.ProcessID))
       dups.Add(new(e.ProcessID,e.ThreadID,e.SourceProcessID,e.SourceHandle,e.TargetProcessID,e.TargetHandle,e.Object,e.ObjectType,e.TimeStampQPC,Modules(e)));
   };
   #pragma warning restore CS0618
   source.Process();Need(source.EventsLost==0,"read lost events");
   var live=new Dictionary<(int,int),(ulong Object,int Type)>();
   int create=0,close=0,dup=0,implicitClose=0,dupStack=0,auxCreate=0,auxCreateStack=0;
   var patterns=new SortedDictionary<string,int>();
   bool Native(string[] m)=>m.Contains("t34-etw-duplicate.exe")&&(m.Contains("ntdll.dll")||m.Contains("kernelbase.dll"));
   bool Inside(long t,Op e)=>t>=e.Start&&t<=e.End;
   foreach(var o in operations){
      var src=(o.Source,o.SourceHandle);var dst=(o.Target,o.TargetHandle);
      if(o.Kind!='D'){
         var match=rows.Where(r=>r.Create==(o.Kind=='C')&&r.Pid==o.Caller&&r.Tid==o.Tid&&r.Handle==o.SourceHandle&&Inside(r.Time,o)).ToArray();
         if(match.Length!=1){Console.WriteLine(JsonSerializer.Serialize(new{kind=o.Kind,hits=match.Length,create,close,dup}));throw new InvalidDataException("explicit event identity");}
         var r=match[0];Need(r.Object!=0&&Native(r.Modules),"explicit stack+object");
         if(o.Kind=='C'){Need(live.TryAdd(src,(r.Object,r.Type)),"create live exists");create++;}
         else{Need(live.Remove(src,out var old)&&old.Object==r.Object&&old.Type==r.Type,"explicit close generation");close++;}
         continue;
      }
      Need(src!=dst||o.CloseSource,"same numeric slot only allowed for explicit source-close");
      Need(live.TryGetValue(src,out var oldSource),"source is live generation");
      var dm=dups.Where(d=>d.Source==o.Source&&d.SourceHandle==o.SourceHandle&&d.Target==o.Target&&d.TargetHandle==o.TargetHandle&&Inside(d.Time,o)).ToArray();
      if(dm.Length!=1){Console.WriteLine(JsonSerializer.Serialize(new{stage="duplicate",hits=dm.Length,inwindow=dups.Count(d=>Inside(d.Time,o)),create,close,dup,same=o.Source==o.Target,callerIsSource=o.Caller==o.Source,closeSource=o.CloseSource}));throw new InvalidDataException("typed source/destination identity");}
      var d=dm[0];
      Need(d.Pid==o.Caller&&d.Tid==o.Tid&&d.Object==oldSource.Object&&d.Type==oldSource.Type,"duplicate emitter/object/type");
      var targetCreates=rows.Where(r=>r.Create&&r.Handle==o.TargetHandle&&r.Object==d.Object&&r.Type==d.Type&&Inside(r.Time,o)&&r.Tid==o.Tid).ToArray();
      var sourceCloses=rows.Where(r=>!r.Create&&r.Handle==o.SourceHandle&&r.Object==d.Object&&r.Type==d.Type&&Inside(r.Time,o)&&r.Tid==o.Tid).ToArray();
      if(Native(d.Modules))dupStack++;
      Need(targetCreates.Length<=1,"duplicate ambiguous auxiliary create");
      if(targetCreates.Length==1){auxCreate++;if(Native(targetCreates[0].Modules))auxCreateStack++;}
      Need(sourceCloses.Length==(o.CloseSource?1:0),"implicit source-close event geometry");
      if(o.CloseSource){
         Need(live.Remove(src),"implicit closure missing source");
         if(src==dst)Need(sourceCloses[0].Time<=d.Time,"same-slot generation ordering");
         implicitClose++;
      }
      Need(live.TryAdd(dst,(d.Object,d.Type)),"duplicate live target exists");
      string role(int p)=>p==o.Caller?"caller":p==o.Source?"source":p==o.Target?"target":"other";
      var key=$"same={o.Source==o.Target};sameSlot={src==dst};callerSource={o.Caller==o.Source};closeSource={o.CloseSource};dupStack={Native(d.Modules)};auxCreate={targetCreates.Length};auxPid={(targetCreates.Length==1?role(targetCreates[0].Pid):"none")};auxStack={(targetCreates.Length==1&&Native(targetCreates[0].Modules))};implicitClose={sourceCloses.Length};closePid={(sourceCloses.Length==1?role(sourceCloses[0].Pid):"none")}";
      patterns[key]=patterns.GetValueOrDefault(key)+1;dup++;
   }
   Console.WriteLine(JsonSerializer.Serialize(new{stage="duplicate_calibration",create,close,dup,implicitClose,dupStack,auxCreate,auxCreateStack,live=live.Count,patterns,lost=log.EventsLost}));
   Need(live.Count==0&&create==6&&close==9&&dup==6&&implicitClose==3,"complete generation calibration");
   return 0;
 }
 static int Main(string[] args)
 {
  try {
   if(args.Length==3&&args[0]=="duplicate") return DuplicateControl(args[1],args[2]);
   if(args.Length==3&&args[0]=="app") return App(args[1],args[2]);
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
