// Fixture I/O only. All feasibility decisions and emitted edges come from
// the byte-preserved original GameAssistKeyboardPlan3187 class.
using System;
using System.Globalization;
using System.IO;
using System.Collections.Generic;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class GameAssistOracle
{
    private static int VirtualKey(int scan)
    {
        if (scan >= 2 && scan <= 11) return "1234567890"[scan - 2];
        if (scan >= 16 && scan <= 25) return "QWERTYUIOP"[scan - 16];
        if (scan >= 30 && scan <= 38) return "ASDFGHJKL"[scan - 30];
        if (scan >= 44 && scan <= 50) return "ZXCVBNM"[scan - 44];
        throw new InvalidDataException("Non-piano fixture scan");
    }

    private static string[] Fields(string line, int length)
    {
        if (line == null) throw new InvalidDataException("Truncated fixture");
        string[] fields = line.Split(new[] {' '}, StringSplitOptions.RemoveEmptyEntries);
        if (fields.Length != length) throw new InvalidDataException("Fixture shape");
        return fields;
    }

    public static int Main(string[] args)
    {
        System.Threading.Thread.CurrentThread.CurrentCulture = CultureInfo.InvariantCulture;
        using (var input = new StreamReader(args[0]))
        {
            string line;
            while ((line = input.ReadLine()) != null)
            {
                string[] header = Fields(line, 4);
                if (header[0] != "INPUT") throw new InvalidDataException("Fixture header");
                string name = header[1];
                double offset = Double.Parse(header[2], CultureInfo.InvariantCulture);
                int count = Int32.Parse(header[3]);
                if (count < 1 || count > 16) throw new InvalidDataException("Fixture size");
                var chart = new List<PerformanceAssignment3187>();
                for (int i = 0; i < count; ++i)
                {
                    string[] n = Fields(input.ReadLine(), 8);
                    long start = Int64.Parse(n[5]), end = Int64.Parse(n[6]);
                    NoteOwner3187 owner;
                    if (n[7] == "H") owner = NoteOwner3187.User;
                    else if (n[7] == "P") owner = NoteOwner3187.Program;
                    else throw new InvalidDataException("Fixture owner");
                    chart.Add(new PerformanceAssignment3187(new PerformanceNote3187(
                        Int64.Parse(n[0]), Int32.Parse(n[1]), VirtualKey(Int32.Parse(n[2])),
                        Int32.Parse(n[3]), Int32.Parse(n[4]), start / 1000.0,
                        (end - start) / 1000.0, owner == NoteOwner3187.User ? 1 : 0, true), owner));
                }
                GameAssistKeyboardPlan3187 plan;
                try { plan = GameAssistKeyboardPlan3187.Build(chart.ToArray(), offset); }
                catch (ArgumentException)
                {
                    if (!Double.IsNaN(offset) && !Double.IsInfinity(offset) && Math.Abs(offset) <= 250) throw;
                    Console.WriteLine("INVALID {0} invalid-offset", name);
                    continue;
                }
                Console.WriteLine("CASE {0} {1} {2} {3} {4} {5} {6} {7} {8} {9}", name,
                    plan.Ready ? 1 : 0, plan.UserNotes, plan.ProgramNotes, plan.Unsupported,
                    plan.ShortHolds, plan.KeyConflicts, plan.ShiftConflicts, plan.TooLarge ? 1 : 0,
                    plan.Edges.Length);
                foreach (var edge in plan.Edges)
                {
                    // The fixtures are exact integer microseconds. Normalize
                    // .NET's double-ms representation only at this I/O seam;
                    // fractional calibration remained unchanged inside Build.
                    long us = checked((long)Math.Round(edge.TimeMs * 1000.0, MidpointRounding.AwayFromZero));
                    Console.WriteLine("EDGE {0} {1} {2} {3} {4} {5}", name, us,
                        edge.Key, edge.Down ? 1 : 0, edge.Modifier ? 1 : 0, edge.NoteId);
                }
            }
        }
        return 0;
    }
}
