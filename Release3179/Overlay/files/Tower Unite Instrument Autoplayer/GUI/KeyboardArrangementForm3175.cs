using System;
using System.Drawing;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class KeyboardArrangementForm3175 : DarkUI.Forms.DarkForm
    {
        private readonly SongDocument original;
        private readonly KeyboardArrangementResult3175 variant;
        private readonly Func<ILocalPreviewSession> previewFactory;
        private readonly CancellationToken lifetime;
        private readonly Label status;
        private readonly Button stop;
        private CancellationTokenSource previewCancellation;
        private CancellationTokenRegistration lifetimeRegistration;
        private Task previewTask = Task.FromResult(0);
        private int request;
        private int ownerCancelled;
        private bool closing, canClose;
        internal Task PreviewTask { get { return previewTask; } }

        internal KeyboardArrangementForm3175(SongDocument original, KeyboardArrangementResult3175 variant,
            Func<ILocalPreviewSession> previewFactory, CancellationToken cancellation)
        {
            this.original = original ?? throw new ArgumentNullException(nameof(original));
            this.variant = variant ?? throw new ArgumentNullException(nameof(variant));
            this.previewFactory = previewFactory ?? throw new ArgumentNullException(nameof(previewFactory));
            lifetime = cancellation;
            Name = "KeyboardArrangementForm3175"; Text = "Подготовить клавиатурную партию";
            StartPosition = FormStartPosition.CenterParent; ShowInTaskbar = MinimizeBox = false;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            MinimumSize = new Size(560, 420); ClientSize = new Size(740, 510);
            var actions = new FlowLayoutPanel { Name = "KeyboardArrangementActions3175", Dock = DockStyle.Bottom,
                AutoSize = true, WrapContents = true, FlowDirection = FlowDirection.RightToLeft, Padding = new Padding(12) };
            var keep = Button("Оставить текущую", "KeyboardArrangementKeep3175");
            var apply = Button("Применить вариант", "KeyboardArrangementApply3175");
            apply.Enabled = !variant.Analysis.IsOverloaded;
            actions.Controls.Add(keep); actions.Controls.Add(apply);
            var scroll = new Panel { Name = "KeyboardArrangementScroll3175", Dock = DockStyle.Fill,
                AutoScroll = true, Padding = new Padding(16) };
            var body = new TableLayoutPanel { Name = "KeyboardArrangementBody3175", Dock = DockStyle.Top,
                AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, RowCount = 5 };
            body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            var explanation = Wrap("Изменится только клавиатурная партия. Исходный MIDI сохранится."
                + (variant.ShiftedAttacks > 0 || variant.MergedAttacks > variant.MergedSustainedUnisons
                    ? " Почти одновременные ноты выровнены в пределах 10 мс исходного темпа; одинаковые повторы объединены." : "")
                + (variant.MergedSustainedUnisons > 0 ? " Наложения одной длинной ноты в пределах 60 мс объединены: в игре они звучат как лишние повторы." : "")
                + (variant.AddedSustainAttacks > 0 ? " Длинные ноты будут повторяться по ритму не чаще одного раза в 2 секунды. Перед окончанием ноты оставлен запас на затухание игрового звука; плотные места пропускаются." : "")
                + (variant.RemovedSustainAttacks > 0 ? " Прежние дополнительные повторы пересчитаны. Исходные нажатия сохранены." : "")
                + (variant.TempoChanged ? " Чтобы остальные нажатия успевали, предложен более медленный темп. Он изменится только после применения." : ""));
            explanation.Name = "KeyboardArrangementExplanation3175";
            var changes = Wrap(string.Format("Нажатий: было {0}, станет {1}. Объединено повторов: {2}. "
                + "Максимальный сдвиг начала разных нот при исходном темпе: {3:0.##} мс. Все разные ноты каждого аккорда сохранены.",
                variant.OriginalNoteCount, variant.ResultNoteCount, variant.MergedAttacks, variant.MaximumShiftMs));
            if (variant.AddedSustainAttacks > 0) changes.Text += " Добавлено редких повторов длинных нот: " + variant.AddedSustainAttacks + ". Исходный MIDI сохранён.";
            if (variant.RemovedSustainAttacks > 0) changes.Text += " Убрано прежних дополнительных нажатий: " + variant.RemovedSustainAttacks + ".";
            if (variant.SustainOmittedForCapacity) changes.Text += " Дополнительные повторы пропущены: они перегрузили бы отправку нот.";
            changes.Name = "KeyboardArrangementChanges3175";
            var timing = Wrap(string.Format("{0}Вариант: темп {1:0.##}%; нажатие {2} мс; промежуток перед повтором {3} мс. {4}",
                variant.TempoChanged ? string.Format("Текущий темп {0:0.##}%. ", variant.OriginalTempoPercent) : "",
                variant.Analysis.EffectiveTempoPercent, variant.Analysis.HoldMs, variant.Analysis.KeyGapMs,
                variant.Analysis.IsOverloaded ? "Партия пока не помещается в эти настройки. Применение недоступно."
                    : "Расчёт отправки пройден. Приём нот самой игрой ещё нужно проверить."));
            timing.Name = "KeyboardArrangementTiming3175";
            var listen = new FlowLayoutPanel { Name = "KeyboardArrangementPreview3175", Dock = DockStyle.Top,
                AutoSize = true, WrapContents = true, Margin = new Padding(0, 8, 0, 8) };
            var before = Button("Слушать текущую", "KeyboardArrangementListenBefore3175");
            var after = Button("Слушать вариант", "KeyboardArrangementListenAfter3175");
            stop = Button("Стоп", "KeyboardArrangementStop3175"); stop.Enabled = false;
            listen.Controls.Add(before); listen.Controls.Add(after); listen.Controls.Add(stop);
            status = Wrap("Можно сравнить звучание перед применением. Исходный MIDI останется в студии; прежняя клавиатурная партия сохранится в истории.");
            status.Name = "KeyboardArrangementStatus3175";
            Control[] rows = { explanation, changes, timing, listen, status };
            for (int i = 0; i < rows.Length; i++) { body.RowStyles.Add(new RowStyle(SizeType.AutoSize)); body.Controls.Add(rows[i], 0, i); }
            scroll.Controls.Add(body); Controls.Add(scroll); Controls.Add(actions);
            Action wrap = () =>
            {
                int width = Math.Max(180, scroll.ClientSize.Width - scroll.Padding.Horizontal - SystemInformation.VerticalScrollBarWidth - 8);
                body.MaximumSize = new Size(width, 0); body.Width = width;
                foreach (var label in new[] { explanation, changes, timing, status }) label.MaximumSize = new Size(width, 0);
            };
            scroll.SizeChanged += (sender, args) => wrap(); Shown += (sender, args) => wrap();
            before.Click += async (sender, args) => await StartPreviewAsync(false);
            after.Click += async (sender, args) => await StartPreviewAsync(true);
            stop.Click += async (sender, args) => { ++request; await StopPreviewAsync(); };
            keep.Click += async (sender, args) => await FinishAsync(DialogResult.Cancel);
            apply.Click += async (sender, args) => await FinishAsync(DialogResult.OK);
            FormClosing += async (sender, args) =>
            { if (!canClose) { args.Cancel = true; await FinishAsync(DialogResult.Cancel); } };
            Shown += async (sender, args) =>
            { if (Volatile.Read(ref ownerCancelled) != 0) await FinishAsync(DialogResult.Cancel); };
            StudioTheme.Apply(this); StudioTheme.Primary(apply);
            // Preparation owns the modal dialog as well as its optional preview.
            // Cancellation may arrive before a handle exists or from a worker;
            // never leave an idle ShowDialog waiting after its owner has retired.
            lifetimeRegistration = lifetime.Register(() =>
            {
                Interlocked.Exchange(ref ownerCancelled, 1);
                if (!IsHandleCreated || IsDisposed) return;
                try { BeginInvoke((Action)(async () => { if (!IsDisposed) await FinishAsync(DialogResult.Cancel); })); }
                catch (InvalidOperationException) { /* Closing/disposal won the handle race. */ }
            });
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) lifetimeRegistration.Dispose();
            base.Dispose(disposing);
        }

        private async Task StartPreviewAsync(bool useVariant)
        {
            if (closing) return;
            int accepted = ++request;
            await StopPreviewAsync();
            if (closing || accepted != request || lifetime.IsCancellationRequested) return;
            var owner = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
            previewCancellation = owner; stop.Enabled = true;
            previewTask = RunPreviewAsync(useVariant, owner);
            await previewTask;
        }
        private async Task RunPreviewAsync(bool useVariant, CancellationTokenSource owner)
        {
            try
            {
                await Task.Yield();
                var prepared = await Task.Run(() => SongDocumentCodec.Prepare(useVariant ? variant.Prepared.Document : original), owner.Token);
                owner.Token.ThrowIfCancellationRequested();
                using (var session = previewFactory() ?? throw new InvalidOperationException("Предпросмотр не открылся."))
                {
                    status.Text = useVariant ? "Прослушивается подготовленная клавиатурная партия." : "Прослушивается текущая клавиатурная партия.";
                    await session.PlayAsync(prepared, owner.Token);
                }
                if (!closing) status.Text = "Прослушивание завершено. Выберите вариант или оставьте текущую партию.";
            }
            catch (OperationCanceledException) { if (!closing) status.Text = "Прослушивание остановлено."; }
            catch (Exception error) { if (!closing) status.Text = "Не удалось прослушать: " + error.Message; }
            finally
            {
                if (ReferenceEquals(previewCancellation, owner)) { previewCancellation = null; if (!IsDisposed) stop.Enabled = false; }
                owner.Dispose();
            }
        }
        private async Task StopPreviewAsync()
        {
            var owner = previewCancellation; Task running = previewTask;
            if (owner != null) { try { owner.Cancel(); } catch (ObjectDisposedException) { } }
            await running;
        }
        private async Task FinishAsync(DialogResult result)
        {
            if (closing) return;
            closing = true; ++request;
            await StopPreviewAsync();
            canClose = true; DialogResult = result; Close();
        }
        private static Label Wrap(string text)
        { return new Label { AutoSize = true, Dock = DockStyle.Top, Text = text, Margin = new Padding(0, 0, 0, 12) }; }
        private static Button Button(string caption, string name)
        { return new StudioButton { Name = name, Text = caption, WrapCaption = true, AutoSize = true, MinimumSize = new Size(125, 40) }; }
    }
}
