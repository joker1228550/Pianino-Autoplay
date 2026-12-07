using System;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal static class StudioHotkeyDefaults31710
    {
        internal static void Resolve(string savedStart, string savedStop, string savedPause, int version,
            out Keys start, out Keys stop, out Keys pause)
        {
            if (!Enum.TryParse(savedStart, true, out start) || !IsValid(start)) start = Keys.F2;
            if (!Enum.TryParse(savedStop, true, out stop) || !IsValid(stop)) stop = Keys.F4;
            if (start == stop) { start = Keys.F2; stop = Keys.F4; }
            // Only the historical standard pair is upgraded. Nonstandard user
            // assignments survive, including a deliberate F3 in either field.
            if (version < 1 && start == Keys.F2 && stop == Keys.F3) stop = Keys.F4;
            if (!Enum.TryParse(savedPause, true, out pause) || !IsValid(pause)) pause = Keys.F3;
            if (pause == start || pause == stop)
                for (Keys candidate = Keys.F3; candidate <= Keys.F24; candidate++)
                    if (candidate != start && candidate != stop) { pause = candidate; break; }
        }
        internal static bool IsValid(Keys key)
        {
            return key >= Keys.Back && (int)key < 255 && Enum.IsDefined(typeof(Keys), key) && (key & Keys.Modifiers) == 0
                && key != Keys.ShiftKey && key != Keys.ControlKey && key != Keys.Menu
                && key != Keys.LShiftKey && key != Keys.RShiftKey && key != Keys.LControlKey && key != Keys.RControlKey
                && key != Keys.LMenu && key != Keys.RMenu && key != Keys.LWin && key != Keys.RWin;
        }
    }
}
