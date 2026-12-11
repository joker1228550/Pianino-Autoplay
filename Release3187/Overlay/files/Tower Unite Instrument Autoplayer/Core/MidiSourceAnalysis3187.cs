using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Statistics of the retained MIDI channel-message stream, BEFORE the
    // keyboard projection. No changes to the score, no filesystem or input.
    // Time is already in milliseconds; the original SMF tempo map is not
    // reconstructed from channel messages.
    internal struct MidiSourceEvent3187
    {
        internal readonly double Time;
        internal readonly int Status,Data1,Data2,Track;
        internal MidiSourceEvent3187(double time,int status,int data1,int data2,int track)
        {Time=time;Status=status;Data1=data1;Data2=data2;Track=track;}
    }

    internal sealed class MidiPartMetrics3187
    {
        internal readonly int Track,Channel,Attacks,Released,OutsideRange,PeakRate,PeakGroup,PeakOpen,
            FastRepeats,AttackGroups,SingleAttacks,AttackBreaks,Low,High;
        internal readonly double MeanPitch,MeanHoldMs;
        internal int Unclosed {get{return Attacks-Released;}}
        internal double SingleShare {get{return Attacks==0?0:SingleAttacks/(double)Attacks;}}
        internal MidiPartMetrics3187(int track,int channel,int attacks,int released,int outside,int rate,int group,int open,
            int repeats,int groups,int singles,int breaks,int low,int high,double pitch,double hold)
        {
            Track=track;Channel=channel;Attacks=attacks;Released=released;OutsideRange=outside;
            PeakRate=rate;PeakGroup=group;PeakOpen=open;FastRepeats=repeats;AttackGroups=groups;
            SingleAttacks=singles;AttackBreaks=breaks;Low=low;High=high;MeanPitch=pitch;MeanHoldMs=hold;
        }
    }

    internal sealed class MidiSourceReport3187
    {
        internal readonly int Events,ChannelTenAttacks,PedalMessages,ProgramChanges,UnmatchedReleases,CrossTrackReleases;
        internal readonly MidiPartMetrics3187 Overall;
        internal readonly MidiPartMetrics3187[] Parts,MelodyCandidates;
        internal bool Available {get{return Events!=0;}}
        internal MidiSourceReport3187(int events,int channelTen,int pedal,int programs,int unmatched,int cross,
            MidiPartMetrics3187 overall,MidiPartMetrics3187[] parts)
        {
            Events=events;ChannelTenAttacks=channelTen;PedalMessages=pedal;ProgramChanges=programs;
            UnmatchedReleases=unmatched;CrossTrackReleases=cross;Overall=overall;Parts=parts;
            // A descriptive candidate, not an asserted melody/transcription.
            // Never use this to reassign notes whose projection provenance is lost.
            MelodyCandidates=parts.Where(p=>p.Channel!=9&&p.Attacks>=8&&p.SingleShare>=.75)
                .OrderByDescending(p=>p.SingleShare).ThenByDescending(p=>p.MeanPitch)
                .ThenByDescending(p=>p.Attacks).ThenBy(p=>p.Track).ThenBy(p=>p.Channel).Take(3).ToArray();
        }
    }

    internal static class MidiSourceAnalysis3187
    {
        internal const int MaximumEvents=1500000;
        internal const double GroupWindowMs=12,RepeatWindowMs=100,AttackBreakMs=1200;
        private sealed class Accumulator
        {
            internal readonly int Track,Channel;
            private readonly Queue<double> recent=new Queue<double>();
            private readonly Dictionary<int,double> last=new Dictionary<int,double>();
            private int attacks,released,outside,peakRate,peakGroup,peakOpen,fastRepeats,
                groups,singles,breaks,groupSize,open;
            private int low=128,high=-1;
            private long pitchSum;
            private double holdSum,groupStart,previousAttack;
            internal Accumulator(int track,int channel){Track=track;Channel=channel;}
            internal void Attack(double time,int pitch,int identity,int min,int max)
            {
                if(attacks>0)
                {
                    if(time-previousAttack>=AttackBreakMs)breaks++;
                    if(time-groupStart>GroupWindowMs)
                    {if(groupSize==1)singles++;groupSize=0;}
                }
                if(groupSize==0){groupStart=time;groups++;}
                groupSize++;peakGroup=Math.Max(peakGroup,groupSize);
                while(recent.Count>0&&recent.Peek()<=time-1000)recent.Dequeue();
                recent.Enqueue(time);peakRate=Math.Max(peakRate,recent.Count);
                double previous;
                if(last.TryGetValue(identity,out previous)&&time-previous<RepeatWindowMs)fastRepeats++;
                last[identity]=time;
                attacks++;open++;peakOpen=Math.Max(peakOpen,open);
                if(pitch<min||pitch>max)outside++;
                low=Math.Min(low,pitch);high=Math.Max(high,pitch);pitchSum+=pitch;
                previousAttack=time;
            }
            internal void Release(double duration)
            {released++;open--;holdSum+=duration;}
            internal MidiPartMetrics3187 Snapshot()
            {
                return new MidiPartMetrics3187(Track,Channel,attacks,released,outside,peakRate,peakGroup,peakOpen,
                    fastRepeats,groups,singles+(groupSize==1?1:0),breaks,attacks==0?-1:low,high,
                    attacks==0?0:pitchSum/(double)attacks,released==0?0:holdSum/released);
            }
        }
        private struct Pending
        {
            internal Accumulator Part;
            internal double Time;
        }

        // Match by channel/pitch FIFO exactly as KeyboardMidiAdapter does.
        // Track is attribution of the attack, not a separate MIDI channel.
        // Keep original equal-time message order, including zero velocity
        // releases and overlapping unisons. CC64 is counted, not treated as
        // a measured acoustic sustain or instrument response.
        internal static MidiSourceReport3187 Analyze(IEnumerable<MidiSourceEvent3187> source,int low,int high,
            CancellationToken token=default(CancellationToken))
        {
            if(source==null||low<0||high>127||low>high)throw new ArgumentException("Invalid MIDI analysis range");
            token.ThrowIfCancellationRequested();
            var overall=new Accumulator(-1,-1);
            var parts=new Dictionary<int,Accumulator>();
            var pending=new Queue<Pending>[16*128];
            int events=0,channelTen=0,pedal=0,programs=0,unmatched=0,cross=0;
            double previous=0;
            foreach(var e in source)
            {
                if((events&1023)==0)token.ThrowIfCancellationRequested();
                if(++events>MaximumEvents)throw new ArgumentException("MIDI analysis exceeds source event limit");
                int kind=e.Status&0xf0,channel=e.Status&15;
                if(Double.IsNaN(e.Time)||Double.IsInfinity(e.Time)||e.Time<previous||
                    e.Status<0x80||e.Status>0xef||e.Data1<0||e.Data1>127||e.Data2<0||e.Data2>127||
                    e.Track< -1||e.Track>9999||((kind==0xc0||kind==0xd0)&&e.Data2!=0))
                    throw new ArgumentException("Invalid or unordered MIDI channel message");
                previous=e.Time;
                if(kind==0xb0&&e.Data1==64)pedal++;
                if(kind==0xc0)programs++;
                int key=channel*128+e.Data1;
                if(kind==0x90&&e.Data2>0)
                {
                    int partId=(e.Track+1)*16+channel;
                    Accumulator part;
                    if(!parts.TryGetValue(partId,out part)){part=new Accumulator(e.Track,channel);parts.Add(partId,part);}
                    overall.Attack(e.Time,e.Data1,key,low,high);
                    part.Attack(e.Time,e.Data1,key,low,high);
                    if(channel==9)channelTen++;
                    var q=pending[key]??(pending[key]=new Queue<Pending>());
                    q.Enqueue(new Pending{Part=part,Time=e.Time});
                }
                else if(kind==0x80||kind==0x90&&e.Data2==0)
                {
                    var q=pending[key];
                    if(q==null||q.Count==0){unmatched++;continue;}
                    var attack=q.Dequeue();
                    double duration=e.Time-attack.Time;
                    overall.Release(duration);attack.Part.Release(duration);
                    if(attack.Part.Track!=e.Track)cross++;
                }
            }
            token.ThrowIfCancellationRequested();
            var summaries=parts.Values.Select(p=>p.Snapshot()).OrderByDescending(p=>p.Attacks)
                .ThenBy(p=>p.Track).ThenBy(p=>p.Channel).ToArray();
            token.ThrowIfCancellationRequested();
            return new MidiSourceReport3187(events,channelTen,pedal,programs,unmatched,cross,overall.Snapshot(),summaries);
        }
    }
}
