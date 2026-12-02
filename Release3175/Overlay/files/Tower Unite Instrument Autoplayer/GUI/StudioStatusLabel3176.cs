using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // A fixed status row belongs to its parent's layout. Label also remembers
    // an explicitly requested size: without keeping that size in sync, its
    // TextChanged handler briefly restores the designer/constructor dimensions
    // before docking puts the label back, even when AutoSize is false.
    internal sealed class StudioStatusLabel3176 : Label
    {
        protected override void SetBoundsCore(int x, int y, int width, int height, BoundsSpecified specified)
        {
            if (!AutoSize && Dock == DockStyle.Fill)
                specified |= BoundsSpecified.Size;
            base.SetBoundsCore(x, y, width, height, specified);
        }
    }
}
