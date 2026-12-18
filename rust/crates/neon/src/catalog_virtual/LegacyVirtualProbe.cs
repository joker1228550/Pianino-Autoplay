// Isolated reference-lab helper, compiled alongside the verified 3.18.7 source.
// No WinForms startup, HTTP, playback, profile initialization or user data.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class LegacyVirtualProbe
{
    private static string Hex(byte[] bytes)
    {
        return BitConverter.ToString(bytes).Replace("-", "").ToLowerInvariant();
    }

    private static string Hash(byte[] bytes)
    {
        using (SHA256 hash = SHA256.Create()) return Hex(hash.ComputeHash(bytes));
    }

    private static string Text(string value)
    {
        if (value == "-") return null;
        if (value.Length % 2 != 0) throw new InvalidDataException("Invalid fixture hex");
        byte[] bytes = new byte[value.Length / 2];
        for (int i = 0; i < bytes.Length; i++)
            bytes[i] = byte.Parse(value.Substring(i * 2, 2), NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return new UTF8Encoding(false, true).GetString(bytes);
    }

    private static int? Number(string value)
    {
        return value == "-" ? (int?)null : int.Parse(value, CultureInfo.InvariantCulture);
    }

    public static void Run(string input, string output, string url)
    {
        if (File.Exists(output)) throw new InvalidDataException("Oracle output already exists");
        byte[] original = File.ReadAllBytes(input);
        DateTime before = File.GetLastWriteTimeUtc(input);
        string[] lines = new UTF8Encoding(false, true).GetString(original).TrimEnd('\n').Split('\n');
        if (lines.Length != 25 || lines[0] != "id\traw_hex\tdifficulty_hex\tduration_ms\ttempo")
            throw new InvalidDataException("Unexpected oracle corpus");
        var results = new List<object>();
        foreach (string line in lines.Skip(1))
        {
            string[] row = line.Split('\t');
            if (row.Length != 5) throw new InvalidDataException("Invalid oracle row");
            string raw = Text(row[1]), difficulty = Text(row[2]);
            int? duration = Number(row[3]), tempo = Number(row[4]);
            ConversionStats stats;
            string notation = VirtualPianoImporter.ConvertNotation(raw, out stats, CancellationToken.None);
            if (stats.NormalSpeedEventCount + stats.FastSpeedEventCount == 0)
                throw new InvalidDataException("Corpus must contain playable notes");
            int normal, fast, bpm;
            string source;
            bool applied;
            if (!duration.HasValue && tempo.HasValue && tempo.Value > 0 && tempo.Value < 2000)
            {
                // Exercise the actual ImportFromHtml TEMPO branch, rather
                // than duplicating its arithmetic in the test oracle.
                string html = "<html><h1>Fixture</h1><div id=\"tempo\">" + tempo.Value.ToString(CultureInfo.InvariantCulture)
                    + "</div><div id=\"sheet-content\"><p class=\"wp-block-paragraph\">"
                    + WebUtility.HtmlEncode(raw) + "</p></div></html>";
                VirtualPianoImportResult imported = VirtualPianoImporter.ImportFromHtml(html, url);
                if (imported.ConvertedNotation != notation)
                    throw new InvalidDataException("TEMPO oracle extraction changed the raw notation");
                normal = imported.SuggestedNormalDelayMs;
                fast = imported.SuggestedFastDelayMs;
                bpm = imported.SuggestedBpm;
                source = imported.SuggestedDelaySource;
                applied = imported.SpeedSuggestionApplied;
            }
            else
            {
                applied = VirtualPianoImporter.TryGetSuggestedDelays(difficulty, duration, stats,
                    out normal, out fast, out bpm, out source);
            }
            // No-metadata behavior is intentionally isolated from ambient
            // settings: compare the documented portable defaults explicitly.
            int executableNormal = applied ? normal : 200;
            int executableFast = applied ? fast : 100;
            results.Add(new {
                id = row[0], raw_hex = row[1], difficulty_hex = row[2],
                duration_ms = duration, tempo = tempo,
                notation_hex = Hex(Encoding.UTF8.GetBytes(notation)),
                chords = stats.ChordCount, fast_groups = stats.FastGroupCount,
                pauses = stats.PauseCount, skipped = stats.SkippedCharacterCount,
                normal_events = stats.NormalSpeedEventCount, fast_events = stats.FastSpeedEventCount,
                pause_weight_bits = ((ulong)BitConverter.DoubleToInt64Bits(stats.PauseWeight)).ToString("x16", CultureInfo.InvariantCulture),
                speed_suggestion_applied = applied,
                normal_ms = executableNormal, fast_ms = executableFast, bpm = bpm,
                short_ms = Math.Max(1, (int)Math.Round(executableNormal * 0.75)),
                long_ms = Math.Max(1, (int)Math.Round(executableNormal * 1.75)),
                extended_ms = Math.Max(1, (int)Math.Round(executableNormal * 3.0)),
                delay_source_hex = applied ? Hex(Encoding.UTF8.GetBytes(source)) : ""
            });
        }
        if (!original.SequenceEqual(File.ReadAllBytes(input)) || before != File.GetLastWriteTimeUtc(input))
            throw new InvalidDataException("Oracle changed its input");
        string receipt = new JavaScriptSerializer().Serialize(new {
            schema = "pianino.catalog-virtual.legacy.v1",
            source_sha256 = "c532d06d5f07f67c7e2acb12cfc981e9b4db9726257a1e2e741f81dc40d451e5",
            input_sha256 = Hash(original),
            probe_sha256 = Hash(File.ReadAllBytes(Assembly.GetExecutingAssembly().Location)),
            cases = results, source_unchanged = true, default_normal_ms = 200, default_fast_ms = 100,
            live_network = false, physical_audio = false, physical_input = false
        });
        File.WriteAllText(output, receipt + "\n", new UTF8Encoding(false));
        Console.WriteLine("CATALOG_VIRTUAL_LEGACY_PASS cases=" + results.Count);
    }
}
