using Microsoft.Diagnostics.Tracing;
using Microsoft.Diagnostics.Tracing.Etlx;
using Microsoft.Diagnostics.Tracing.Parsers.Kernel;
using System.Text.Json;
record Seen(int Pid,bool Open,int Handle,ulong Object,int Type,long Time,string[] Modules);
record Snap(int Index,int Count,int User,long Start,long End,Dictionary<int,int> Slots);
record Dup(long Time,int Source,int SourceHandle,int Target,int TargetHandle);
static class Program {
 static void Need(bool ok,string why){if(!ok)throw new InvalidDataException(why);}
 static string SafeModule(TraceCodeAddress address){
    var x=address.ModuleFilePath;if(string.IsNullOrEmpty(x))return "[unresolved]";
    return Path.GetFileName(x).ToLowerInvariant() switch {
      "ntdll.dll" or "kernelbase.dll" or "kernel32.dll" or "ntoskrnl.exe" or "ntkrnlmp.exe"
      or "pianino_studio.exe" or "uiautomationcore.dll" or "combase.dll" or "ole32.dll" or "oleaut32.dll"
      or "rpcrt4.dll" or "user32.dll" or "win32u.dll" or "win32kbase.sys" or "win32kfull.sys"
      or "ucrtbase.dll" or "vcruntime140.dll" or "python.exe" or "python312.dll" or "python313.dll"
      or "python314.dll" or "_ctypes.pyd" => Path.GetFileName(x).ToLowerInvariant(),
      _ => "[other-module]"};
 }
 static string[] Modules(TraceEvent e){
    var frames=new List<string>();
    for(var s=e.CallStack();s!=null;s=s.Caller){
       Need(frames.Count<512,"stack depth");
       frames.Add(s.CodeAddress==null?"[unresolved]":SafeModule(s.CodeAddress));
    }
    return frames.ToArray();
 }
 static bool Stack(Seen e)=>e.Modules.Length>0&&e.Modules.Any(m=>!m.StartsWith("["));
 static void Emit(object o)=>Console.WriteLine(JsonSerializer.Serialize(o));
 static int Main(string[] args){
  try {
   Need(args.Length==2,"expected private ETL and identity");
   using var doc=JsonDocument.Parse(File.ReadAllText(args[1]));
   var root=doc.RootElement;
   var pid=root.GetProperty("pid").GetInt32();
   var control=root.GetProperty("control");var cp=control.GetProperty("pid").GetInt32();
   Need(pid!=cp,"calibration and app PID alias");
   var types=root.GetProperty("cal").GetProperty("types").EnumerateObject().ToDictionary(x=>x.Value.GetInt32(),x=>x.Name);
   var snaps=root.GetProperty("snapshots").EnumerateArray().Select(x=>new Snap(
      x.GetProperty("index").GetInt32(),x.GetProperty("handles").GetInt32(),x.GetProperty("user").GetInt32(),
      x.GetProperty("start").GetInt64(),x.GetProperty("end").GetInt64(),
      x.GetProperty("slots").EnumerateObject().ToDictionary(y=>int.Parse(y.Name),y=>y.Value.GetInt32()))).ToArray();
   Need(snaps.Length==450&&snaps.Select((s,i)=>s.Index==i+1&&s.Start<=s.End).All(v=>v)
      &&snaps.Zip(snaps.Skip(1),(a,b)=>a.End<b.Start).All(v=>v),"invalid actual time brackets");
   using var log=new TraceLog(TraceLog.CreateFromEventTraceLogFile(args[0],args[0]+".etlx",new TraceLogOptions{ConversionLog=TextWriter.Null}));
   Need(log.EventsLost==0,"ETW lost events");
   using var source=log.Events.GetSource();
   var events=new List<Seen>();var dups=new List<Dup>();
   #pragma warning disable CS0618
   void Observe(ObjectHandleTraceData e,bool open){
      if(e.ProcessID==pid||e.ProcessID==cp)
         events.Add(new(e.ProcessID,open,e.Handle,e.Object,e.ObjectType,e.TimeStampQPC,Modules(e)));
   }
   source.Kernel.ObjectCreateHandle+=e=>Observe(e,true);
   source.Kernel.ObjectCloseHandle+=e=>Observe(e,false);
   source.Kernel.ObjectDuplicateHandle+=e=>{
      if(e.SourceProcessID==pid||e.TargetProcessID==pid||e.SourceProcessID==cp||e.TargetProcessID==cp)
         dups.Add(new(e.TimeStampQPC,e.SourceProcessID,e.SourceHandle,e.TargetProcessID,e.TargetHandle));
   };
   #pragma warning restore CS0618
   source.Process();
   Need(source.EventsLost==0,"ETW reader lost events");
   var grouped=events.GroupBy(e=>(e.Pid,e.Handle)).ToDictionary(g=>g.Key,g=>g.OrderBy(e=>e.Time).ToArray());
   Seen[] Slots(int p,int h)=>grouped.GetValueOrDefault((p,h))??Array.Empty<Seen>();
   bool Ambiguous(int p,int h,long start,long end)=>dups.Any(d=>d.Time>=start&&d.Time<=end&&
     ((d.Source==p&&d.SourceHandle==h)||(d.Target==p&&d.TargetHandle==h)));
   // Calibrate the same exact four object types using owned direct calls.
   var live=new Dictionary<int,Seen>();var calibration=new SortedDictionary<string,int>();
   var ops=control.GetProperty("operations").EnumerateArray().ToArray();Need(ops.Length==12,"calibration shape");
   int calibrated=0;
   foreach(var op in ops){
      var open=op.GetProperty("create").GetBoolean();var h=op.GetProperty("handle").GetInt32();
      var ty=op.GetProperty("type").GetInt32();var begin=op.GetProperty("start").GetInt64();var end=op.GetProperty("end").GetInt64();
      var hits=Slots(cp,h).Where(e=>e.Open==open&&e.Type==ty&&e.Time>=begin&&e.Time<=end).ToArray();
      if(hits.Length!=1||hits[0].Object==0||!Stack(hits[0])||Ambiguous(cp,h,begin,end)){
         Emit(new{stage="calibration",calibrated,found=hits.Length,type=types.GetValueOrDefault(ty),open,passed=false});
         return 1;
      }
      var hit=hits[0];
      if(open)Need(live.TryAdd(h,hit),"duplicate owned calibration slot");
      else Need(live.Remove(h,out var previous)&&previous.Object==hit.Object&&previous.Type==hit.Type,"calibration generation mismatch");
      calibration[types[ty]]=calibration.GetValueOrDefault(types[ty])+1;
      calibrated++;
   }
   Need(live.Count==0&&calibrated==12&&calibration["Event"]==6&&calibration["IoCompletion"]==2&&calibration["Thread"]==2&&calibration["Timer"]==2,"calibrated cohort incomplete");
   Emit(new{stage="calibration",calibrated,types=calibration,lost=log.EventsLost,passed=true});
   var priorGroups=new List<HashSet<(int Handle,ulong Object,int Type)>>();
   int groups=0,fullGroups=0,paired=0;
   foreach(var row in root.GetProperty("candidates").EnumerateArray()){
     int n=row.GetProperty("before").GetInt32(),j=row.GetProperty("after").GetInt32(),sign=row.GetProperty("sign").GetInt32();
     Need(n>=1&&j==n+1&&j<=snaps.Length&&(sign==1||sign==-1),"invalid candidate");
     var a=snaps[n-1];var b=snaps[j-1];
     Need(b.Count-a.Count==6*sign&&b.User-a.User==sign,"candidate count");
     var added=b.Slots.Keys.Except(a.Slots.Keys).ToArray();var removed=a.Slots.Keys.Except(b.Slots.Keys).ToArray();
     var selected=sign==1?added:removed;
     var opposite=sign==1?removed:added;
     var selectedTypes=selected.GroupBy(h=>types.GetValueOrDefault((sign==1?b:a).Slots[h],"unclassified")).ToDictionary(g=>g.Key,g=>g.Count());
     var selectedExpected=selected.Length==6&&opposite.Length==0&&selectedTypes.Count==4&&
        selectedTypes.GetValueOrDefault("Event")==3&&selectedTypes.GetValueOrDefault("IoCompletion")==1&&
        selectedTypes.GetValueOrDefault("Thread")==1&&selectedTypes.GetValueOrDefault("Timer")==1;
     groups++;
     var reasons=new SortedDictionary<string,int>();var signatures=new SortedDictionary<string,int>();
     void Refuse(string why){reasons[why]=reasons.GetValueOrDefault(why)+1;}
     var objects=new HashSet<(int,ulong,int)>();
     if(a.Count!=a.Slots.Count||b.Count!=b.Slots.Count)Refuse("independent_count_snapshot_race");
     else if(!selectedExpected)Refuse("slot_churn_or_type_cohort_not_exact");
     else foreach(int h in selected){
       var ty=(sign==1?b:a).Slots[h];var all=Slots(pid,h);
       if(all.Any(e=>(e.Time>=a.Start&&e.Time<=a.End)||(e.Time>=b.Start&&e.Time<=b.End))){Refuse("snapshot_race");continue;}
       var changes=all.Where(e=>e.Time>a.End&&e.Time<b.Start).ToArray();
       if(changes.Length!=1||changes[0].Open!=(sign==1)||changes[0].Type!=ty||changes[0].Object==0){Refuse("direct_generation_event_missing_or_ambiguous");continue;}
       var change=changes[0];
       Seen? origin=sign==1?change:all.LastOrDefault(e=>e.Time<a.Start);
       if(origin==null||!origin.Open||origin.Object!=change.Object||origin.Type!=change.Type){Refuse("origin_or_close_pointer_mismatch");continue;}
       if(sign==-1&&all.Count(e=>e.Time>=origin.Time&&e.Time<=change.Time)!=2){Refuse("intervening_generation");continue;}
       if(Ambiguous(pid,h,Math.Min(origin.Time,a.Start),b.End)){Refuse("duplicate_path_ambiguous");continue;}
       if(!Stack(origin)||!Stack(change)){Refuse("module_stack_missing");continue;}
       objects.Add((h,origin.Object,ty));
       string label=types[ty]+": open="+string.Join(">",origin.Modules)+(sign==-1?"; close="+string.Join(">",change.Modules):"");
       signatures[label]=signatures.GetValueOrDefault(label)+1;
     }
     bool full=selectedExpected&&reasons.Count==0&&objects.Count==6;
     bool same=false;
     if(full){
       fullGroups++;
       if(sign==1)priorGroups.Add(objects);
       else {same=priorGroups.Any(g=>g.SetEquals(objects));if(same)paired++;}
     }
     Emit(new{stage="cohort_transition",before=n,after=j,sign,slotAdds=added.Length,slotRemovals=removed.Length,
       matched=objects.Count,full,same_generation_prior_open=same,reasons,signatures});
   }
   Emit(new{stage="six_cohort_aggregate",groups,fullGroups,pairedCohorts=paired,completeProvenance=paired>0,
      directCreates=events.Count(e=>e.Pid==pid&&e.Open),directCloses=events.Count(e=>e.Pid==pid&&!e.Open),
      duplicatePathEvents=dups.Count,lost=log.EventsLost,production_acceptance=false,diagnostic_only=true});
   return 0;
  }catch(Exception e){
   Emit(new{stage="private_diagnostic_incomplete",error=e is InvalidDataException?e.Message:e.GetType().Name,production_acceptance=false});return 1;
  }
 }
}
