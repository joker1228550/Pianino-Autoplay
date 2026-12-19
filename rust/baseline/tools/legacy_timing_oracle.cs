// Test-only CLR harness. Python inserts the three original GUI methods verbatim
// at LEGACY_METHODS after verifying their historical source hash. No app/UI runs.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

internal sealed class Delay { public char Character; public int Time; }
internal sealed class Scalar {
    public decimal Value;
    public decimal Minimum = 1;
    public decimal Maximum = 3600000;
}
internal sealed class Toggle { public bool Checked; }
internal sealed class Player {
    public readonly List<Delay> Delays = new List<Delay>();
    public bool CheckDelayExists(char character) { return Delays.Exists(d => d.Character == character); }
    public void ChangeDelay(char character, int milliseconds) { Delays.Find(d => d.Character == character).Time = milliseconds; }
}
internal static class VirtualPianoImporter {
    /* LEGACY_CONSTANTS */
}
internal sealed class LegacyTimingOracle {
    private readonly Scalar NormalDelayBox = new Scalar();
    private readonly Scalar FastDelayBox = new Scalar();
    private readonly Toggle ApplyTempoToCustomizationCheckBox = new Toggle();
    private readonly Player Autoplayer = new Player();
    private readonly HashSet<char> manuallyCustomizedPauseChars = new HashSet<char>();
    private void UpdateDelayListBox() { }
    private void RefreshNotationRules() { }

    /* LEGACY_METHODS */

    private string DelayValue(char character) {
        Delay value = Autoplayer.Delays.Find(d => d.Character == character);
        return value == null ? "-" : value.Time.ToString(CultureInfo.InvariantCulture);
    }
    public static int Main(string[] args) {
        if (args.Length != 2) throw new ArgumentException("input TSV and new output TSV required");
        string[] lines = File.ReadAllLines(args[0]);
        if (lines.Length != 217 || lines[0] != "id\tdirection\tmode\tnormal_before\tfast_before\tpause_before\tmanual_before\tstandard_present\tnormal_after\tfast_after\tshort_ms\tlong_ms\textended_ms\tspace_ms\tat_ms\tmanual_chars")
            throw new InvalidDataException("Unexpected bounded oracle corpus");
        using (FileStream file = new FileStream(args[1], FileMode.CreateNew, FileAccess.Write))
        using (StreamWriter output = new StreamWriter(file, new UTF8Encoding(false))) {
            output.NewLine = "\n";
            output.WriteLine(lines[0]);
            for (int i = 1; i < lines.Length; ++i) {
                string[] cells = lines[i].Split('\t');
                if (cells.Length != 16 || cells[0] != (i - 1).ToString(CultureInfo.InvariantCulture)) throw new InvalidDataException("Invalid vector");
                LegacyTimingOracle model = new LegacyTimingOracle();
                model.NormalDelayBox.Value = Decimal.Parse(cells[3], CultureInfo.InvariantCulture);
                model.FastDelayBox.Value = Decimal.Parse(cells[4], CultureInfo.InvariantCulture);
                int pause = Int32.Parse(cells[5], CultureInfo.InvariantCulture);
                bool manual = cells[6] == "1", present = cells[7] == "1";
                foreach (char key in new[] { ' ', ',', ':', ';', '@' }) {
                    if (!present && key != ' ' && key != '@') continue;
                    model.Autoplayer.Delays.Add(new Delay { Character = key, Time = pause });
                    if (manual) model.manuallyCustomizedPauseChars.Add(key);
                }
                double factor;
                if (cells[1] == "slower") factor = 1.1;
                else if (cells[1] == "faster") factor = 1.0 / 1.1;
                else throw new InvalidDataException("Unknown direction");
                if (cells[2] == "pauses") model.NudgeCustomDelaysOnly(factor);
                else if (cells[2] == "all" || cells[2] == "plain") {
                    model.ApplyTempoToCustomizationCheckBox.Checked = cells[2] == "all";
                    model.NudgeTempo(factor);
                } else throw new InvalidDataException("Unknown mode");
                string[] result = new[] {
                    model.NormalDelayBox.Value.ToString(CultureInfo.InvariantCulture),
                    model.FastDelayBox.Value.ToString(CultureInfo.InvariantCulture),
                    model.DelayValue(';'), model.DelayValue(':'), model.DelayValue(','),
                    model.DelayValue(' '), model.DelayValue('@'),
                    String.Join(",", model.manuallyCustomizedPauseChars.OrderBy(c => c).Select(c => ((int)c).ToString("x4", CultureInfo.InvariantCulture)).ToArray())
                };
                output.WriteLine(String.Join("\t", cells.Take(8).Concat(result).ToArray()));
            }
        }
        Console.WriteLine("LEGACY_TIMING_CLR_EXPORT 216 cases");
        return 0;
    }
}
