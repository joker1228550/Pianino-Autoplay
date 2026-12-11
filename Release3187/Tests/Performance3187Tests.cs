using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class Performance3187Tests
{
    private static int checks;
    private static void Check(bool good, string name) { if (!good) throw new InvalidOperationException(name); checks++; Console.WriteLine("PASS " + name); }
    private static PerformanceNote3187 N(long id, double time, int key, int mod = 0, double duration = 20, double weight = 1, bool supported = true)
    { return new PerformanceNote3187(id, 48 + key % 36, key, mod, key, time, duration, weight, supported); }
    private static PerformanceAssignment3187 User(PerformanceNote3187 n) { return new PerformanceAssignment3187(n, NoteOwner3187.User); }
    private static int Main()
    {
        var profile = new PerformanceProfile3187(8, 3, 90, 20, 0);
        var melody = Enumerable.Range(0, 80).Select(i => N(i, i * 120, i % 8 + 1, weight: 5)).ToArray();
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
        Console.WriteLine("PERFORMANCE3187_CORE_PASS "+checks);return 0;
    }
}
