using System;
using System.Collections.Generic;
using System.Linq;
using System.IO;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class Performance3187Tests
{
    private static int checks;
    private static void Check(bool good, string name) { if (!good) throw new InvalidOperationException(name); checks++; Console.WriteLine("PASS " + name); }
    private static PerformanceNote3187 N(long id, double time, int key, int mod = 0, double duration = 20, double weight = 1, bool supported = true)
    { return new PerformanceNote3187(id, 48 + key % 36, key, mod, key, time, duration, weight, supported); }
    private static PerformanceAssignment3187 User(PerformanceNote3187 n) { return new PerformanceAssignment3187(n, NoteOwner3187.User); }
    private sealed class TestGameOutput3187:IGameAssistOutput3187
    {
        internal long Window=123;
        internal uint Process=321;
        internal bool Valid=true,Foreground=true,Known=true;
        internal readonly HashSet<int> Physical=new HashSet<int>();
        internal readonly HashSet<int> Active=new HashSet<int>();
        internal readonly List<Tuple<int,bool>> Sent=new List<Tuple<int,bool>>();
        internal GameAssistSendResult3187 Next=GameAssistSendResult3187.Sent;
        public GameAssistTargetState3187 Read()
        {return new GameAssistTargetState3187(Window,Process,Valid,Foreground,Known,Physical);}
        public GameAssistSendResult3187 Send(long window,uint process,int key,bool down)
        {
            if(window!=Window||process!=Process||!Valid||!Foreground||!Known||Physical.Contains(key))
                throw new InvalidOperationException("Unsafe target or human release reached output seam");
            var result=Next;Next=GameAssistSendResult3187.Sent;
            if(result!=GameAssistSendResult3187.Rejected)
            {
                Sent.Add(Tuple.Create(key,down));
                if(down)Active.Add(key);else Active.Remove(key);
            }
            return result;
        }
    }
    private static int Main()
    {
        var profile = new PerformanceProfile3187(8, 3, 90, 20, 0);
        var melody = Enumerable.Range(0, 80).Select(i => N(i, i * 120, i % 8 + 1, weight: 5)).ToArray();
        var slow=PerformanceTrainingTempo3187.Scale(melody,50,CancellationToken.None);
        Check(ReferenceEquals(melody,PerformanceTrainingTempo3187.Scale(melody,100,CancellationToken.None)),
            "100 percent uses original cached projection");
        Check(!ReferenceEquals(melody,slow)&&slow.Length==melody.Length&&slow.Zip(melody,(scaledNote,baseNote)=>
            scaledNote.Id==baseNote.Id&&scaledNote.Pitch==baseNote.Pitch&&scaledNote.Key==baseNote.Key&&
            scaledNote.Modifier==baseNote.Modifier&&scaledNote.KeyPosition==baseNote.KeyPosition&&
            scaledNote.AutoSupported==baseNote.AutoSupported&&scaledNote.MelodyWeight==baseNote.MelodyWeight&&
            scaledNote.Start==2*baseNote.Start&&scaledNote.Duration==2*baseNote.Duration).All(x=>x),
            "50 percent scales note positions and holds without changing mapping or identity");
        Check(melody[1].Start==120&&melody[1].Duration==20,"practice does not mutate base chart");
        Check(PerformancePlanner3187.Analyze(slow).PeakPerSecond<PerformancePlanner3187.Analyze(melody).PeakPerSecond,
            "practice analysis uses actual reduced density");
        var practice85=PerformanceTrainingTempo3187.Scale(melody,85,CancellationToken.None);
        Check(Math.Abs(practice85[1].Start-12000.0/85)<.00001,"85 percent preserves fractional timing");
        var practice70=PerformanceTrainingTempo3187.Scale(melody,70,CancellationToken.None);
        Check(Math.Abs(practice70[1].Duration-2000.0/70)<.00001,"70 percent scales sustain");
        bool practiceRejected=false;try{PerformanceTrainingTempo3187.Scale(melody,0,CancellationToken.None);}catch(ArgumentOutOfRangeException){practiceRejected=true;}
        Check(practiceRejected,"invalid tempo rejected");
        using(var practiceCancel=new CancellationTokenSource())
        {
            practiceCancel.Cancel();practiceRejected=false;
            try{PerformanceTrainingTempo3187.Scale(melody,50,practiceCancel.Token);}catch(OperationCanceledException){practiceRejected=true;}
            Check(practiceRejected,"practice projection respects cancellation");
        }
        var easy = PerformancePlanner3187.Plan(melody, profile, PerformanceLevel3187.Beginner);
        var expert = PerformancePlanner3187.Plan(melody, profile, PerformanceLevel3187.Expert);
        Check(easy.Length == melody.Length && easy.Select(x => x.Note.Id).Distinct().Count() == melody.Length, "preserve all note identities");
        Check(expert.Count(x => x.Owner == NoteOwner3187.User) > easy.Count(x => x.Owner == NoteOwner3187.User), "difficulty adapts capacity");
        Check(expert.Select(x => x.Owner).SequenceEqual(PerformancePlanner3187.Plan(melody, profile, PerformanceLevel3187.Expert).Select(x => x.Owner)), "deterministic partition");
        Check(expert.Where(x => x.Owner == NoteOwner3187.User).All(x => expert.Count(y => y.Owner == NoteOwner3187.User && y.Note.Start > x.Note.Start - 1000 && y.Note.Start <= x.Note.Start) <= 8), "one-second density bound");
        var chord = new[] { N(1, 0, 1, 0, 100), N(2, 0, 1, 1, 100), N(3, 20, 2, 0, 20), N(4, 500, 3), N(5, 900, 0, supported:false) };
        var plan = PerformancePlanner3187.Plan(chord, profile, PerformanceLevel3187.Expert);
        Check(plan.Take(3).All(x => x.Owner != NoteOwner3187.User), "same-key and overlapping shared modifier conflicts delegated");
        Check(plan.Last().Owner == NoteOwner3187.Unavailable, "unsupported note never hidden");
        var blocked = new PerformanceProfile3187(8, 3, 90, 20, 0, new[]{ PerformanceProfile3187.Pair(1, 2) });
        var simultaneous = PerformancePlanner3187.Plan(new[]{ N(1,0,1),N(2,0,2) },blocked,PerformanceLevel3187.Expert);
        Check(simultaneous.Count(x=>x.Owner==NoteOwner3187.User)==1,"blocked physical pair excluded");
        var profileOne = new PerformanceProfile3187(8, 1, 120, 20, 0);
        var repeats = PerformancePlanner3187.Plan(new[]{N(1,0,1),N(2,70,1),N(3,300,1)},profileOne,PerformanceLevel3187.Expert);
        Check(repeats[0].Owner==NoteOwner3187.User && repeats[1].Owner!=NoteOwner3187.User && repeats[2].Owner==NoteOwner3187.User,"repeat gap");
        var complexity=PerformancePlanner3187.Analyze(chord);
        Check(complexity.NoteCount==5 && complexity.PeakChord>=2 && complexity.Unavailable==1,"difficulty metrics");
        bool bad=false;try{PerformancePlanner3187.Plan(new[]{N(1,0,1),N(1,1,2)},profile,PerformanceLevel3187.Easy);}catch(ArgumentException){bad=true;}
        Check(bad,"duplicate ID rejected");
        var cancel=new CancellationTokenSource();cancel.Cancel();bad=false;try{PerformancePlanner3187.Analyze(melody,cancel.Token);}catch(OperationCanceledException){bad=true;}Check(bad,"cancel analysis");
        var step = new StepPerformance3187();
        for(int i=0;i<50;i++) { step.Attack(60,i*200); step.Attack(60,i*200); }
        var snap=step.Snapshot();
        Check(snap.Combo==50&&snap.BestCombo==50&&snap.Multiplier==4&&snap.Hits==50&&!snap.TimingRated,"step unison dedup and combo tiers");
        step.Attack(61,null);Check(step.Snapshot().Combo==0&&step.Snapshot().Wrong==1,"wrong resets step combo");
        var pulseTest=new PerformancePulse3187();
        var pointsTest=new PerformancePoints3187(true);
        Check(pulseTest.Update(pointsTest.Snapshot(),0,false).PaintKey==0,"animation starts from quiet actual score");
        pointsTest.Apply(HitGrade3187.Perfect);
        var pulseHit=pulseTest.Update(pointsTest.Snapshot(),10,false);
        Check(pulseHit.Gain==1&&pulseHit.Combo==1&&pulseHit.Milestone==0,"actual hit drives score and combo pulse");
        var pulseDecay=pulseTest.Update(pointsTest.Snapshot(),150,false);
        Check(pulseDecay.Gain>0&&pulseDecay.Gain<1&&pulseDecay.Combo<1,"unchanged score decays without restarting pulse");
        Check(pulseTest.Update(pointsTest.Snapshot(),700,false).PaintKey==0,"animation settles without persistent work");
        for(int i=1;i<10;i++)pointsTest.Apply(HitGrade3187.Perfect);
        Check(pulseTest.Update(pointsTest.Snapshot(),710,false).Milestone==1,"real multiplier milestone triggers accent");
        pointsTest.Apply(HitGrade3187.Wrong);
        Check(pulseTest.Update(pointsTest.Snapshot(),720,false).Break==1,"combo loss animates without adding score");
        pointsTest.Apply(HitGrade3187.Perfect);
        Check(pulseTest.Update(pointsTest.Snapshot(),730,true).PaintKey==0&&pulseTest.Update(pointsTest.Snapshot(),740,false).PaintKey==0,
            "reduced motion or pause clears pulses without replay on resume");
        Check(pulseTest.Update(new PerformancePoints3187(true).Snapshot(),750,false).PaintKey==0,"new session resets animation");
        var manualSummary=StepPerformance3187.Summary(step.Snapshot());
        Check(manualSummary.Contains("Верных: 50")&&manualSummary.Contains("Ошибок: 1")&&
            manualSummary.Contains("Серия: 50")&&manualSummary.Contains("Очки: "+step.Snapshot().Score),
            "manual summary uses actual completed attacks, errors and best streak");
        Check(!manualSummary.Contains("%")&&!manualSummary.Contains("Perfect")&&!manualSummary.Contains("Miss"),
            "step summary never labels note acceptance as measured rhythm accuracy");
        Check(StepPerformance3187.Summary(null)==""&&StepPerformance3187.Summary(new PerformancePoints3187(true).Snapshot())=="",
            "step summary rejects missing and rhythm-rated snapshots");
        var a=N(1,1000,1);var b=N(2,1500,2);var auto=N(3,1800,3);var missed=N(4,2200,4);
        var rhythm=new RhythmPerformance3187(new[]{User(a),User(b),new PerformanceAssignment3187(auto,NoteOwner3187.Program),User(missed)},20);
        Check(rhythm.Attack(a.Pitch,1020,true,false)==HitGrade3187.Ignored,"injected attack ignored");
        Check(rhythm.Attack(a.Pitch,1020,false,false)==HitGrade3187.Perfect,"calibrated rhythm timing");
        Check(rhythm.Attack(a.Pitch,1021,false,true)==HitGrade3187.Ignored,"repeat ignored");
        rhythm.SetPaused(true);rhythm.Advance(99999);Check(rhythm.Snapshot().Miss==0,"pause does not advance expiry");
        rhythm.SetPaused(false);Check(rhythm.Attack(b.Pitch,1580,false,false)==HitGrade3187.Great,"great timing grade");
        rhythm.Advance(2400);snap=rhythm.Finish();Check(snap.Hits==2&&snap.Miss==1&&snap.Combo==0&&snap.TimingRated,"program notes excluded and missed user note counted");
        double offset,spread;Check(PerformanceCalibration3187.TryTimingOffset(Enumerable.Repeat(28.0,12),out offset,out spread)&&offset==28&&spread==0,"calibration median");
        Check(!PerformanceCalibration3187.TryTimingOffset(new[]{1.0,2.0},out offset,out spread),"insufficient calibration not accepted");
        Check(!PerformanceCalibration3187.TryTimingOffset(Enumerable.Repeat(300.0,20),out offset,out spread),"unsafe timing correction rejected");
        var dense=Enumerable.Range(0,20000).Select(i=>N(i,i/50*30,i%50+1,i%2,40)).ToArray();
        Check(PerformancePlanner3187.Plan(dense,profile,PerformanceLevel3187.Medium).Length==dense.Length,"large dense chart retains every note");
        // Deterministic simulated physical edges for calibration; hardware
        // and actual foreground-dialog input remain separate native acceptance.
        var groups = new List<TrainingGroup3187>(); long noteId = 1000;
        for (int i=0;i<16;i++)
        {
            double at=1000+i*500;
            groups.Add(new TrainingGroup3187(at,180,2,0,new[]{new PerformanceNote3187(++noteId,60,65,0,10,at,30,1)}));
        }
        for (int i=0;i<8;i++)
        {
            double at=10000+i*250;
            groups.Add(new TrainingGroup3187(at,115,4,1,new[]{new PerformanceNote3187(++noteId,62,68,0,12,at,30,1)}));
        }
        for(int i=0;i<2;i++)
        {
            double at=13000+i*800;
            groups.Add(new TrainingGroup3187(at,150,0,4,new[]{
                new PerformanceNote3187(++noteId,60,65,0,10,at,30,1),new PerformanceNote3187(++noteId,64,70,0,14,at,30,1)}));
        }
        var training=new CalibrationRun3187(groups);
        foreach(var group in groups)
        {
            double at=group.Time+28;
            foreach(var n in group.Notes) {training.Observe(n.Key,n.Pitch,true,at); at+=5;}
            foreach(var n in group.Notes) {training.Observe(n.Key,n.Pitch,false,at); at+=5;}
        }
        PerformanceSkillRecord3187 measured;
        Check(training.TryComplete(training.EndMs+1,"test-layout",new DateTime(2026,12,11,0,0,0,DateTimeKind.Utc),out measured),
            "calibration produces profile only after complete exercise");
        Check(measured.NotesPerSecond==4 && measured.ChordKeys==2 && measured.TimingOffsetMs==28 && measured.Correct==groups.Count,
            "measured density timing and repeated exact chord");
        var mp=measured.Build("test-layout");
        var verifiedChord=PerformancePlanner3187.Plan(new[]{
            new PerformanceNote3187(1,60,65,0,10,0,40,1), new PerformanceNote3187(2,64,70,0,14,0,40,1)},mp,PerformanceLevel3187.Expert);
        Check(verifiedChord.Count(x=>x.Owner==NoteOwner3187.User)==2,"observed chord permitted");
        var unknownChord=PerformancePlanner3187.Plan(new[]{
            new PerformanceNote3187(1,60,65,0,10,0,40,1), new PerformanceNote3187(2,65,71,0,14,0,40,1)},mp,PerformanceLevel3187.Expert);
        Check(unknownChord.Count(x=>x.Owner==NoteOwner3187.User)==1,"unknown chord remains automatic");
        bad=false;try{measured.Build("different-layout");}catch(ArgumentException){bad=true;}Check(bad,"profile bound to layout");
        var aborted=new CalibrationRun3187(groups);aborted.Abort();
        Check(!aborted.TryComplete(aborted.EndMs+1,"test-layout",DateTime.UtcNow,out measured),"aborted profile never saved");
        var insufficient=new CalibrationRun3187(groups);
        Check(!insufficient.TryComplete(insufficient.EndMs+1,"test-layout",DateTime.UtcNow,out measured),"empty physical test cannot certify skill");
        var repeatChart = new RhythmPerformance3187(new[]{User(N(1,1000,1)),User(N(2,1050,1))},0);
        repeatChart.Advance(1030);
        Check(repeatChart.Snapshot().Miss==1,"narrow repetition deadline expires chronologically");
        // One clock and local audio sink: no injected Windows keys, no auto score.
        double wall=0;
        var sounding=new Dictionary<int,int>();int starts=0,stops=0,silences=0;
        Action<int,int> on=(key,pitch)=>{sounding.Add(key,pitch);starts++;};
        Action<int> off=key=>{sounding.Remove(key);stops++;};
        Action silence=()=>{sounding.Clear();silences++;};
        var own=new PerformanceNote3187(501,60,65,0,10,100,100,1);
        var accompaniment=new PerformanceNote3187(502,64,70,0,14,100,400,1);
        var next=new PerformanceNote3187(503,62,68,0,12,700,30,1);
        var assist=new AssistLocalTransport3187(new[]{User(own),new PerformanceAssignment3187(accompaniment,NoteOwner3187.Program),User(next)},0,()=>wall,on,off,silence,0);
        wall=100;assist.Tick(true);
        Check(sounding.Count==1&&sounding.Keys.Single()<0&&assist.Capture().Points.Score==0,"automatic voice alone never earns points");
        Check(assist.Observe(65,60,true,true,true)==HitGrade3187.Perfect&&sounding.Count==2,"human and automatic voices share clock but not ownership");
        int attacks=starts;
        assist.Observe(65,60,true,true,true);assist.Observe(68,62,true,true,true,true);
        Check(starts==attacks&&assist.Capture().Points.Hits==1,"repeat and injected inputs cannot retrigger or score");
        wall=120;assist.Observe(65,60,false,true,true);
        Check(sounding.Count==1&&sounding.Keys.Single()<0,"human release cannot stop automatic voice");
        assist.Tick(false);double frozen=assist.Capture().Position;
        Check(assist.Capture().Paused&&sounding.Count==0&&silences==1,"focus loss silences both parties");
        wall=800;assist.Tick(true);
        Check(assist.Capture().Position==frozen&&assist.Capture().Paused,"focus return does not resume or charge misses");
        Check(!assist.Resume(false)&&assist.Resume(true)&&sounding.Keys.Single()<0,"explicit focused resume restores only active automatic sustain");
        for(int i=0;i<4;i++){wall+=95;assist.Tick(true);}
        Check(sounding.Count==0&&stops>=2,"automatic note off at preserved song position");
        wall+=250;assist.Tick(true);
        Check(assist.Capture().Paused&&assist.Capture().Position==500,"worker stall pauses without a catch-up burst");
        Check(assist.Resume(true),"resume after stall");
        wall+=100;assist.Tick(true);wall+=100;assist.Tick(true);
        Check(assist.Observe(68,62,true,true,true)==HitGrade3187.Perfect,"second expected note uses preserved clock");
        Check(assist.Grades(new[]{501,502,503}).Count==2,"only physical user grades are exposed");
        assist.Stop();
        Check(sounding.Count==0&&assist.Capture().Stopped&&!assist.Capture().Completed&&assist.Capture().Points.Miss==0,"stop leaves incomplete result without synthetic misses");
        var finish=new AssistLocalTransport3187(new[]{User(own),new PerformanceAssignment3187(accompaniment,NoteOwner3187.Program)},0,()=>wall,on,off,silence,0);
        for(int i=0;i<11;i++){wall+=90;finish.Tick(true);}
        Check(finish.Capture().Completed&&finish.Capture().Points.Miss==1&&sounding.Count==0,"natural completion counts only remaining user misses");
        // Durable fixed-chart results, independent record and recent history,
        // exact mapping/tempo/level identity and no incomplete-session ranking.
        string historyRoot=Path.Combine(Path.GetTempPath(),"pianino3187-history-"+Guid.NewGuid().ToString("N"));
        try
        {
            var pair=new[]{User(own),new PerformanceAssignment3187(accompaniment,NoteOwner3187.Program)};
            var chartIdentity=PerformanceChartIdentity3187.Create(pair,2,0);
            Check(chartIdentity.Hash==PerformanceChartIdentity3187.Create(pair.Reverse().ToArray(),2,0).Hash,"chart identity stable under input enumeration");
            Check(chartIdentity.Hash!=PerformanceChartIdentity3187.Create(pair,3,0).Hash,"difficulty separates records");
            Check(chartIdentity.Hash!=PerformanceChartIdentity3187.Create(pair,2,20).Hash,"calibration separates records");
            var slowPair=new[]{User(new PerformanceNote3187(501,60,65,0,10,120,100,1)),pair[1]};
            Check(chartIdentity.Hash!=PerformanceChartIdentity3187.Create(slowPair,2,0).Hash,"actual timing separates records");
            var store=new PerformanceHistoryStore3187(historyRoot);
            var zero=PerformanceHistoryEntry3187.FromCompleted(chartIdentity,"Тестовая мелодия",finish.Capture(),DateTime.UtcNow);
            Check(zero.Rank()=="D"&&store.Append(zero),"completed local chart saved with rank");
            var betterSession=new AssistLocalTransport3187(pair,0,()=>wall,on,off,silence,0);
            wall+=100;betterSession.Tick(true);
            Check(betterSession.Observe(65,60,true,true,true)==HitGrade3187.Perfect,"history fixture actual user hit");
            wall+=20;betterSession.Observe(65,60,false,true,true);
            for(int i=0;i<10;i++){wall+=90;betterSession.Tick(true);}
            var best=PerformanceHistoryEntry3187.FromCompleted(chartIdentity,"Тестовая мелодия",betterSession.Capture(),DateTime.UtcNow);
            Check(best.Rank()=="S"&&store.Append(best),"higher result becomes record");
            var restart=new PerformanceHistoryStore3187(historyRoot).Load();
            Check(restart.Recent.Length==2&&restart.Records.Length==1&&restart.Records[0].Id==best.Id,"history and record survive restart");
            Check(!store.Append(best)&&store.Load().Recent.Length==2,"duplicate session never recorded twice");
            var another=PerformanceHistoryEntry3187.FromCompleted(PerformanceChartIdentity3187.Create(pair,3,0),"Тестовая мелодия",betterSession.Capture(),DateTime.UtcNow);
            Check(store.Append(another)&&store.Load().Records.Length==2,"same title with different level gets separate record");
            bad=false;try{PerformanceHistoryEntry3187.FromCompleted(chartIdentity,"Незавершённый",assist.Capture(),DateTime.UtcNow);}catch(ArgumentException){bad=true;}
            Check(bad,"stopped session cannot enter history");
            File.WriteAllText(store.FilePath,"{broken");
            var recovered=store.Load();
            Check(recovered.Recovered&&recovered.Recent.Length==2&&recovered.Records.Single().Id==best.Id,"corrupt primary recovers verified backup");
            Check(store.Append(another)&&store.Load().Records.Length==2,"save after recovery retains valid record");
            File.WriteAllText(store.FilePath,"{broken");
            File.WriteAllText(store.FilePath+".bak","{broken too");
            bad=false;try{store.Append(zero);}catch(IOException){bad=true;}
            Check(bad&&File.ReadAllText(store.FilePath)=="{broken","unrecoverable history is never silently replaced");
        }
        finally{if(Directory.Exists(historyRoot))Directory.Delete(historyRoot,true);}
        // Adaptive phrases must be real rests and may only be committed once,
        // outside the already displayed four-second note horizon.
        var phraseNotes=new List<PerformanceNote3187>();long phraseId=10000;
        for(int phrase=0;phrase<5;phrase++)
            for(int i=0;i<25;i++)
                phraseNotes.Add(new PerformanceNote3187(++phraseId,60+i%6,65+i%6,0,i%6,
                    phrase*10000+i*120,35,1));
        var adaptivePlan=AdaptivePerformancePlan3187.Create(phraseNotes,profile);
        Check(adaptivePlan.Phrases.Length==5&&adaptivePlan.InitialChart.Length==phraseNotes.Count,"adaptive phrases split only at real rests");
        var continuous=AdaptivePerformancePlan3187.Create(phraseNotes.Take(25),profile);
        Check(continuous.Phrases.Length==1,"continuous score remains one immutable phrase");
        double aw=0;
        var adaptiveRun=new AssistLocalTransport3187(adaptivePlan.InitialChart,0,()=>aw,on,off,silence,0,adaptivePlan);
        Check(adaptiveRun.Capture().Adaptive&&adaptiveRun.Capture().CommittedPhrases==1,"first phrase committed at start");
        var firstIds=phraseNotes.Take(25).Select(n=>(int)n.Id).ToArray();
        var originalOwnership=adaptiveRun.Owners(firstIds);
        var secondIds=phraseNotes.Skip(25).Take(25).Select(n=>(int)n.Id).ToArray();
        var thirdIds=phraseNotes.Skip(50).Take(25).Select(n=>(int)n.Id).ToArray();
        Check(adaptiveRun.Owners(secondIds).Count==0,"future phrase not assigned prematurely");
        while(aw<5760){aw+=20;adaptiveRun.Tick(true);}
        Check(adaptiveRun.Capture().CommittedPhrases==2&&adaptiveRun.Capture().NextTier==2,"second phrase committed beyond display horizon without premature difficulty change");
        var secondOwnership=adaptiveRun.Owners(secondIds);
        while(aw<14000){aw+=20;adaptiveRun.Tick(true);}
        Check(adaptiveRun.Capture().NextTier==1&&adaptiveRun.Capture().DifficultyChanges==1,"two poor completed phrases reduce difficulty");
        Check(adaptiveRun.Owners(thirdIds).Count==0,"difficulty change does not alter uncommitted owners until horizon");
        while(aw<15760){aw+=20;adaptiveRun.Tick(true);}
        var thirdOwnership=adaptiveRun.Owners(thirdIds);
        Check(thirdOwnership.Count==25&&thirdOwnership.Count(p=>p.Value==NoteOwner3187.User)<secondOwnership.Count(p=>p.Value==NoteOwner3187.User),
            "next unseen phrase receives easier assignment");
        Check(originalOwnership.All(p=>adaptiveRun.Owners(new[]{p.Key})[p.Key]==p.Value)&&
            secondOwnership.All(p=>adaptiveRun.Owners(new[]{p.Key})[p.Key]==p.Value),"already displayed and completed note ownership never changes");
        double beforePause=adaptiveRun.Capture().Position;
        adaptiveRun.Tick(false);aw+=2000;adaptiveRun.Tick(true);
        Check(adaptiveRun.Capture().Position==beforePause&&adaptiveRun.Capture().CommittedPhrases==3,"pause freezes adaptive timeline and commitments");
        adaptiveRun.Resume(true);
        for(int i=0;i<2200&&!adaptiveRun.Capture().Completed;i++){aw+=20;adaptiveRun.Tick(true);}
        var adaptiveFinal=adaptiveRun.Capture();
        Check(adaptiveFinal.Completed&&adaptiveFinal.CommittedPhrases==5&&adaptiveFinal.UserNotes+adaptiveFinal.ProgramNotes==phraseNotes.Count&&
            adaptiveFinal.Points.Hits==0&&adaptiveFinal.Points.Miss==adaptiveFinal.UserNotes,"adaptive natural finish retains every note and scores only committed user attacks");
        var policy=new AdaptivePerformanceState3187(adaptivePlan);
        var p0=policy.TakeDue(0);var p1=policy.TakeDue(6000);
        var graded=new RhythmPerformance3187(p0.Concat(p1),0);
        foreach(var n in p0.Concat(p1).Where(x=>x.Owner==NoteOwner3187.User).Select(x=>x.Note).OrderBy(n=>n.Start).ThenBy(n=>n.Id))
            Check(graded.Attack(n.Pitch,n.Start,false,false)==HitGrade3187.Perfect,"adaptive perfect phrase attack");
        graded.Advance(14000);policy.Evaluate(14000,graded);
        Check(policy.Tier==3&&policy.Changes==1,"two high-quality phrases increase next difficulty");
        var harder=policy.TakeDue(15760);
        Check(harder.Count(x=>x.Owner==NoteOwner3187.User)>p1.Count(x=>x.Owner==NoteOwner3187.User),"future harder phrase respects measured profile");
        bad=false;try{PerformanceHistoryEntry3187.FromCompleted(PerformanceChartIdentity3187.Create(adaptivePlan.InitialChart,2,0),"Adaptive",adaptiveFinal,DateTime.UtcNow);}catch(ArgumentException){bad=true;}
        Check(bad,"adaptive result never enters fixed-chart record history");
        // Static keyboard preflight for the GAME destination. No Windows
        // input is sent by this gate; never silently drop impossible notes.
        Func<long,double,int,int,double,NoteOwner3187,PerformanceAssignment3187> keyboard=(id,at,key,modifier,length,owner)=>
            new PerformanceAssignment3187(new PerformanceNote3187(id,60+key%12,key,modifier,key==0?-1:Math.Max(-1,key-48),at,length,1),owner);
        var userKey=keyboard(20001,1000,65,0,100,NoteOwner3187.User);
        var autoKey=keyboard(20002,1000,66,0,150,NoteOwner3187.Program);
        var blackOne=keyboard(20003,2000,67,1,100,NoteOwner3187.Program);
        var blackTwo=keyboard(20004,2040,68,1,160,NoteOwner3187.Program);
        var legal=new[]{userKey,autoKey,blackOne,blackTwo};
        var gamePlan=GameAssistKeyboardPlan3187.Build(legal,0);
        Check(gamePlan.Ready&&gamePlan.Edges.Length==8&&gamePlan.UserNotes==1&&gamePlan.ProgramNotes==3,
            "game plan keeps distinct simultaneous natural keys and merges only automatic Shift");
        Check(gamePlan.Edges.Count(e=>!e.Modifier&&e.Down)==3&&gamePlan.Edges.Count(e=>!e.Modifier&&!e.Down)==3&&
            gamePlan.Edges.All(e=>e.Modifier||e.NoteId!=userKey.Note.Id),"no physical-user key is emitted in automatic schedule");
        var shiftDown=gamePlan.Edges.Single(e=>e.Modifier&&e.Down);
        var shiftUp=gamePlan.Edges.Single(e=>e.Modifier&&!e.Down);
        Check(shiftDown.TimeMs==1992&&shiftUp.TimeMs==2208,"automatic Shift leads and follows overlapping black attacks");
        var inverse=GameAssistKeyboardPlan3187.Build(legal.Reverse().ToArray(),0);
        Func<GameAssistKeyEdge3187,string> edgeText=e=>e.TimeMs+":"+e.Key+":"+e.Down+":"+e.Modifier+":"+e.NoteId;
        Check(inverse.Edges.Select(edgeText).SequenceEqual(gamePlan.Edges.Select(edgeText)),"game schedule is deterministic");
        var same=GameAssistKeyboardPlan3187.Build(new[]{userKey,keyboard(20005,1250,65,0,100,NoteOwner3187.Program)},0);
        Check(!same.Ready&&same.KeyConflicts>0&&same.Edges.Length==0,"human timing and release reserve blocks same physical key even after nominal hold");
        var different=GameAssistKeyboardPlan3187.Build(new[]{userKey,keyboard(20006,1000,67,1,80,NoteOwner3187.Program)},0);
        Check(!different.Ready&&different.ShiftConflicts>0&&different.Edges.Length==0,"automatic Shift cannot alter concurrent human natural note");
        var humanBlack=keyboard(20007,1000,65,1,100,NoteOwner3187.User);
        var sharedShift=GameAssistKeyboardPlan3187.Build(new[]{humanBlack,keyboard(20008,1000,67,1,80,NoteOwner3187.Program)},0);
        Check(!sharedShift.Ready&&sharedShift.ShiftConflicts>0,"physical and synthetic Shift ownership never shared");
        var autoMixed=GameAssistKeyboardPlan3187.Build(new[]{userKey,autoKey,keyboard(20009,1050,67,1,100,NoteOwner3187.Program)},0);
        Check(!autoMixed.Ready&&autoMixed.ShiftConflicts>0,"mixed automatic modifiers are not silently serialized out of rhythm");
        var repeatAuto=GameAssistKeyboardPlan3187.Build(new[]{userKey,autoKey,keyboard(20010,1155,66,0,100,NoteOwner3187.Program)},0);
        Check(!repeatAuto.Ready&&repeatAuto.KeyConflicts>0,"automatic repeat requires release reserve");
        var shortAuto=GameAssistKeyboardPlan3187.Build(new[]{userKey,keyboard(20011,1000,66,0,2,NoteOwner3187.Program)},0);
        Check(!shortAuto.Ready&&shortAuto.ShortHolds==1,"unrealistically short automatic hold rejected");
        var unmapped=GameAssistKeyboardPlan3187.Build(new[]{userKey,keyboard(20012,1000,0,0,100,NoteOwner3187.Program)},0);
        Check(!unmapped.Ready&&unmapped.Unsupported==1&&unmapped.Edges.Length==0,"unmapped notes cannot generate output");
        Check(!GameAssistKeyboardPlan3187.Build(new[]{userKey,userKey,autoKey},0).Ready,"duplicate source identities rejected");
        Check(!GameAssistKeyboardPlan3187.Build(new[]{userKey},0).Ready,"game assist requires both musical parties");
        Check(GameAssistKeyboardPlan3187.Build(new PerformanceAssignment3187[GameAssistKeyboardPlan3187.MaximumNotes+1],0).TooLarge,
            "game preflight stays bounded on very large charts");
        bad=false;using(var cancelled=new CancellationTokenSource()){cancelled.Cancel();try{GameAssistKeyboardPlan3187.Build(legal,0,cancelled.Token);}catch(OperationCanceledException){bad=true;}}
        Check(bad,"game compatibility analysis honors cancellation");
        // Exercise the fixed keyboard transport through a strict output seam.
        // No real Windows keys or game receipt are claimed by this test.
        var fixedGame=new[]{userKey,autoKey};
        var outputGame=new TestGameOutput3187();double gameClock=0;
        var gameRuntime=new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);
        Action<int> tickGame=ms=>{gameClock+=ms;gameRuntime.Tick();};
        for(int i=0;i<10;i++)tickGame(100);
        Check(outputGame.Active.SetEquals(new[]{66})&&gameRuntime.Capture().Points.Score==0,
            "game worker sends only automatic due note, never auto score");
        outputGame.Physical.Add(65);
        Check(gameRuntime.Observe(65,userKey.Note.Pitch,true,true)==HitGrade3187.Ignored,"game runtime ignores injected edge");
        Check(gameRuntime.Observe(65,userKey.Note.Pitch,true)==HitGrade3187.Perfect,"game physical attack shares automatic timeline");
        Check(gameRuntime.Observe(65,userKey.Note.Pitch,true,false,true)==HitGrade3187.Ignored&&gameRuntime.Capture().Points.Hits==1,
            "game repeat cannot add another hit");
        outputGame.Physical.Remove(65);gameRuntime.Observe(65,userKey.Note.Pitch,false);
        tickGame(25);double gameFrozen=gameRuntime.Capture().Position;
        int sentCount=outputGame.Sent.Count;outputGame.Foreground=false;tickGame(25);
        Check(gameRuntime.Capture().Paused&&gameRuntime.Capture().CleanupPending&&outputGame.Sent.Count==sentCount,
            "focus loss freezes clock and does not send releases to another app");
        outputGame.Foreground=true;tickGame(500);
        Check(gameRuntime.Capture().Paused&&gameRuntime.Capture().Position==gameFrozen&&outputGame.Active.Count==0&&
            outputGame.Sent.Last().Equals(Tuple.Create(66,false)),"same target return performs only owned cleanup, no auto resume");
        Check(gameRuntime.Resume()&&outputGame.Active.SetEquals(new[]{66}),"explicit resume restores only active automatic sustain");
        tickGame(100);tickGame(25);
        Check(outputGame.Active.Count==0&&!gameRuntime.Capture().Paused,"automatic release follows preserved timeline");
        for(int i=0;i<5;i++)tickGame(100);
        Check(gameRuntime.Capture().Completed&&gameRuntime.Capture().Points.Hits==1&&gameRuntime.Capture().Points.Miss==0&&
            outputGame.Sent.All(e=>e.Item1!=65),"natural finish never injects or releases human key");
        outputGame=new TestGameOutput3187();gameClock=0;
        gameRuntime=new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);
        for(int i=0;i<10;i++)tickGame(100);
        outputGame.Physical.Add(66);sentCount=outputGame.Sent.Count;tickGame(1);
        Check(gameRuntime.Capture().Stopped&&gameRuntime.Capture().CleanupPending&&outputGame.Sent.Count==sentCount,
            "physical collision stops and does not release a physically held auto key");
        outputGame.Physical.Remove(66);tickGame(1);
        Check(!gameRuntime.Capture().CleanupPending&&outputGame.Active.Count==0&&!gameRuntime.Resume(),
            "collision cleanup after human release is terminal, no resumed attacks");
        outputGame=new TestGameOutput3187();gameClock=0;
        gameRuntime=new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);
        for(int i=0;i<9;i++)tickGame(100);
        outputGame.Next=GameAssistSendResult3187.Unknown;tickGame(100);
        Check(gameRuntime.Capture().Stopped&&!gameRuntime.Capture().Completed&&outputGame.Active.Count==0&&
            outputGame.Sent.SequenceEqual(new[]{Tuple.Create(66,true),Tuple.Create(66,false)}),"ambiguous key-down is tracked and safely cleaned without a retry attack");
        outputGame=new TestGameOutput3187();gameClock=0;
        gameRuntime=new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);
        for(int i=0;i<10;i++)tickGame(100);
        sentCount=outputGame.Sent.Count;outputGame.Process=999;tickGame(1);
        Check(gameRuntime.Capture().Stopped&&gameRuntime.Capture().CleanupPending&&outputGame.Sent.Count==sentCount,
            "reused HWND with changed process never receives cleanup or further attacks");
        outputGame.Process=321;tickGame(1);
        Check(!gameRuntime.Capture().CleanupPending&&outputGame.Active.Count==0,"terminal cleanup only for original target");
        outputGame=new TestGameOutput3187();gameClock=0;
        gameRuntime=new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);
        for(int i=0;i<9;i++)tickGame(100);
        tickGame(200);
        Check(gameRuntime.Capture().Paused&&outputGame.Sent.Count==0&&gameRuntime.Capture().Position==900,
            "game clock stall never bursts overdue attacks");
        Check(gameRuntime.Resume(),"explicit resume after game clock stall");tickGame(100);
        Check(outputGame.Active.Count==1,"resumed clock emits intended attack once");
        gameRuntime.Stop();
        Check(gameRuntime.Capture().Stopped&&outputGame.Active.Count==0&&gameRuntime.Capture().Points.Miss==0,
            "explicit stop releases only owned keys without invented misses");
        outputGame=new TestGameOutput3187();gameClock=0;
        gameRuntime=new GameAssistRuntime3187(legal,0,outputGame,123,321,()=>gameClock,0);
        for(int i=0;i<20;i++)tickGame(100);
        Check(outputGame.Active.SetEquals(new[]{67,GameAssistKeyboardPlan3187.ShiftKey}),"black accompaniment owns its Shift before its note");
        outputGame.Physical.Add(65);tickGame(1);
        Check(gameRuntime.Capture().Stopped&&outputGame.Active.Count==0&&outputGame.Sent.Last().Equals(Tuple.Create(GameAssistKeyboardPlan3187.ShiftKey,false))&&
            outputGame.Sent.All(e=>e.Item1!=65),"human attack during synthetic Shift aborts and releases only automatic keys, modifier last");
        outputGame=new TestGameOutput3187();outputGame.Physical.Add(65);gameClock=0;
        bad=false;try{new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);}catch(InvalidOperationException){bad=true;}
        Check(bad&&outputGame.Sent.Count==0,"startup with physical piano key held is rejected");
        // Source analysis is deliberately independent of the playable projection.
        var midi=new[]{
            new MidiSourceEvent3187(0,0xc0,0,0,0),
            new MidiSourceEvent3187(0,0x90,60,90,0),
            new MidiSourceEvent3187(0,0x91,60,100,1),
            new MidiSourceEvent3187(40,0x90,60,80,2),
            new MidiSourceEvent3187(80,0x80,60,0,2),
            new MidiSourceEvent3187(100,0x90,60,0,0),
            new MidiSourceEvent3187(110,0x81,60,0,1),
            new MidiSourceEvent3187(200,0x99,20,90,3),
            new MidiSourceEvent3187(210,0xb0,64,127,0),
            new MidiSourceEvent3187(300,0x89,20,0,3),
            new MidiSourceEvent3187(320,0xb0,64,0,0),
            new MidiSourceEvent3187(1600,0x90,88,100,0),
            new MidiSourceEvent3187(1700,0x80,88,0,0)
        };
        var original=MidiSourceAnalysis3187.Analyze(midi,36,96);
        Check(original.Events==13&&original.Overall.Attacks==5&&original.Overall.Released==5&&original.Overall.Unclosed==0,
            "source MIDI preserves all channel attacks and zero velocity release");
        Check(original.Overall.PeakRate==4&&original.Overall.PeakGroup==2&&original.Overall.PeakOpen==3,
            "source rate, attack groups and open-note count are separate");
        Check(original.CrossTrackReleases==2&&original.UnmatchedReleases==0&&original.Parts.Length==4,
            "source channel pitch FIFO attributes releases to original attack track");
        Check(original.ChannelTenAttacks==1&&original.Overall.OutsideRange==1&&original.Overall.Low==20&&original.Overall.High==88,
            "source out-of-range and conventional channel-ten attacks remain visible");
        Check(original.PedalMessages==2&&original.ProgramChanges==1&&original.Overall.FastRepeats==1&&original.Overall.AttackBreaks==1,
            "source pedal, program, repeats and attack breaks counted independently");
        Check(Math.Abs(original.Parts.Single(p=>p.Track==2).MeanHoldMs-60)<.001,
            "cross-track release retains exact FIFO hold duration");
        var incomplete=MidiSourceAnalysis3187.Analyze(new[]{
            new MidiSourceEvent3187(0,0x80,61,0,0),new MidiSourceEvent3187(50,0x90,62,70,-1)},36,96);
        Check(incomplete.UnmatchedReleases==1&&incomplete.Overall.Unclosed==1&&incomplete.Parts[0].Track==-1,
            "unpaired source notes and unknown track disclosed without fabricated endings");
        Check(!MidiSourceAnalysis3187.Analyze(new MidiSourceEvent3187[0],36,96).Available,
            "text-only composition does not invent an original MIDI stream");
        var sourceMelody=Enumerable.Range(0,12).SelectMany(i=>new[]{
            new MidiSourceEvent3187(i*200,0x90,72+i%4,80,0),
            new MidiSourceEvent3187(i*200+90,0x80,72+i%4,0,0)}).ToArray();
        var candidate=MidiSourceAnalysis3187.Analyze(sourceMelody,36,96);
        Check(candidate.MelodyCandidates.Length==1&&candidate.MelodyCandidates[0].Track==0&&candidate.Overall.SingleShare==1,
            "monophonic track is a descriptive melody candidate");
        var largeSource=Enumerable.Range(0,40000).SelectMany(i=>new[]{
            new MidiSourceEvent3187(i*30,0x90,60,80,i%8),new MidiSourceEvent3187(i*30+20,0x80,60,0,i%8)});
        var largeReport=MidiSourceAnalysis3187.Analyze(largeSource,36,96);
        Check(largeReport.Overall.Attacks==40000&&largeReport.Overall.Unclosed==0&&largeReport.Parts.Length==8,
            "large source stream analyzed without losing note identities");
        bad=false;try{MidiSourceAnalysis3187.Analyze(midi.Reverse(),36,96);}catch(ArgumentException){bad=true;}
        Check(bad,"unordered MIDI is rejected instead of silently reordering simultaneous events");
        bad=false;using(var cancelledSource=new CancellationTokenSource()){cancelledSource.Cancel();try{MidiSourceAnalysis3187.Analyze(midi,36,96,cancelledSource.Token);}catch(OperationCanceledException){bad=true;}}
        Check(bad,"source analysis honors cancellation");
        // All future variants must be compatible before adaptive execution.
        var gameAdaptive=GameAssistAdaptivePlan3187.Build(adaptivePlan,0);
        Check(gameAdaptive.Ready&&gameAdaptive.CheckedVariants==25&&gameAdaptive.MinimumUserNotes>0&&gameAdaptive.MinimumProgramNotes>0,
            "all five tiers of each adaptive game phrase are prevalidated");
        var userOnly=GameAssistKeyboardPlan3187.Build(new[]{userKey},0,CancellationToken.None,true);
        Check(userOnly.Compatible&&!userOnly.Ready&&userOnly.Edges.Length==0,
            "single-owner separated phrase is legal without becoming a standalone game session");
        var badAdaptiveSource=AdaptivePerformancePlan3187.Create(phraseNotes.Concat(new[]{
            new PerformanceNote3187(99999,60,0,0,-1,50000,35,1,true)}),profile);
        var rejectedAdaptive=GameAssistAdaptivePlan3187.Build(badAdaptiveSource,0);
        Check(!rejectedAdaptive.Ready&&rejectedAdaptive.FailedPhrase>=0&&rejectedAdaptive.Failure!=null&&rejectedAdaptive.Failure.Unsupported>0,
            "an incompatible future variant blocks adaptive game startup before output");
        var longHorizon=new AdaptivePerformanceState3187(adaptivePlan,8250);
        Check(longHorizon.TakeDue(0)!=null&&longHorizon.TakeDue(1749)==null&&longHorizon.TakeDue(1750)!=null,
            "eight-second HUD horizon commits future ownership before any note can appear");
        bad=false;using(var cancelledGamePlan=new CancellationTokenSource()){cancelledGamePlan.Cancel();try{GameAssistAdaptivePlan3187.Build(adaptivePlan,0,cancelledGamePlan.Token);}catch(OperationCanceledException){bad=true;}}
        Check(bad,"adaptive keyboard validation is cancellable");
        outputGame=new TestGameOutput3187();gameClock=0;
        bad=false;try{new GameAssistRuntime3187(adaptivePlan.InitialChart.ToArray(),0,outputGame,123,321,()=>gameClock,0,gameAdaptive);}catch(ArgumentException){bad=true;}
        Check(bad&&outputGame.Sent.Count==0,"adaptive runtime rejects a different accepted chart identity");
        gameRuntime=new GameAssistRuntime3187(adaptivePlan.InitialChart,0,outputGame,123,321,()=>gameClock,0,gameAdaptive);
        var gameFirst=gameRuntime.Owners(firstIds);
        Check(gameRuntime.Capture().Adaptive&&gameFirst.Count==25&&gameRuntime.Owners(secondIds).Count==0,
            "game runtime initially commits only the visible first phrase");
        while(gameClock<5760)tickGame(20);
        var gameSecond=gameRuntime.Owners(secondIds);
        Check(gameSecond.Count==25&&gameRuntime.Capture().CommittedPhrases==2&&!gameRuntime.Capture().Paused,
            "game runtime commits second phrase before its display horizon");
        while(gameClock<14000)tickGame(20);
        Check(gameRuntime.Capture().NextTier==1&&gameRuntime.Capture().DifficultyChanges==1&&gameRuntime.Owners(thirdIds).Count==0,
            "game score feedback lowers only the next uncommitted tier");
        while(gameClock<15760)tickGame(20);
        var gameThird=gameRuntime.Owners(thirdIds);
        Check(gameThird.Count==25&&gameThird.Count(x=>x.Value==NoteOwner3187.User)<gameSecond.Count(x=>x.Value==NoteOwner3187.User)&&
            gameFirst.All(x=>gameRuntime.Owners(new[]{x.Key})[x.Key]==x.Value)&&
            gameSecond.All(x=>gameRuntime.Owners(new[]{x.Key})[x.Key]==x.Value),
            "adaptive game keeps committed user and program ownership immutable");
        gameFrozen=gameRuntime.Capture().Position;sentCount=outputGame.Sent.Count;
        outputGame.Foreground=false;tickGame(20);outputGame.Foreground=true;tickGame(1000);
        Check(gameRuntime.Capture().Paused&&gameRuntime.Capture().Position==gameFrozen&&gameRuntime.Capture().CommittedPhrases==3&&
            outputGame.Sent.Count==sentCount,"game focus loss freezes adaptive selection without sending to a foreign window");
        Check(gameRuntime.Resume(),"explicit game resume retains the adaptive phrase cursor");
        for(int i=0;i<2500&&!gameRuntime.Capture().Completed&&!gameRuntime.Capture().Stopped;i++)tickGame(20);
        var gameAdaptiveFinal=gameRuntime.Capture();
        var finalOwners=gameRuntime.Owners(phraseNotes.Select(n=>(int)n.Id));
        Check(gameAdaptiveFinal.Completed&&gameAdaptiveFinal.CommittedPhrases==5&&gameAdaptiveFinal.UserNotes+gameAdaptiveFinal.ProgramNotes==phraseNotes.Count&&
            gameAdaptiveFinal.Points.Hits==0&&gameAdaptiveFinal.Points.Miss==gameAdaptiveFinal.UserNotes&&outputGame.Active.Count==0&&
            finalOwners.Count==phraseNotes.Count,"adaptive game completes all notes and scores only committed human attacks");
        var finalChart=phraseNotes.Select(n=>new PerformanceAssignment3187(n,finalOwners[(int)n.Id])).ToArray();
        var finalKeyboard=GameAssistKeyboardPlan3187.Build(finalChart,0);
        Check(finalKeyboard.Ready&&outputGame.Sent.SequenceEqual(finalKeyboard.Edges.Select(e=>Tuple.Create(e.Key,e.Down))),
            "adaptive output exactly matches the committed automatic chart, with no rewritten or replayed attacks");
        // Physical release in another window must not leave the same user key
        // permanently deduplicated after an explicitly safe resume.
        outputGame=new TestGameOutput3187();gameClock=0;
        gameRuntime=new GameAssistRuntime3187(fixedGame,0,outputGame,123,321,()=>gameClock,0);
        for(int i=0;i<10;i++)tickGame(100);
        outputGame.Physical.Add(65);
        Check(gameRuntime.Observe(65,userKey.Note.Pitch,true)==HitGrade3187.Perfect,"first physical game attack recorded");
        outputGame.Foreground=false;tickGame(10);outputGame.Physical.Remove(65);
        outputGame.Foreground=true;tickGame(20);
        Check(gameRuntime.Resume(),"game resume after a physical release outside target");
        outputGame.Physical.Add(65);
        Check(gameRuntime.Observe(65,userKey.Note.Pitch,true)==HitGrade3187.Wrong,
            "a fresh physical attack after focus resume is not suppressed by stale logical key ownership");
        outputGame.Physical.Remove(65);gameRuntime.Observe(65,userKey.Note.Pitch,false);gameRuntime.Stop();
        Console.WriteLine("PERFORMANCE3187_CORE_PASS "+checks);return 0;
    }
}
