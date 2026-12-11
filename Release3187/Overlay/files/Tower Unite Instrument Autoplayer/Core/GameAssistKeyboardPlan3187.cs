using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class GameAssistKeyEdge3187
    {
        internal readonly double TimeMs;
        internal readonly int Key;
        internal readonly bool Down, Modifier;
        internal readonly long NoteId;
        internal GameAssistKeyEdge3187(double time,int key,bool down,bool modifier,long id)
        {TimeMs=time;Key=key;Down=down;Modifier=modifier;NoteId=id;}
        internal int Order {get{return !Modifier&&!Down?0:Modifier&&!Down?1:Modifier?2:3;}}
    }

    // Static, conservative keyboard feasibility gate. This is intentionally
    // NOT a SendInput implementation or a claim that the target accepts input.
    // The local chart remains untouched. Unsafe charts receive a report and no
    // output schedule, even when they are perfectly playable by the audio mixer.
    internal sealed class GameAssistKeyboardPlan3187
    {
        internal const int MaximumNotes=250000;
        internal const int ShiftKey=0xA0; // Left Shift; only the automatic owner's planned edges.
        internal const double AutoGuardMs=12,ShiftLeadMs=8,ShiftTailMs=8,MinimumAutoHoldMs=15;
        internal const double UserTimingWindowMs=130,UserReleaseReserveMs=20;
        internal readonly int UserNotes,ProgramNotes,Unsupported,ShortHolds,KeyConflicts,ShiftConflicts;
        internal readonly bool TooLarge;
        internal readonly GameAssistKeyEdge3187[] Edges;
        // A separated phrase may legitimately belong wholly to either party.
        // The entire session, unlike a phrase, still requires both parties.
        internal bool Compatible
        {get{return !TooLarge&&UserNotes+ProgramNotes>0&&Unsupported==0&&ShortHolds==0&&KeyConflicts==0&&ShiftConflicts==0&&(ProgramNotes==0||Edges.Length>0);}}
        internal bool Ready
        {get{return Compatible&&UserNotes>0&&ProgramNotes>0;}}
        private GameAssistKeyboardPlan3187(int users,int programs,int unsupported,int shortHolds,int keys,int shifts,bool tooLarge,GameAssistKeyEdge3187[] edges)
        {
            UserNotes=users;ProgramNotes=programs;Unsupported=unsupported;ShortHolds=shortHolds;
            KeyConflicts=keys;ShiftConflicts=shifts;TooLarge=tooLarge;Edges=edges;
        }

        private sealed class Reservation
        {
            internal PerformanceAssignment3187 Assignment;
            internal double Begin,End;
            internal int Side; // 0=automatic, 1=physical user
        }
        private static bool MappedKey(int key)
        {return key>=0x30&&key<=0x39||key>=0x41&&key<=0x5A;}

        internal static GameAssistKeyboardPlan3187 Build(PerformanceAssignment3187[] chart,double offset,CancellationToken token=default(CancellationToken),bool allowSingleOwner=false)
        {
            if(chart==null||!PerformanceNote3187.Finite(offset)||Math.Abs(offset)>250)throw new ArgumentException("Invalid keyboard chart");
            token.ThrowIfCancellationRequested();
            var empty=new GameAssistKeyEdge3187[0];
            if(chart.Length>MaximumNotes)return new GameAssistKeyboardPlan3187(0,0,0,0,0,0,true,empty);
            var ids=new HashSet<long>();var reservations=new List<Reservation>(chart.Length);
            int users=0,programs=0,unsupported=0,shortHolds=0,keyConflicts=0,shiftConflicts=0;
            for(int i=0;i<chart.Length;i++)
            {
                if((i&1023)==0)token.ThrowIfCancellationRequested();
                var a=chart[i];
                if(a==null||a.Note==null||!ids.Add(a.Note.Id)||
                    a.Owner!=NoteOwner3187.User&&a.Owner!=NoteOwner3187.Program)
                {unsupported++;continue;}
                var n=a.Note;bool user=a.Owner==NoteOwner3187.User;
                if(user)users++;else programs++;
                if(!MappedKey(n.Key)||n.Modifier<0||n.Modifier>1||n.KeyPosition<0||
                    !PerformanceNote3187.Finite(n.End)||n.End>4*60*60*1000.0||
                    !user&&!n.AutoSupported)
                {unsupported++;continue;}
                if(!user&&n.Duration<MinimumAutoHoldMs)shortHolds++;
                // The user can attack within the entire scoring window and
                // release later than the nominal note. Do not assign its
                // key to the automatic side during that conservative reserve.
                // A synthetic Shift must never be shared with a physical
                // user (even when both sides ask for the same black note).
                double begin=user?Math.Min(n.Start,n.Start+offset-UserTimingWindowMs)-UserReleaseReserveMs:n.Start-AutoGuardMs;
                double end=user?Math.Max(n.End,n.End+offset+UserTimingWindowMs)+UserReleaseReserveMs:n.End+AutoGuardMs;
                reservations.Add(new Reservation{Assignment=a,Side=user?1:0,Begin=begin,End=end});
            }

            // Sweep by reserved start. Store maximum end for each physical
            // key and modifier/owner, not every pair of overlapping notes.
            // Count conflicting reservations, not potentially quadratic pair
            // counts. User/user constraints already belong to the allocator.
            var keyEnd=new double[128,2];var modEnd=new double[2,2];
            for(int k=0;k<128;k++)for(int s=0;s<2;s++)keyEnd[k,s]=double.NegativeInfinity;
            for(int m=0;m<2;m++)for(int s=0;s<2;s++)modEnd[m,s]=double.NegativeInfinity;
            int visited=0;
            foreach(var r in reservations.OrderBy(x=>x.Begin).ThenBy(x=>x.Assignment.Note.Id))
            {
                if((visited++&1023)==0)token.ThrowIfCancellationRequested();
                var n=r.Assignment.Note;int side=r.Side,mod=n.Modifier;
                bool key=side==0?keyEnd[n.Key,0]>r.Begin||keyEnd[n.Key,1]>r.Begin:keyEnd[n.Key,0]>r.Begin;
                bool shift;
                if(side==0)
                    shift=modEnd[1-mod,0]>r.Begin||modEnd[1,1]>r.Begin||mod==1&&modEnd[0,1]>r.Begin;
                else
                    shift=modEnd[1,0]>r.Begin||mod==1&&modEnd[0,0]>r.Begin;
                if(key)keyConflicts++;
                if(shift)shiftConflicts++;
                keyEnd[n.Key,side]=Math.Max(keyEnd[n.Key,side],r.End);
                modEnd[mod,side]=Math.Max(modEnd[mod,side],r.End);
            }
            if((!allowSingleOwner&&(users==0||programs==0))||users+programs==0||unsupported>0||shortHolds>0||keyConflicts>0||shiftConflicts>0)
                return new GameAssistKeyboardPlan3187(users,programs,unsupported,shortHolds,keyConflicts,shiftConflicts,false,empty);

            // One release for every automatic attack. Merge only the
            // synthetic Shift intervals, never note identities or durations.
            var automatic=reservations.Where(r=>r.Side==0).Select(r=>r.Assignment.Note)
                .OrderBy(n=>n.Start).ThenBy(n=>n.Id).ToArray();
            var edges=new List<GameAssistKeyEdge3187>(automatic.Length*3);
            double shiftBegin=0,shiftEnd=0;bool shifted=false;
            Action flush=()=>
            {
                if(!shifted)return;
                edges.Add(new GameAssistKeyEdge3187(shiftBegin,ShiftKey,true,true,0));
                edges.Add(new GameAssistKeyEdge3187(shiftEnd,ShiftKey,false,true,0));
                shifted=false;
            };
            for(int i=0;i<automatic.Length;i++)
            {
                if((i&1023)==0)token.ThrowIfCancellationRequested();
                var n=automatic[i];
                edges.Add(new GameAssistKeyEdge3187(n.Start,n.Key,true,false,n.Id));
                edges.Add(new GameAssistKeyEdge3187(n.End,n.Key,false,false,n.Id));
                if(n.Modifier!=1)continue;
                double begin=n.Start-ShiftLeadMs,end=n.End+ShiftTailMs;
                if(shifted&&begin>shiftEnd)flush();
                if(!shifted){shifted=true;shiftBegin=begin;shiftEnd=end;}
                else shiftEnd=Math.Max(shiftEnd,end);
            }
            flush();
            token.ThrowIfCancellationRequested();
            return new GameAssistKeyboardPlan3187(users,programs,0,0,0,0,false,
                edges.OrderBy(e=>e.TimeMs).ThenBy(e=>e.Order).ThenBy(e=>e.Key).ThenBy(e=>e.NoteId).ToArray());
        }
    }

    // Validate all possible assignments before arming an adaptive session.
    // The local plan remains authoritative for note identities and times.
    internal sealed class GameAssistAdaptivePlan3187
    {
        internal const int MaximumNotes=100000;
        internal readonly AdaptivePerformancePlan3187 Source;
        internal readonly double Offset;
        internal readonly int CheckedVariants,FailedPhrase,FailedTier,MinimumUserNotes,MinimumProgramNotes;
        internal readonly string Reason;
        internal readonly GameAssistKeyboardPlan3187 Failure;
        private readonly GameAssistKeyboardPlan3187[][] variants;
        internal bool Ready {get{return variants!=null;}}
        private GameAssistAdaptivePlan3187(AdaptivePerformancePlan3187 source,double offset,int checkedVariants,
            int failedPhrase,int failedTier,int minUser,int minProgram,string reason,GameAssistKeyboardPlan3187 failure,
            GameAssistKeyboardPlan3187[][] variants)
        {
            Source=source;Offset=offset;CheckedVariants=checkedVariants;FailedPhrase=failedPhrase;FailedTier=failedTier;
            MinimumUserNotes=minUser;MinimumProgramNotes=minProgram;Reason=reason;Failure=failure;this.variants=variants;
        }
        internal GameAssistKeyboardPlan3187 At(int phrase,int tier)
        {
            if(!Ready||phrase<0||phrase>=variants.Length||tier<0||tier>4)
                throw new InvalidOperationException("Adaptive game phrase has not passed preflight");
            return variants[phrase][tier];
        }
        internal static GameAssistAdaptivePlan3187 Build(AdaptivePerformancePlan3187 source,double offset,
            CancellationToken token=default(CancellationToken))
        {
            if(source==null||!PerformanceNote3187.Finite(offset)||Math.Abs(offset)>250)
                throw new ArgumentException("Invalid adaptive game plan");
            token.ThrowIfCancellationRequested();
            if(source.InitialChart.Length>MaximumNotes)
                return new GameAssistAdaptivePlan3187(source,offset,0,-1,-1,0,0,
                    "Для адаптивной игры партия слишком велика; выберите фиксированный уровень.",null,null);
            int checkedVariants=0,minUser=0,minProgram=0;
            var variants=new GameAssistKeyboardPlan3187[source.Phrases.Length][];
            for(int i=0;i<source.Phrases.Length;i++)
            {
                token.ThrowIfCancellationRequested();
                if(i>0&&source.Phrases[i].Start-source.Phrases[i-1].End<1200)
                    return new GameAssistAdaptivePlan3187(source,offset,checkedVariants,i,-1,0,0,
                        "Недостаточная пауза между фразами.",null,null);
                variants[i]=new GameAssistKeyboardPlan3187[5];
                for(int tier=0;tier<5;tier++)
                {
                    var chart=source.Phrases[i].At(tier);
                    var plan=GameAssistKeyboardPlan3187.Build(chart,offset,token,true);
                    checkedVariants++;
                    if(!plan.Compatible)
                        return new GameAssistAdaptivePlan3187(source,offset,checkedVariants,i,tier,0,0,
                            "Один из вариантов фразы несовместим с клавиатурным вводом.",plan,null);
                    variants[i][tier]=plan;
                }
                minUser+=variants[i].Min(p=>p.UserNotes);
                minProgram+=variants[i].Min(p=>p.ProgramNotes);
            }
            token.ThrowIfCancellationRequested();
            if(minUser==0||minProgram==0)
                return new GameAssistAdaptivePlan3187(source,offset,checkedVariants,-1,-1,minUser,minProgram,
                    "Не при всех вариантах сохраняются обе партии. Выберите фиксированный уровень.",null,null);
            return new GameAssistAdaptivePlan3187(source,offset,checkedVariants,-1,-1,minUser,minProgram,"",null,variants);
        }
    }
}
