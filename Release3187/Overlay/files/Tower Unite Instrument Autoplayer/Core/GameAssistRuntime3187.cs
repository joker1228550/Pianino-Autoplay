using System;
using System.Collections.Generic;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // One captured target identity; a reused HWND with another process is
    // never considered the same recipient. A real Windows adapter must
    // revalidate target, physical state and hook availability immediately
    // before EACH transition. This seam is not itself a Win32 input sender.
    internal sealed class GameAssistTargetState3187
    {
        internal readonly long Window;
        internal readonly uint Process;
        internal readonly bool Valid,Foreground,PhysicalStateKnown;
        internal readonly int[] PhysicalKeys;
        internal GameAssistTargetState3187(long window,uint process,bool valid,bool foreground,
            bool physicalStateKnown,IEnumerable<int> physicalKeys)
        {
            Window=window;Process=process;Valid=valid;Foreground=foreground;
            PhysicalStateKnown=physicalStateKnown&&physicalKeys!=null;
            PhysicalKeys=(physicalKeys??Enumerable.Empty<int>()).Distinct().ToArray();
        }
    }
    internal enum GameAssistSendResult3187 { Sent,Rejected,Unknown }
    internal interface IGameAssistOutput3187
    {
        GameAssistTargetState3187 Read();
        // Sent is acknowledgement from the input sender, not proof of game
        // receipt. Unknown includes an exception/ambiguous partial send.
        GameAssistSendResult3187 Send(long window,uint process,int key,bool down);
    }
    internal sealed class GameAssistRuntimeSnapshot3187
    {
        internal readonly double Position,Duration;
        internal readonly bool Paused,Stopped,Completed;
        internal readonly string Reason;
        internal readonly int[] OwnedKeys;
        internal readonly PerformanceSnapshot3187 Points;
        internal readonly bool Adaptive;
        internal readonly int NextTier,CommittedPhrases,TotalPhrases,DifficultyChanges,UserNotes,ProgramNotes;
        internal bool CleanupPending {get{return OwnedKeys.Length!=0&&(Paused||Stopped||Completed);}}
        internal GameAssistRuntimeSnapshot3187(double position,double duration,bool paused,bool stopped,bool completed,
            string reason,int[] owned,PerformanceSnapshot3187 points,bool adaptive=false,int nextTier=2,
            int committedPhrases=0,int totalPhrases=0,int difficultyChanges=0,int userNotes=0,int programNotes=0)
        {
            Position=position;Duration=duration;Paused=paused;Stopped=stopped;Completed=completed;Reason=reason;OwnedKeys=owned;Points=points;
            Adaptive=adaptive;NextTier=nextTier;CommittedPhrases=committedPhrases;TotalPhrases=totalPhrases;
            DifficultyChanges=difficultyChanges;UserNotes=userNotes;ProgramNotes=programNotes;
        }
    }

    // Worker-owned fixed or prevalidated adaptive transport. UI and native hook must post
    // commands to one worker; never call an input sender from the hook
    // callback. The lock protects snapshots; callers must not synchronously
    // wait for a hook callback from inside the output adapter.
    internal sealed class GameAssistRuntime3187
    {
        internal const double MaximumClockGapMs=100,MaximumDownLatenessMs=25;
        private readonly object sync=new object();
        private readonly IGameAssistOutput3187 output;
        private readonly Func<double> clock;
        private readonly long window;
        private readonly uint process;
        private readonly List<GameAssistKeyEdge3187> edges=new List<GameAssistKeyEdge3187>();
        private readonly Dictionary<long,NoteOwner3187> owners=new Dictionary<long,NoteOwner3187>();
        private readonly GameAssistAdaptivePlan3187 adaptivePlan;
        private readonly AdaptivePerformanceState3187 adaptive;
        private readonly RhythmPerformance3187 rhythm;
        private int userCount,programCount;
        private readonly HashSet<int> owned=new HashSet<int>();
        private readonly HashSet<int> planned=new HashSet<int>();
        private readonly HashSet<int> physicalDown=new HashSet<int>();
        private readonly double duration,offset;
        private double position,lastWall;
        private int cursor;
        private bool paused,stopped,completed;
        private string reason="";

        internal GameAssistRuntime3187(PerformanceAssignment3187[] chart,double offset,IGameAssistOutput3187 output,
            long window,uint process,Func<double> clock,double leadInMs=3000,
            GameAssistAdaptivePlan3187 adaptivePlan=null,double commitAheadMs=AdaptivePerformancePlan3187.CommitAheadMs)
        {
            if(output==null||clock==null||window==0||process==0||
                !PerformanceNote3187.Finite(leadInMs)||leadInMs<0||leadInMs>5000)
                throw new ArgumentException("Invalid captured game target");
            if(chart==null||chart.Length==0)throw new ArgumentException("Empty game chart");
            this.output=output;this.clock=clock;this.window=window;this.process=process;this.offset=offset;
            this.adaptivePlan=adaptivePlan;position=-leadInMs;
            if(adaptivePlan!=null)
            {
                if(!adaptivePlan.Ready||!ReferenceEquals(chart,adaptivePlan.Source.InitialChart)||adaptivePlan.Offset!=offset)
                    throw new ArgumentException("Adaptive game preflight differs from the accepted chart");
                adaptive=new AdaptivePerformanceState3187(adaptivePlan.Source,commitAheadMs);
                rhythm=new RhythmPerformance3187(new PerformanceAssignment3187[0],offset);
                duration=chart.Max(a=>a.Note.End)+GameAssistKeyboardPlan3187.ShiftTailMs+Math.Max(400,130+offset+50);
                CommitAhead();
            }
            else
            {
                var plan=GameAssistKeyboardPlan3187.Build(chart,offset);
                if(!plan.Ready)throw new ArgumentException("Game keyboard preflight rejected the chart");
                rhythm=new RhythmPerformance3187(chart,offset);
                edges.AddRange(plan.Edges);userCount=plan.UserNotes;programCount=plan.ProgramNotes;
                duration=Math.Max(chart.Max(a=>a.Note.End),edges.Last().TimeMs)+Math.Max(400,130+offset+50);
            }
            lastWall=clock();
            if(!PerformanceNote3187.Finite(lastWall))throw new ArgumentException("Invalid clock");
            var state=Read();
            if(!Focused(state)||state.PhysicalKeys.Any(Reserved))
                throw new InvalidOperationException("Release piano keys and modifiers in the selected window before starting");
        }
        private void CommitAhead()
        {
            if(adaptive==null)return;
            while(adaptive.Committed<adaptive.Total)
            {
                int phrase=adaptive.Committed,tier=adaptive.Tier;
                var chart=adaptive.TakeDue(position);
                if(chart==null)return;
                var prepared=adaptivePlan.At(phrase,tier);
                if(!prepared.Compatible||chart.Any(a=>owners.ContainsKey(a.Note.Id))||
                    prepared.Edges.Length>0&&(prepared.Edges[0].TimeMs<=position&&phrase>0||
                    edges.Count>0&&prepared.Edges[0].TimeMs<edges[edges.Count-1].TimeMs))
                    throw new InvalidOperationException("Adaptive game phrase overlaps committed input");
                rhythm.AppendSeparatedPhrase(chart);
                edges.AddRange(prepared.Edges);
                foreach(var a in chart)owners.Add(a.Note.Id,a.Owner);
                userCount+=prepared.UserNotes;programCount+=prepared.ProgramNotes;
            }
        }
        private GameAssistTargetState3187 Read()
        {try{return output.Read();}catch(Exception){return null;}}
        private bool Exact(GameAssistTargetState3187 s)
        {return s!=null&&s.Valid&&s.Window==window&&s.Process==process;}
        private bool Focused(GameAssistTargetState3187 s)
        {return Exact(s)&&s.Foreground&&s.PhysicalStateKnown;}
        private static bool Piano(int k)
        {return k>=0x30&&k<=0x39||k>=0x41&&k<=0x5A;}
        private static bool Shift(int k)
        {return k==0x10||k==0xA0||k==0xA1;}
        private static bool OtherModifier(int k)
        {return k==0x11||k==0x12||k>=0xA2&&k<=0xA5||k==0x5B||k==0x5C;}
        private static bool Reserved(int k)
        {return Piano(k)||Shift(k)||OtherModifier(k);}
        private static bool Held(GameAssistTargetState3187 s,int k)
        {return Shift(k)?s.PhysicalKeys.Any(Shift):s.PhysicalKeys.Contains(k);}
        private bool Collision(GameAssistTargetState3187 s)
        {
            if(owned.Count==0)return false;
            return owned.Any(k=>Held(s,k))||s.PhysicalKeys.Any(Shift)||s.PhysicalKeys.Any(OtherModifier)||
                owned.Contains(GameAssistKeyboardPlan3187.ShiftKey)&&s.PhysicalKeys.Any(Piano);
        }
        private bool AllowedDown(GameAssistTargetState3187 s,int key)
        {
            if(!Focused(s)||Held(s,key)||s.PhysicalKeys.Any(Shift)||s.PhysicalKeys.Any(OtherModifier)||Collision(s))return false;
            return !(Shift(key)||owned.Contains(GameAssistKeyboardPlan3187.ShiftKey))||!s.PhysicalKeys.Any(Piano);
        }
        private GameAssistSendResult3187 Send(int key,bool down)
        {
            var state=Read();
            if(!Focused(state)||Held(state,key)||down&&!AllowedDown(state,key))
                return GameAssistSendResult3187.Rejected;
            try{return output.Send(window,process,key,down);}
            catch(Exception){return GameAssistSendResult3187.Unknown;}
        }
        private bool Down(int key)
        {
            if(owned.Contains(key))return false;
            var result=Send(key,true);
            // An uncertain key-down may actually have reached Windows. Retain
            // the potential ownership until an exact, safe cleanup succeeds.
            if(result!=GameAssistSendResult3187.Rejected)owned.Add(key);
            return result==GameAssistSendResult3187.Sent;
        }
        private bool Up(int key)
        {
            if(!owned.Contains(key))return false;
            var result=Send(key,false);
            if(result==GameAssistSendResult3187.Sent){owned.Remove(key);return true;}
            return false;
        }
        private void Cleanup()
        {
            // Release only keys acquired (or possibly acquired) by this
            // session, notes first and its Shift last. Never send a release
            // to a foreign HWND/process or while the physical key is held.
            foreach(int key in owned.OrderBy(k=>Shift(k)?1:0).ThenBy(k=>k).ToArray())
                Up(key);
        }
        private void PauseLocked(string why)
        {
            if(stopped||completed)return;
            paused=true;reason=why;rhythm.SetPaused(true);Cleanup();
        }
        private void StopLocked(string why)
        {
            if(completed)return;
            stopped=true;paused=false;reason=why;rhythm.SetPaused(true);
            planned.Clear();Cleanup();
        }
        internal void Tick()
        {lock(sync)AdvanceLocked();}
        private void AdvanceLocked()
        {
            if(stopped||completed){if(owned.Count>0)Cleanup();return;}
            var state=Read();
            if(!Exact(state)||!state.PhysicalStateKnown)
            {StopLocked("Target identity or physical keyboard observation lost");return;}
            if(!state.Foreground){if(!paused)PauseLocked("Target is not foreground");return;}
            if(paused){if(owned.Count>0)Cleanup();return;}
            if(Collision(state)){StopLocked("Physical and automatic keyboard ownership collided");return;}
            double now=clock(),delta=now-lastWall;
            if(!PerformanceNote3187.Finite(now)||!PerformanceNote3187.Finite(delta)||delta<0||delta>MaximumClockGapMs)
            {PauseLocked("Clock stalled; no overdue attack replay");return;}
            double next=Math.Min(duration,position+delta);
            int limit=cursor;
            var newDown=new HashSet<int>();
            while(limit<edges.Count&&edges[limit].TimeMs<=next)
            {
                var e=edges[limit++];
                // Reject a down/up pair in one tick rather than compress a
                // real note into an instantaneous tap after a worker stall.
                if(limit-cursor>128||e.Down&&next-e.TimeMs>MaximumDownLatenessMs||
                    !e.Down&&newDown.Contains(e.Key))
                {PauseLocked("Automatic timing boundary missed");return;}
                if(e.Down)newDown.Add(e.Key);
            }
            while(cursor<limit)
            {
                var e=edges[cursor];
                bool sent=e.Down?Down(e.Key):Up(e.Key);
                if(!sent){StopLocked("Automatic transition rejected or uncertain");return;}
                if(e.Down)planned.Add(e.Key);else planned.Remove(e.Key);
                cursor++;
            }
            lastWall=now;position=next;rhythm.Advance(position);
            if(adaptive!=null)
            {
                try{adaptive.Evaluate(position,rhythm);CommitAhead();}
                catch(InvalidOperationException){StopLocked("Adaptive game phrase could not be committed safely");return;}
            }
            if(position>=duration)
            {
                if(owned.Count!=0||planned.Count!=0||cursor!=edges.Count||adaptive!=null&&adaptive.Committed!=adaptive.Total)
                {StopLocked("Incomplete automatic cleanup");return;}
                rhythm.Finish();completed=true;
            }
        }
        internal void Pause()
        {lock(sync)PauseLocked("Paused by user");}
        internal bool Resume()
        {
            lock(sync)
            {
                if(!paused||stopped||completed)return false;
                var state=Read();
                if(!Focused(state)||state.PhysicalKeys.Any(Reserved))return false;
                Cleanup();
                if(owned.Count!=0)return false;
                double now=clock();
                if(!PerformanceNote3187.Finite(now))return false;
                // Re-establish only still-planned synthetic sustains after
                // explicit consent. No replay of earlier completed attacks.
                foreach(int key in planned.OrderBy(k=>Shift(k)?0:1).ThenBy(k=>k))
                    if(!Down(key)){StopLocked("Resume transition rejected or uncertain");return false;}
                // A physical release in a different window may not have
                // reached this owner. Resume verified empty physical state.
                physicalDown.Clear();
                lastWall=now;paused=false;reason="";rhythm.SetPaused(false);return true;
            }
        }
        // Supply only actual physical edge events from the existing observer.
        // This method is for the serialized worker, not the native hook thread.
        internal HitGrade3187 Observe(int key,int pitch,bool down,bool injected=false,bool repeat=false,bool eligible=true,bool capturedPhysicalEdge=false)
        {
            lock(sync)
            {
                if(injected||repeat)return HitGrade3187.Ignored;
                if(!down){physicalDown.Remove(key);AdvanceLocked();return HitGrade3187.Ignored;}
                if(!physicalDown.Add(key))return HitGrade3187.Ignored;
                AdvanceLocked();
                if(stopped||paused||completed||!eligible||!Piano(key)||pitch<0||pitch>127||position<-130+offset)
                    return HitGrade3187.Ignored;
                var state=Read();
                // The worker may see a very short, already released physical tap.
                // Accept it only from the same captured hook/target route.
                if(!Focused(state)||!capturedPhysicalEdge&&!Held(state,key))return HitGrade3187.Ignored;
                if(Collision(state)){StopLocked("Physical and automatic keyboard ownership collided");return HitGrade3187.Ignored;}
                var grade=rhythm.Attack(pitch,position,false,false);
                if(grade==HitGrade3187.Wrong&&adaptive!=null)adaptive.Wrong(position);
                return grade;
            }
        }
        internal Dictionary<int,NoteOwner3187> Owners(IEnumerable<int> ids)
        {
            lock(sync)
            {
                var result=new Dictionary<int,NoteOwner3187>();
                foreach(int id in ids){NoteOwner3187 owner;if(owners.TryGetValue(id,out owner))result[id]=owner;}
                return result;
            }
        }
        internal Dictionary<int,HitGrade3187> Grades(IEnumerable<int> ids)
        {
            lock(sync)
            {
                var grades=new Dictionary<int,HitGrade3187>();
                foreach(int id in ids){HitGrade3187 grade;if(rhythm.TryGrade(id,out grade))grades[id]=grade;}
                return grades;
            }
        }
        internal void Stop()
        {lock(sync)StopLocked("Stopped by user");}
        internal GameAssistRuntimeSnapshot3187 Capture()
        {
            lock(sync)return new GameAssistRuntimeSnapshot3187(position,duration,paused,stopped,completed,reason,
                owned.OrderBy(k=>k).ToArray(),rhythm.Snapshot(),adaptive!=null,adaptive==null?2:adaptive.Tier,
                adaptive==null?0:adaptive.Committed,adaptive==null?0:adaptive.Total,adaptive==null?0:adaptive.Changes,userCount,programCount);
        }
    }
}
