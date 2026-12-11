using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // A phrase is independent only across a real rest long enough to clear
    // held notes, timing windows, the rolling density budget and repeat limits.
    // Do not guess musical bars from an already prepared keyboard timeline.
    internal sealed class AdaptivePerformancePlan3187
    {
        internal const double CommitAheadMs = 4250;
        internal const int MaximumNotes = 250000, MaximumPhrases = 256;
        internal sealed class Phrase
        {
            internal readonly double Start, End;
            private readonly PerformanceAssignment3187[][] variants;
            internal Phrase(PerformanceNote3187[] notes, PerformanceProfile3187 profile, CancellationToken token)
            {
                Start = notes[0].Start; End = notes.Max(n => n.End);
                variants = new PerformanceAssignment3187[5][];
                for (int tier=0;tier<5;tier++)
                {
                    token.ThrowIfCancellationRequested();
                    var chart = PerformancePlanner3187.Plan(notes,profile,(PerformanceLevel3187)tier,token);
                    if (chart.Length != notes.Length || chart.Any(a => a.Owner == NoteOwner3187.Unavailable))
                        throw new ArgumentException("Недоступные ноты в адаптивной партии.");
                    ValidatePolyphony(chart);
                    variants[tier] = chart;
                }
            }
            internal PerformanceAssignment3187[] At(int tier) { return variants[tier]; }
            private static void ValidatePolyphony(PerformanceAssignment3187[] chart)
            {
                var edges=chart.Where(a=>a.Owner==NoteOwner3187.Program).SelectMany(a=>new[] {
                    Tuple.Create(a.Note.Start,1),Tuple.Create(a.Note.End,-1)
                }).OrderBy(e=>e.Item1).ThenBy(e=>e.Item2);
                int active=0;
                foreach(var e in edges) { active+=e.Item2; if(active>96) throw new ArgumentException("Адаптивная партия превышает полифонию локального пианино."); }
            }
        }
        internal readonly Phrase[] Phrases;
        internal readonly PerformanceAssignment3187[] InitialChart;
        private AdaptivePerformancePlan3187(Phrase[] phrases)
        {
            Phrases=phrases;
            InitialChart=phrases.SelectMany(p=>p.At(2)).ToArray();
        }
        internal static AdaptivePerformancePlan3187 Create(IEnumerable<PerformanceNote3187> source,PerformanceProfile3187 profile,
            CancellationToken token=default(CancellationToken))
        {
            if(source==null||profile==null)throw new ArgumentNullException("chart");
            var list=new List<PerformanceNote3187>();
            var ids=new HashSet<long>();
            foreach(var note in source)
            {
                if((list.Count&1023)==0)token.ThrowIfCancellationRequested();
                if(note==null||!ids.Add(note.Id)||!PerformanceNote3187.Finite(note.End)||note.End>4*60*60*1000.0)
                    throw new ArgumentException("Недопустимая идентичность или длительность партии.");
                list.Add(note);
                if(list.Count>MaximumNotes)throw new ArgumentException("Для этой большой композиции выберите фиксированный уровень.");
            }
            var notes=list.OrderBy(n=>n.Start).ThenBy(n=>n.Id).ToArray();
            if(notes.Length==0)throw new ArgumentException("Нет нот для совместной игры.");
            var phrases=new List<Phrase>();
            double rest=Math.Max(1200,profile.RepeatGapMs*2+24);
            int first=0;double end=notes[0].End;
            for(int i=1;i<notes.Length;i++)
            {
                if((i&1023)==0)token.ThrowIfCancellationRequested();
                if(phrases.Count<MaximumPhrases-1&&i-first>=8&&notes[i].Start-end>=rest)
                {
                    phrases.Add(new Phrase(notes.Skip(first).Take(i-first).ToArray(),profile,token));
                    first=i;end=notes[i].End;
                }
                else end=Math.Max(end,notes[i].End);
            }
            phrases.Add(new Phrase(notes.Skip(first).ToArray(),profile,token));
            return new AdaptivePerformancePlan3187(phrases.ToArray());
        }
    }

    // Only future, uncommitted phrases can change. Decisions are made from
    // already completed human attacks, not from program notes or a preview.
    internal sealed class AdaptivePerformanceState3187
    {
        private readonly AdaptivePerformancePlan3187 plan;
        private readonly double commitAheadMs;
        private readonly PerformanceAssignment3187[][] committed;
        private readonly int[] wrong;
        private int chosen,evaluated,strong,weak;
        internal int Tier {get;private set;}
        internal int Changes {get;private set;}
        internal int Committed {get{return chosen;}}
        internal int Total {get{return plan.Phrases.Length;}}
        internal AdaptivePerformanceState3187(AdaptivePerformancePlan3187 plan,double commitAheadMs=AdaptivePerformancePlan3187.CommitAheadMs)
        {
            if(plan==null)throw new ArgumentNullException("plan");
            if(!PerformanceNote3187.Finite(commitAheadMs)||commitAheadMs<AdaptivePerformancePlan3187.CommitAheadMs||commitAheadMs>8500)
                throw new ArgumentOutOfRangeException("commitAheadMs");
            this.plan=plan;this.commitAheadMs=commitAheadMs;
            committed=new PerformanceAssignment3187[plan.Phrases.Length][];
            wrong=new int[plan.Phrases.Length];Tier=2;
        }
        internal PerformanceAssignment3187[] TakeDue(double position)
        {
            if(chosen==Total||plan.Phrases[chosen].Start>position+commitAheadMs)return null;
            var chart=plan.Phrases[chosen].At(Tier);
            committed[chosen++]=chart;
            return chart;
        }
        internal void Wrong(double position)
        {
            for(int i=chosen-1;i>=evaluated;i--)
            {
                var p=plan.Phrases[i];
                if(position>=p.Start-380&&position<=p.End+380)
                {wrong[i]=Math.Min(10000,wrong[i]+1);return;}
            }
        }
        internal void Evaluate(double position,RhythmPerformance3187 rhythm)
        {
            while(evaluated<chosen&&position>plan.Phrases[evaluated].End+380)
            {
                int i=evaluated++;
                var user=committed[i].Where(a=>a.Owner==NoteOwner3187.User).Select(a=>a.Note)
                    .GroupBy(n=>Tuple.Create(n.Start,n.Pitch)).Select(g=>g.OrderBy(n=>n.Id).First()).ToArray();
                if(user.Length<4){strong=weak=0;continue;}
                int hits=0;double points=0;
                foreach(var n in user)
                {
                    HitGrade3187 grade;
                    if(!rhythm.TryGrade(n.Id,out grade))throw new InvalidOperationException("Incomplete adaptive phrase feedback");
                    if(grade==HitGrade3187.Perfect){points+=1;hits++;}
                    else if(grade==HitGrade3187.Great){points+=.75;hits++;}
                    else if(grade==HitGrade3187.Good){points+=.5;hits++;}
                }
                double accuracy=points/(user.Length+(double)wrong[i]), coverage=hits/(double)user.Length;
                if(accuracy>=.92&&coverage>=.95){strong++;weak=0;}
                else if(accuracy<=.65||coverage<.75){weak++;strong=0;}
                else strong=weak=0;
                if(chosen==Total)continue;
                int next=Tier;
                if(strong>=2)next=Math.Min(4,Tier+1);
                else if(weak>=2)next=Math.Max(0,Tier-1);
                if(strong>=2||weak>=2)strong=weak=0;
                if(next!=Tier){Tier=next;Changes++;}
            }
        }
    }
}
