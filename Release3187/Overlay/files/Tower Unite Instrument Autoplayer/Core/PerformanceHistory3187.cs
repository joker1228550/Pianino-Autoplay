using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Exact chart identity, not a title or a share of notes. Changing tempo,
    // transposition, physical mapping, note ownership or calibration separates
    // records. Future scoring rule changes must increment this identity version.
    internal sealed class PerformanceChartIdentity3187
    {
        internal readonly string Hash;
        internal readonly int Level, UserNotes, ProgramNotes, ExpectedAttacks;
        internal readonly double Offset;
        private PerformanceChartIdentity3187(string hash,int level,int user,int program,int expected,double offset)
        { Hash=hash; Level=level; UserNotes=user; ProgramNotes=program; ExpectedAttacks=expected; Offset=offset; }
        internal static PerformanceChartIdentity3187 Create(PerformanceAssignment3187[] chart,int level,double offset,
            CancellationToken token = default(CancellationToken))
        {
            if (chart == null || chart.Length == 0 || chart.Length > 2000000 || level < 0 || level > 4 ||
                !PerformanceNote3187.Finite(offset) || Math.Abs(offset)>250) throw new ArgumentException("Invalid fixed chart");
            if (chart.Any(a=>a==null||a.Note==null||a.Owner==NoteOwner3187.Unavailable) ||
                chart.Select(a=>a.Note.Id).Distinct().Count()!=chart.Length) throw new ArgumentException("Invalid chart identity");
            var ordered=chart.OrderBy(a=>a.Note.Start).ThenBy(a=>a.Note.Id).ToArray();
            int user=ordered.Count(a=>a.Owner==NoteOwner3187.User), program=ordered.Length-user;
            if(user==0||program==0) throw new ArgumentException("Both parties required");
            int expected=ordered.Where(a=>a.Owner==NoteOwner3187.User).Select(a=>Tuple.Create(a.Note.Start,a.Note.Pitch)).Distinct().Count();
            using(var sha=SHA256.Create())
            {
                using(var stream=new CryptoStream(Stream.Null,sha,CryptoStreamMode.Write))
                {
                    using(var w=new BinaryWriter(stream,Encoding.UTF8,true))
                    {
                        w.Write("PianinoStudio.NeonAssist.FixedLocal.v1");
                        w.Write(level); w.Write(offset==0?0:offset); w.Write(ordered.Length);
                        for(int i=0;i<ordered.Length;i++)
                        {
                            if((i&1023)==0)token.ThrowIfCancellationRequested();
                            var a=ordered[i];var n=a.Note;
                            w.Write(n.Id);w.Write(n.Pitch);w.Write(n.Key);w.Write(n.Modifier);w.Write(n.KeyPosition);
                            w.Write(n.Start==0?0:n.Start);w.Write(n.Duration==0?0:n.Duration);
                            w.Write((int)a.Owner);w.Write(n.AutoSupported);
                        }
                    }
                    stream.FlushFinalBlock();
                    return new PerformanceChartIdentity3187(BitConverter.ToString(sha.Hash).Replace("-","").ToLowerInvariant(),
                        level,user,program,expected,offset);
                }
            }
        }
    }

    internal sealed class PerformanceHistoryEntry3187
    {
        public PerformanceHistoryEntry3187() {}
        public string Id {get;set;}
        public string Chart {get;set;}
        public string Song {get;set;}
        public string CompletedUtc {get;set;}
        public int Level {get;set;}
        public long Score {get;set;}
        public int BestCombo {get;set;}
        public int Perfect {get;set;}
        public int Great {get;set;}
        public int Good {get;set;}
        public int Miss {get;set;}
        public int Wrong {get;set;}
        public int UserNotes {get;set;}
        public int ProgramNotes {get;set;}
        public int ExpectedAttacks {get;set;}
        internal double Accuracy()
        {
            return (100.0*Perfect+75.0*Great+50.0*Good)/(100.0*((long)ExpectedAttacks+Wrong));
        }
        internal string Rank()
        {
            double a=Accuracy();return a>=.95?"S":a>=.90?"A":a>=.80?"B":a>=.65?"C":"D";
        }
        internal string LevelName()
        {return new[]{"Новичок","Лёгкий","Средний","Сложный","Эксперт"}[Level];}
        internal static PerformanceHistoryEntry3187 FromCompleted(PerformanceChartIdentity3187 chart,string title,AssistSnapshot3187 final,DateTime utc)
        {
            if(chart==null||final==null||!final.Completed||final.Stopped||final.Adaptive||final.Points==null||!final.Points.TimingRated||
                final.UserNotes!=chart.UserNotes||final.ProgramNotes!=chart.ProgramNotes)
                throw new ArgumentException("Only a completed fixed local session can be ranked");
            var p=final.Points;
            var e=new PerformanceHistoryEntry3187 {Id=Guid.NewGuid().ToString("N"),Chart=chart.Hash,
                Song=string.IsNullOrWhiteSpace(title)?"Композиция":title.Trim().Substring(0,Math.Min(1024,title.Trim().Length)),
                CompletedUtc=utc.ToUniversalTime().ToString("o",CultureInfo.InvariantCulture),Level=chart.Level,
                Score=p.Score,BestCombo=p.BestCombo,Perfect=p.Perfect,Great=p.Great,Good=p.Good,Miss=p.Miss,Wrong=p.Wrong,
                UserNotes=chart.UserNotes,ProgramNotes=chart.ProgramNotes,ExpectedAttacks=chart.ExpectedAttacks};
            Validate(e);return e;
        }
        internal static void Validate(PerformanceHistoryEntry3187 e)
        {
            Guid id;DateTime date;
            if(e==null||!Guid.TryParseExact(e.Id,"N",out id)||e.Chart==null||e.Chart.Length!=64||
                e.Chart.Any(c=>!(c>='0'&&c<='9'||c>='a'&&c<='f'))||string.IsNullOrWhiteSpace(e.Song)||e.Song.Length>1024||
                !DateTime.TryParseExact(e.CompletedUtc,"o",CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out date)||
                date.Kind!=DateTimeKind.Utc||e.Level<0||e.Level>4||e.UserNotes<=0||e.ProgramNotes<=0||
                (long)e.UserNotes+e.ProgramNotes>2000000||e.ExpectedAttacks<=0||e.ExpectedAttacks>e.UserNotes||
                e.Perfect<0||e.Great<0||e.Good<0||e.Miss<0||e.Wrong<0||
                (long)e.Perfect+e.Great+e.Good+e.Miss!=e.ExpectedAttacks||
                e.BestCombo<0||e.BestCombo>(long)e.Perfect+e.Great+e.Good||e.Score<0||
                e.Score>400L*e.Perfect+300L*e.Great+200L*e.Good)
                throw new InvalidDataException("Недопустимый результат Neon Assist.");
        }
    }

    internal sealed class PerformanceHistoryData3187
    {
        public PerformanceHistoryData3187(){Recent=new PerformanceHistoryEntry3187[0];Records=new PerformanceHistoryEntry3187[0];}
        public PerformanceHistoryEntry3187[] Recent {get;set;}
        public PerformanceHistoryEntry3187[] Records {get;set;}
        [ScriptIgnore] public bool Recovered {get;set;}
    }

    internal sealed class PerformanceHistoryStore3187
    {
        private const int MaximumBytes=8*1024*1024,RecentLimit=500,RecordLimit=4096;
        private readonly string path;
        internal PerformanceHistoryStore3187(string directory)
        {path=Path.Combine(Path.GetFullPath(directory),"neon-performance-results3187.json");}
        internal string FilePath {get{return path;}}
        private sealed class Envelope
        {
            public Envelope(){}
            public int Version {get;set;}
            public string Snapshot {get;set;}
            public string Sha256 {get;set;}
        }
        private static JavaScriptSerializer Json()
        {return new JavaScriptSerializer {MaxJsonLength=MaximumBytes,RecursionLimit=32};}
        private static string Hash(string value)
        {using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(Encoding.UTF8.GetBytes(value))).Replace("-","").ToLowerInvariant();}
        private static void Validate(PerformanceHistoryData3187 d)
        {
            if(d==null||d.Recent==null||d.Records==null||d.Recent.Length>RecentLimit||d.Records.Length>RecordLimit)
                throw new InvalidDataException("Недопустимая история результатов.");
            foreach(var e in d.Recent.Concat(d.Records))PerformanceHistoryEntry3187.Validate(e);
            if(d.Recent.Select(e=>e.Id).Distinct().Count()!=d.Recent.Length||
                d.Records.Select(e=>e.Chart).Distinct(StringComparer.Ordinal).Count()!=d.Records.Length)
                throw new InvalidDataException("Повтор записи в истории.");
        }
        private static bool Recoverable(Exception e)
        {return e is IOException||e is InvalidDataException||e is ArgumentException||e is InvalidOperationException||e is FormatException||e is OverflowException;}
        private PerformanceHistoryData3187 ReadOne(string candidate)
        {
            if(new FileInfo(candidate).Length>MaximumBytes)throw new InvalidDataException("Слишком большой файл истории.");
            var envelope=Json().Deserialize<Envelope>(File.ReadAllText(candidate,Encoding.UTF8));
            if(envelope==null||envelope.Version!=1||string.IsNullOrEmpty(envelope.Snapshot)||envelope.Sha256!=Hash(envelope.Snapshot))
                throw new InvalidDataException("Нарушена целостность истории.");
            var data=Json().Deserialize<PerformanceHistoryData3187>(envelope.Snapshot);
            Validate(data);return data;
        }
        internal PerformanceHistoryData3187 Load()
        {
            bool exists=File.Exists(path)||File.Exists(path+".bak");
            if(!exists)return new PerformanceHistoryData3187();
            Exception last=null;
            foreach(string candidate in new[]{path,path+".bak"})
            {
                if(!File.Exists(candidate))continue;
                try{var data=ReadOne(candidate);data.Recovered=candidate!=path;return data;}
                catch(Exception e){if(!Recoverable(e))throw;last=e;}
            }
            throw new IOException("История повреждена. Существующие файлы сохранены.",last);
        }
        private static bool Better(PerformanceHistoryEntry3187 a,PerformanceHistoryEntry3187 b)
        {
            return b==null||a.Score>b.Score||a.Score==b.Score&&(a.Accuracy()>b.Accuracy()||
                a.Accuracy()==b.Accuracy()&&a.BestCombo>b.BestCombo);
        }
        internal bool Append(PerformanceHistoryEntry3187 entry)
        {
            PerformanceHistoryEntry3187.Validate(entry);
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            // An exclusive per-profile file lease prevents concurrent instances
            // from both replacing a valid history with their own stale copy.
            using(var lease=new FileStream(path+".lock",FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None))
            {
                var data=Load();
                if(data.Recent.Concat(data.Records).Any(e=>e.Id==entry.Id))return false;
                var records=data.Records.ToDictionary(e=>e.Chart,StringComparer.Ordinal);
                PerformanceHistoryEntry3187 old;
                records.TryGetValue(entry.Chart,out old);
                bool improved=Better(entry,old);
                if(improved)records[entry.Chart]=entry;
                if(records.Count>RecordLimit)throw new IOException("Достигнут предел сохранённых рекордов; прежняя история не изменена.");
                data.Recent=new[]{entry}.Concat(data.Recent).Take(RecentLimit).ToArray();
                data.Records=records.Values.OrderBy(e=>e.Chart,StringComparer.Ordinal).ToArray();
                Validate(data);
                string snapshot=Json().Serialize(data);
                byte[] bytes=new UTF8Encoding(false).GetBytes(Json().Serialize(new Envelope {Version=1,Snapshot=snapshot,Sha256=Hash(snapshot)}));
                if(bytes.Length>MaximumBytes)throw new IOException("История превышает предел размера; прежние результаты сохранены.");
                string temp=path+"."+Guid.NewGuid().ToString("N")+".tmp";
                try
                {
                    using(var file=new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                    {file.Write(bytes,0,bytes.Length);file.Flush(true);}
                    if(File.Exists(path))File.Replace(temp,path,data.Recovered?null:path+".bak",true);
                    else File.Move(temp,path);
                }
                finally{if(File.Exists(temp))File.Delete(temp);}
                return improved;
            }
        }
    }
}
