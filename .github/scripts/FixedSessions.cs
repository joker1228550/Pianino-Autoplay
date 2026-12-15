using System;
using System.Globalization;
using System.IO;
using System.Text;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Transport only. The original chart, clock matcher, combo logic,
    // FromCompleted, validation and store are compiled from the overlay.
    internal sealed class AssistSnapshot3187
    {
        internal bool Completed, Stopped, Adaptive;
        internal int UserNotes, ProgramNotes;
        internal PerformanceSnapshot3187 Points;
    }

    internal static class FixedSessions
    {
        static string[] Row(StreamReader input)
        {
            return input.ReadLine().Split(' ');
        }

        static void Main(string[] args)
        {
            System.Threading.Thread.CurrentThread.CurrentCulture = CultureInfo.InvariantCulture;
            var store = new PerformanceHistoryStore3187(args[1]);
            var utc = new DateTime(2026, 12, 16, 0, 0, 0, DateTimeKind.Utc);
            using(var input = File.OpenText(args[0]))
            {
                while(!input.EndOfStream)
                {
                    var header = Row(input);
                    int level = int.Parse(header[0]);
                    double offset = double.Parse(header[1]);
                    string mode = header[2];
                    var notes = new PerformanceAssignment3187[int.Parse(header[3])];
                    for(int n=0; n<notes.Length; n++)
                    {
                        var row = Row(input);
                        var note = new PerformanceNote3187(long.Parse(row[0]), int.Parse(row[1]),
                            int.Parse(row[1])+1, 0, -1, double.Parse(row[2]), 37.5, 0.5, true);
                        notes[n] = new PerformanceAssignment3187(note, (NoteOwner3187)int.Parse(row[3]));
                    }
                    var chart = PerformanceChartIdentity3187.Create(notes,level,offset);
                    var player = new RhythmPerformance3187(notes,offset);
                    var hits = new StringBuilder();
                    for(int n=0; n<int.Parse(header[4]); n++)
                    {
                        var row = Row(input);
                        player.SetPaused(row[2]=="paused");
                        var grade = player.Attack(int.Parse(row[0]),double.Parse(row[1]),
                                                  row[2]=="injected",row[2]=="repeat");
                        hits.Append(grade==HitGrade3187.Good ? 'O' : grade.ToString()[0]);
                    }
                    var p = player.Finish();
                    if(mode=="untimed")
                        p = new PerformanceSnapshot3187(p.Score,p.Combo,p.BestCombo,p.Multiplier,
                            p.Perfect,p.Great,p.Good,p.Miss,p.Wrong,false);
                    var final = new AssistSnapshot3187 {
                        Completed=mode!="incomplete", Stopped=mode=="stopped", Adaptive=mode=="adaptive",
                        UserNotes=chart.UserNotes, ProgramNotes=chart.ProgramNotes, Points=p
                    };
                    string verdict = "excluded";
                    try
                    {
                        var entry = PerformanceHistoryEntry3187.FromCompleted(chart,"  Etude  ", final,utc);
                        if(entry.Song!="Etude" || mode!="fixed") throw new InvalidDataException();
                        bool improves = store.Append(entry);
                        if(store.Append(entry)) throw new InvalidDataException();
                        verdict = (improves ? "better-" : "kept-") + entry.Rank();
                    }
                    catch(ArgumentException)
                    {
                        if(mode=="fixed") throw;
                    }
                    Console.WriteLine(String.Join(" ",new object[] {
                        chart.Hash,chart.UserNotes,chart.ProgramNotes,chart.ExpectedAttacks,
                        hits,p.Score,p.Combo,p.BestCombo,p.Perfect,p.Great,p.Good,p.Miss,p.Wrong,verdict
                    }));
                }
            }
        }
    }
}
