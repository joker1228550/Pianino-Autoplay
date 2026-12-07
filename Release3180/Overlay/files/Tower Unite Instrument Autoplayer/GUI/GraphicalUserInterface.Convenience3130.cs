using System;
using System.Drawing;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private UserFacingIssue3130 studioIssue3130;
        private StudioCollapsibleRow3130 studioIssueActions3130;
        private Button studioIssueRecovery3130;
        private Button studioIssueDiagnostics3174;
        private readonly Button monitorIssueDetails3130 = new StudioButton { Name = "MonitorIssueDetails3130", Text = "Подробности", Enabled = false };
        private readonly Button monitorAudioSettings3130 = new StudioButton { Name = "MonitorAudioSettings3130", Text = "Настроить звук" };

        private static void SetAbsoluteRowHeight3130(TableLayoutPanel table, int row, float height)
        {
            height = Math.Max(0, height);
            if (Math.Abs(table.RowStyles[row].Height - height) > .1f) table.RowStyles[row].Height = height;
        }

        private Control CreateStudioIssueActions3130()
        {
            if (studioIssueActions3130 != null) return studioIssueActions3130;
            studioIssueRecovery3130 = new StudioButton { Name = "StudioIssueRecovery3130", Text = "Подробности ошибки" };
            studioIssueRecovery3130.Click += async (s, e) =>
            {
                var issue = studioIssue3130;
                if (issue == null || isClosing || IsDisposed) return;
                try
                {
                    if ((issue.Actions & UserFacingIssueActions3130.SelectGame) != 0)
                    { if (!IsDocumentBusy()) await ChooseKeyboardTargetAsync(); }
                    else if ((issue.Actions & UserFacingIssueActions3130.AudioSettings) != 0) OpenSettingsSection311("preview");
                    else if ((issue.Actions & UserFacingIssueActions3130.OpenStorage) != 0) await OpenDiagnosticsAsync();
                    else if ((issue.Actions & UserFacingIssueActions3130.SelectFile) != 0)
                    { if (!IsDocumentBusy()) await ChooseCompositionFile3180Async(); }
                    else ShowConvenienceIssue3130("Студия и библиотека", issue);
                }
                catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus(error.Message, true); }
            };
            var diagnostic = studioIssueDiagnostics3174 = new StudioButton { Name = "StudioIssueDiagnostics3130", Text = DiagnosticHubCaption3174 + "…" };
            diagnostic.Click += async (s, e) => await OpenDiagnosticsAsync();
            studioIssueActions3130 = new StudioCollapsibleRow3130(Row(studioIssueRecovery3130, diagnostic))
            { Name = "StudioIssueActions3130" };
            RefreshStudioIssueActions3130();
            return studioIssueActions3130;
        }

        private void RefreshStudioIssueActions3130()
        {
            if (studioIssueActions3130 == null || IsDisposed) return;
            studioIssueActions3130.Expanded = studioIssue3130 != null;
            if (studioIssue3130 == null) return;
            var actions = studioIssue3130.Actions;
            string caption = (actions & UserFacingIssueActions3130.SelectGame) != 0 ? "Выбрать игру"
                : (actions & UserFacingIssueActions3130.AudioSettings) != 0 ? "Настроить звук"
                : (actions & UserFacingIssueActions3130.OpenStorage) != 0 ? DiagnosticHubCaption3174
                : (actions & UserFacingIssueActions3130.SelectFile) != 0 ? "Выбрать файл"
                : "Подробности ошибки";
            if (studioIssueRecovery3130.Text != caption) studioIssueRecovery3130.Text = caption;
            studioIssueDiagnostics3174.Visible = (actions & UserFacingIssueActions3130.OpenStorage) == 0;
            studioIssueRecovery3130.Enabled = !isClosing && (!IsDocumentBusy()
                || (actions & (UserFacingIssueActions3130.SelectGame | UserFacingIssueActions3130.SelectFile)) == 0);
        }

        private Control CreateMonitorIssueActions3130()
        {
            monitorAudioSettings3130.Click += (s, e) => OpenSettingsSection311("preview");
            monitorIssueDetails3130.Click += (s, e) =>
            { if (previewIssue3130 != null) ShowConvenienceIssue3130("Прослушивание", previewIssue3130); };
            var row = Row(monitorAudioSettings3130, monitorIssueDetails3130);
            row.Name = "MonitorIssueActions3130"; return row;
        }
    }
}
