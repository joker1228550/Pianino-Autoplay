using System;
using System.Collections.Generic;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>The shared 61-note piano profile. Characters use the engine's native notation.</summary>
    public static class PianoKeyboardLayout
    {
        public const string WhiteKeys = "1234567890qwertyuiopasdfghjklzxcvbnm";
        public const int BaseMidiNote = 36;
        public const int LowestMidiNote = BaseMidiNote;
        public const int HighestMidiNote = 96;
        private const string DigitKeys = "1234567890";
        private const string ShiftedDigitCharacters = "!\"#¤%&/()=";
        private static readonly int[] NaturalSemitones = { 0, 2, 4, 5, 7, 9, 11 };
        private static readonly Dictionary<int, char> PitchToCharacter = BuildMap();

        public static bool HasBlackKeyAfter(int whiteKeyIndex)
        {
            if (whiteKeyIndex < 0 || whiteKeyIndex >= WhiteKeys.Length - 1)
                return false;
            int position = whiteKeyIndex % 7;
            return position != 2 && position != 6;
        }

        public static int GetMidiNote(int whiteKeyIndex, bool isHigh)
        {
            if (whiteKeyIndex < 0 || whiteKeyIndex >= WhiteKeys.Length)
                throw new ArgumentOutOfRangeException(nameof(whiteKeyIndex));
            int note = BaseMidiNote + whiteKeyIndex / 7 * 12 + NaturalSemitones[whiteKeyIndex % 7];
            // Legacy sheets can contain a shifted natural without a drawn black key. Its
            // enharmonic pitch is still usable for preview; the final C never exceeds the profile.
            return Math.Min(HighestMidiNote, note + (isHigh ? 1 : 0));
        }

        public static bool TryGetCharacter(int midiNote, out char character)
        {
            return PitchToCharacter.TryGetValue(midiNote, out character);
        }

        public static bool TryGetMidiNote(char character, out int midiNote)
        {
            foreach (KeyValuePair<int, char> entry in PitchToCharacter)
            {
                if (entry.Value == character)
                {
                    midiNote = entry.Key;
                    return true;
                }
            }
            midiNote = 0;
            return false;
        }

        public static char GetHighCharacter(char whiteCharacter)
        {
            int digit = DigitKeys.IndexOf(whiteCharacter);
            return digit >= 0 ? ShiftedDigitCharacters[digit] : char.ToUpperInvariant(whiteCharacter);
        }

        private static Dictionary<int, char> BuildMap()
        {
            Dictionary<int, char> result = new Dictionary<int, char>();
            for (int i = 0; i < WhiteKeys.Length; i++)
            {
                int pitch = GetMidiNote(i, false);
                result.Add(pitch, WhiteKeys[i]);
                if (HasBlackKeyAfter(i))
                    result.Add(pitch + 1, GetHighCharacter(WhiteKeys[i]));
            }
            return result;
        }
    }
}
