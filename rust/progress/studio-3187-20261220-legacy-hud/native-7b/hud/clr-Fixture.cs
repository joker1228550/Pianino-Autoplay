
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal sealed class SettingVector {
    public string name, origin, file;
    public PianoManualOverlaySettings31710 value;
}
internal static class LegacyHudFixture {
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 65536 };
    static void Write(string root, string name, object value) {
        File.WriteAllText(Path.Combine(root, name), Json.Serialize(value), new UTF8Encoding(true));
    }
    static SettingVector Loaded(string root, string name, string file) {
        return new SettingVector { name = name, origin = "original-Load", file = file,
            value = PianoManualOverlaySettings31710.Load(Path.Combine(root, file)) };
    }
    static int[] Bounds(Rectangle r) { return new [] { r.X, r.Y, r.Width, r.Height }; }
    static object Range(string name, int[] pitches) {
        var r = PianoManualOverlayRange31710.ForPitches(pitches);
        return new { name = name, pitches = pitches, first_white = r.FirstWhite,
            white_count = r.WhiteCount, width_factor = r.WidthFactor };
    }
    static int Main(string[] args) {
        if (args.Length != 1) return 2;
        string root = args[0];
        var input = new PianoManualOverlaySettings31710 {
            Version = 2, Enabled = true, AllKeys = false, CenterX = .51, Top = .23,
            Width = .62, Height = .58, Scale = 1.125, Opacity = .375, LookAheadMs = 5250
        };
        Write(root, "hud-import.json", input);
        Write(root, "hud-default.json", new PianoManualOverlaySettings31710());
        Write(root, "hud-versionless-factory.json", new {
            Enabled = true, AllKeys = false, CenterX = .45, Top = .085,
            Width = .45, Height = .36, Scale = 1.0, Opacity = .9, LookAheadMs = 4000.0
        });
        Write(root, "hud-versionless-custom.json", new {
            Enabled = false, AllKeys = true, CenterX = .51, Top = .23,
            Width = .62, Height = .58, Scale = 1.125, Opacity = .375, LookAheadMs = 5250.0
        });
        Write(root, "hud-clamp-low.json", new PianoManualOverlaySettings31710 {
            Enabled = false, AllKeys = false, CenterX = -1, Top = -1,
            Width = 0, Height = 0, Scale = 0, Opacity = 0, LookAheadMs = 0
        });
        Write(root, "hud-clamp-high.json", new PianoManualOverlaySettings31710 {
            Enabled = true, AllKeys = true, CenterX = 9, Top = 9,
            Width = 9, Height = 9, Scale = 9, Opacity = 9, LookAheadMs = 90000
        });
        File.WriteAllText(Path.Combine(root, "hud-invalid.json"), "{invalid", new UTF8Encoding(true));
        var settings = new List<SettingVector> {
            Loaded(root, "default", "hud-default.json"),
            Loaded(root, "import", "hud-import.json"),
            Loaded(root, "versionless-factory", "hud-versionless-factory.json"),
            Loaded(root, "versionless-custom", "hud-versionless-custom.json"),
            Loaded(root, "clamp-low", "hud-clamp-low.json"),
            Loaded(root, "clamp-high", "hud-clamp-high.json"),
            new SettingVector { name = "nonfinite", origin = "original-ValidatedCopy", file = null,
                value = new PianoManualOverlaySettings31710 {
                    CenterX = Double.NaN, Top = Double.PositiveInfinity, Width = Double.NegativeInfinity,
                    Height = Double.NaN, Scale = Double.NaN, Opacity = Double.NaN, LookAheadMs = Double.NaN
                }.ValidatedCopy() },
            Loaded(root, "invalid-json", "hud-invalid.json"),
            Loaded(root, "missing-file", "hud-missing.json")
        };
        var viewports = new [] { new Rectangle(0, 0, 880, 520), new Rectangle(0, 0, 1673, 940),
            new Rectangle(-1920, -1080, 1920, 1080) };
        var ranges = new [] { PianoManualOverlayRange31710.Reference, PianoManualOverlayRange31710.Complete };
        var bounds = new List<object>();
        foreach (var setting in settings) foreach (var viewport in viewports) foreach (var range in ranges) {
            var placed = PianoManualOverlayLayout31710.Place(viewport, setting.value, range);
            bounds.Add(new { setting = setting.name, viewport = Bounds(viewport), first_white = range.FirstWhite,
                white_count = range.WhiteCount, width_factor = range.WidthFactor, bounds = Bounds(placed),
                readable = PianoManualOverlayLayout31710.IsReadable(placed, range) });
        }
        var rangeValues = new [] {
            Range("empty", new int[0]), Range("middle", new [] { 60, 64 }),
            Range("complete", new [] { 36, 96 }), Range("upper", new [] { 84, 94 }),
            Range("black", new [] { 37, 39, 61 }), Range("middle-reordered", new [] { 64, 60, 64, 60 })
        };
        int rejected = 0;
        foreach (int pitch in new [] { 35, 97 }) {
            try { PianoManualOverlayRange31710.ForPitches(new [] { pitch }); }
            catch (InvalidOperationException) { rejected++; }
        }
        if (rejected != 2 || File.Exists(Path.Combine(root, "hud-missing.json"))) return 1;
        Write(root, "vectors.json", new {
            schema = "pianino.legacy-hud.clr-vectors.v1", settings = settings,
            bounds = bounds, ranges = rangeValues, invalid_pitch_rejections = rejected,
            original_load = true, original_placement = true, original_pitch_range = true,
            hardware = false, original_application_started = false
        });
        Console.WriteLine("original_hud_settings=" + settings.Count + ";bounds=" + bounds.Count
            + ";ranges=" + rangeValues.Length + ";invalid_pitch_rejections=" + rejected);
        return 0;
    }
}
