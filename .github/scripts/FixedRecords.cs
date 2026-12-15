using System;
using System.IO;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal static partial class Probe
    {
        internal static readonly MemoryStream Payload = new MemoryStream();

        static PerformanceAssignment3187 Note(long id, int pitch, int key, double start,
                                               double duration, NoteOwner3187 owner)
        {
            var n = new PerformanceNote3187(id,pitch,key,16,-1,start,duration,0.6,id != 7);
            return new PerformanceAssignment3187(n,owner);
        }

        static PerformanceHistoryEntry3187 Score(long score,int n,int combo,int wrong)
        {
            return new PerformanceHistoryEntry3187 { Score=score, Perfect=n, Miss=5-n,
                BestCombo=combo, ExpectedAttacks=5, Wrong=wrong };
        }

        static void Main()
        {
            for(int mode=0;mode<7;mode++)
            {
                var a = new [] {
                    Note(7,72,45,mode==3 ? 25.25 : 12.625,33.125,NoteOwner3187.Program),
                    Note(10,60,mode==2 ? 63 : 62,-0.0,-0.0,NoteOwner3187.User),
                    Note(-9,60,62,0,1.125,NoteOwner3187.User),
                    Note(4294967297L,64,65,0,5.75,mode==5 ? NoteOwner3187.Program : NoteOwner3187.User)
                };
                int level = mode==1 ? 4 : 2;
                double offset = mode==4 ? -4.25 : -0.0;
                if(mode==6)Array.Reverse(a);
                var reference = PerformanceChartIdentity3187.Create(a,level,offset);
                Payload.SetLength(0);
                var observed = TraceIdentity.Create(a,level,offset);
                if(reference.Hash!=observed.Hash)throw new InvalidDataException();
                Console.WriteLine("{0} {1} {2} {3} {4} {5}",mode,reference.Hash,reference.UserNotes,
                    reference.ProgramNotes,reference.ExpectedAttacks,
                    BitConverter.ToString(Payload.ToArray()).Replace("-","").ToLowerInvariant());
            }
            var best = Score(300,3,2,0);
            var trials = new [] { Score(301,2,1,0),Score(299,5,5,0),Score(300,4,1,0),
                Score(300,3,3,0),Score(300,3,2,0),Score(300,3,3,1) };
            Console.WriteLine("better " + String.Join("",trials.Select(x=>Better(x,best)?"1":"0")));
        }
    }
}
