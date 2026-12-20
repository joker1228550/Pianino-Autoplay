using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class PreviewAudioPreferences
    {
        public int SchemaVersion { get; set; } = 1;
        public string DeviceKey { get; set; } = "";
        public string DeviceName { get; set; } = "Устройство Windows по умолчанию";
        public int VolumePercent { get; set; } = 65;
        internal PreviewAudioPreferences Clone() { return (PreviewAudioPreferences)MemberwiseClone(); }
    }

    /// <summary>One profile-owned file; never persist a transient Windows waveOut index.</summary>
    internal sealed class PreviewAudioPreferencesStore
    {
        private readonly string path;
        internal PreviewAudioPreferencesStore(string directory) { path = Path.Combine(directory, "preview-audio.json"); }
        internal static PreviewAudioPreferencesStore Current { get { return new PreviewAudioPreferencesStore(WorkspaceStorage.Current.Settings); } }
        internal PreviewAudioPreferences Load(out string warning)
        {
            warning = null;
            if (!File.Exists(path)) return new PreviewAudioPreferences();
            try
            {
                var value = UpdatePackageService.ReadJsonFile<PreviewAudioPreferences>(path);
                Validate(value);
                return value;
            }
            catch (Exception error) when (error is IOException || error is InvalidDataException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException)
            {
                warning = "Настройки звука не прочитаны: " + error.Message + " Используется выход Windows по умолчанию.";
                return new PreviewAudioPreferences();
            }
        }
        internal void Save(PreviewAudioPreferences value)
        {
            Validate(value);
            UpdatePackageService.AssertNoReparseAncestors(path);
            if (File.Exists(path))
            {
                PreviewAudioPreferences existing = null;
                try { existing = UpdatePackageService.ReadJsonFile<PreviewAudioPreferences>(path); }
                catch (Exception error) when (error is ArgumentException || error is InvalidOperationException || error is InvalidDataException)
                {
                    // Preserve malformed preferences before an explicitly requested replacement.
                    string backup = path + ".invalid.bak";
                    UpdatePackageService.AssertNoReparseAncestors(backup);
                    if (!File.Exists(backup)) File.Copy(path, backup, false);
                }
                if (existing != null && existing.SchemaVersion > 1)
                    throw new InvalidDataException("Настройки звука созданы более новой версией. Исходный файл сохранён.");
            }
            UpdatePackageService.WriteJsonAtomic(path, value.Clone());
        }
        internal static void Validate(PreviewAudioPreferences value)
        {
            if (value == null || value.SchemaVersion != 1) throw new InvalidDataException("Неподдерживаемая версия настроек звука.");
            if (value.VolumePercent < 0 || value.VolumePercent > 100) throw new InvalidDataException("Громкость должна быть от 0 до 100%.");
            if ((value.DeviceKey ?? "").Length > 4096 || (value.DeviceName ?? "").Length > 512)
                throw new InvalidDataException("Слишком длинное имя аудиоустройства.");
            value.DeviceKey = value.DeviceKey ?? "";
            value.DeviceName = value.DeviceName ?? "";
        }
    }

    internal sealed class PreviewAudioEndpoint
    {
        internal uint Index;
        internal string Key, Name;
        internal bool Available = true;
        public override string ToString() { return Name + (Available ? "" : " — недоступно"); }
    }

    internal static class PreviewAudioDeviceCatalog
    {
        internal static PreviewAudioEndpoint DefaultEndpoint()
        { return new PreviewAudioEndpoint { Index = uint.MaxValue, Key = "", Name = "Устройство Windows по умолчанию" }; }

        internal static List<PreviewAudioEndpoint> Enumerate()
        {
            var devices = new List<PreviewAudioEndpoint> { DefaultEndpoint() };
            if (Environment.OSVersion.Platform != PlatformID.Win32NT) return devices;
            uint count = Math.Min(Native.waveOutGetNumDevs(), 512u);
            for (uint index = 0; index < count; index++)
            {
                Native.Capabilities caps;
                if (Native.waveOutGetDevCapsW(new UIntPtr(index), out caps, (uint)Marshal.SizeOf(typeof(Native.Capabilities))) != 0) continue;
                string name = string.IsNullOrWhiteSpace(caps.Name) ? "Аудиовыход " + (index + 1) : caps.Name.Trim();
                string identity = Native.InterfaceName(index);
                // Legacy drivers without an interface are accepted only if their capabilities
                // identify one current device. Never silently choose between equal names.
                string key = string.IsNullOrEmpty(identity) ? "legacy:" + caps.Manufacturer + ":" + caps.Product + ":" + name : "interface:" + identity;
                devices.Add(new PreviewAudioEndpoint { Index = index, Key = key, Name = name });
            }
            foreach (var group in devices.Where(x => x.Index != uint.MaxValue).GroupBy(x => x.Name, StringComparer.OrdinalIgnoreCase).Where(g => g.Count() > 1))
                foreach (var device in group) device.Name += " · выход " + (device.Index + 1);
            return devices;
        }

        internal static uint Resolve(string key, IEnumerable<PreviewAudioEndpoint> endpoints)
        {
            if (string.IsNullOrEmpty(key)) return uint.MaxValue;
            var matches = (endpoints ?? Enumerable.Empty<PreviewAudioEndpoint>())
                .Where(x => x.Available && string.Equals(x.Key, key, StringComparison.OrdinalIgnoreCase)).ToArray();
            if (matches.Length == 1) return matches[0].Index;
            throw new InvalidOperationException(matches.Length == 0
                ? "Выбранный аудиовыход недоступен. Подключите его или выберите другой в «Настройки → Предпросмотр»."
                : "Не удалось однозначно определить аудиовыход. Выберите устройство Windows по умолчанию.");
        }

        internal static class Native
        {
            [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
            internal struct Capabilities
            {
                internal ushort Manufacturer, Product;
                internal uint DriverVersion;
                [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] internal string Name;
                internal uint Formats;
                internal ushort Channels, Reserved;
                internal uint Support;
            }
            [DllImport("winmm.dll", ExactSpelling = true)] internal static extern uint waveOutGetNumDevs();
            [DllImport("winmm.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
            internal static extern uint waveOutGetDevCapsW(UIntPtr device, out Capabilities caps, uint size);
            [DllImport("winmm.dll", ExactSpelling = true)]
            private static extern uint waveOutMessage(IntPtr device, uint message, IntPtr parameter1, UIntPtr parameter2);

            internal static string InterfaceName(uint device)
            {
                // Mmddk.h: DRV_RESERVED=0x0800, QUERYDEVICEINTERFACE=+12, SIZE=+13.
                // https://learn.microsoft.com/windows-hardware/drivers/audio/obtaining-a-device-interface-name
                IntPtr sizePointer = Marshal.AllocHGlobal(4), buffer = IntPtr.Zero;
                try
                {
                    Marshal.WriteInt32(sizePointer, 0);
                    if (waveOutMessage(new IntPtr(device), 0x080D, sizePointer, UIntPtr.Zero) != 0) return null;
                    int size = Marshal.ReadInt32(sizePointer);
                    if (size < 2 || size > 8192 || (size & 1) != 0) return null;
                    buffer = Marshal.AllocHGlobal(size);
                    for (int offset = 0; offset < size; offset += 2) Marshal.WriteInt16(buffer, offset, 0);
                    if (waveOutMessage(new IntPtr(device), 0x080C, buffer, new UIntPtr((uint)size)) != 0) return null;
                    string value = Marshal.PtrToStringUni(buffer, size / 2);
                    int end = value.IndexOf('\0');
                    return end < 0 ? null : value.Substring(0, end);
                }
                finally { if (buffer != IntPtr.Zero) Marshal.FreeHGlobal(buffer); Marshal.FreeHGlobal(sizePointer); }
            }
        }
    }
}
