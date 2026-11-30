using System.IO;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal static class StudioExportLocation3174
    {
        internal static string DefaultDirectory
        {
            get
            {
                string path = WorkspaceStorage.Current.Exports;
                Directory.CreateDirectory(path);
                return path;
            }
        }
    }
}
