//! UI-side metadata channel. All native actions remain in the outer bridge;
//! this state owns only bounded requests, observations and one return client.
use super::*;
use protocol::channel as wire;

pub(crate) struct Channel {
    pub(super) client: wire::Client,
    pub(super) returning: wire::ReturnClient,
    pub(super) page: Option<updates::OwnerRequest>,
    deadline: Option<Instant>,
    failed: bool,
    notice: &'static str,
    progress: Option<(u64, u64)>,
    sent: u64,
    polls: u64,
    terminal: u8,
    refusal: u8,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ChannelView {
    pub configured: bool,
    pub negotiating: bool,
    pub failed: bool,
    pub busy: bool,
    pub cancellable: bool,
    pub returning: bool,
    pub offer: Option<wire::OfferState>,
    pub progress: Option<(u64, u64)>,
    pub notice: &'static str,
    pub epoch: u64,
    pub sent: u64,
}

impl ChannelView {
    pub fn available(self) -> bool {
        !self.busy && matches!(self.offer, Some(wire::OfferState::Available(_)))
    }

    pub fn staged(self) -> bool {
        !self.busy && matches!(self.offer, Some(wire::OfferState::Staged { .. }))
    }

    pub fn caption(self) -> String {
        if self.failed {
            return "Связь с каналом обновлений потеряна.\nУстановка не подтверждена.".into();
        }
        if self.negotiating {
            return "Подтверждаю связь со связанным мастером обновлений…".into();
        }
        if self.busy
            && let Some((received, total)) = self.progress
        {
            return format!(
                "Загружаю проверенный пакет: {} из {} КБ.\n{}",
                received / 1024,
                total / 1024,
                self.notice
            );
        }
        let offer = match self.offer {
            Some(wire::OfferState::Available(offer) | wire::OfferState::Staged { offer, .. }) => {
                Some(offer)
            }
            None => None,
        };
        if let Some(offer) = offer {
            let build: String = offer.build[..4]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            return format!(
                "Проверенное предложение: версия {build} · номер {}.\n{}",
                offer.sequence, self.notice
            );
        }
        format!(
            "Канал обновлений подтверждён связанным мастером.\n{}",
            self.notice
        )
    }
}

impl Channel {
    pub(super) fn new(
        identity: protocol::LaunchIdentity,
        policy: wire::PersistedPolicy,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            client: wire::Client::new(identity, policy).map_err(|_| UNAVAILABLE)?,
            returning: wire::ReturnClient::new(identity).map_err(|_| UNAVAILABLE)?,
            page: None,
            deadline: None,
            failed: false,
            notice: "Проверка ещё не выполнялась.",
            progress: None,
            sent: 0,
            polls: 0,
            terminal: 0,
            refusal: 0,
        })
    }

    pub(super) fn view(&self) -> ChannelView {
        ChannelView {
            configured: self.client.configured() == Some(true) && !self.failed,
            negotiating: self.client.configured().is_none() && !self.failed,
            failed: self.failed,
            busy: self.client.busy(),
            cancellable: self.client.can_cancel(),
            returning: self.client.return_active() || self.client.pending_kind() == 6,
            offer: self.client.offer(),
            progress: self.progress,
            notice: self.notice,
            epoch: self.client.policy().epoch().get(),
            sent: self.sent,
        }
    }

    pub(super) fn fail(&mut self, effects: &mut Vec<Effect>) {
        self.failed = true;
        self.client.disconnect();
        if let Some(returning) = self.returning.client_mut() {
            returning.disconnect();
        }
        self.deadline = None;
        self.notice = UNAVAILABLE;
        if let Some(page) = self.page.take() {
            effects.push(Effect::Finish(page, UNAVAILABLE));
        }
    }

    fn sent(&mut self, frame: wire::MessageFrame) {
        self.sent = self.sent.saturating_add(1);
        let duration = if matches!(
            frame.message,
            wire::Message::Check { .. } | wire::Message::Fetch { .. }
        ) {
            // The acquisition has its own bounded worker deadlines. Cancel is
            // independently acknowledged; the UI thread never waits for it.
            Duration::from_secs(20 * 60)
        } else {
            TIMEOUT
        };
        self.deadline = Some(Instant::now() + duration);
        self.progress = None;
    }
}

impl Bridge {
    pub(super) fn channel_view(&self) -> ChannelView {
        self.channel
            .as_ref()
            .map_or_else(ChannelView::default, Channel::view)
    }

    pub(super) fn send_channel(&mut self, frame: wire::MessageFrame) -> Result<(), &'static str> {
        let raw = wire::Packet::Message(frame)
            .encode()
            .map_err(|_| UNAVAILABLE)?;
        self.enqueue(raw)?;
        self.channel.as_mut().ok_or(UNAVAILABLE)?.sent(frame);
        Ok(())
    }

    pub(super) fn start_channel(
        &mut self,
        request: updates::OwnerRequest,
    ) -> Result<(), &'static str> {
        if self.pending.is_some()
            || self.closing.is_some()
            || self.client.phase() != ClientPhase::Attached
        {
            return Err(crate::updates::Reason::Busy.message());
        }
        let channel = self.channel.as_mut().ok_or(UNAVAILABLE)?;
        let frame = match request.action {
            updates::OwnerAction::Check => channel.client.check(wire::Trigger::Manual),
            updates::OwnerAction::Download => {
                let Some(wire::OfferState::Available(offer)) = channel.client.offer() else {
                    return Err(UNAVAILABLE);
                };
                channel.client.fetch(offer)
            }
            updates::OwnerAction::CancelChannel => channel.client.cancel(),
            updates::OwnerAction::RestartChannel => {
                let Some(wire::OfferState::Staged { offer, .. }) = channel.client.offer() else {
                    return Err(UNAVAILABLE);
                };
                channel.client.prepare_return(offer)
            }
            _ => return Err(UNAVAILABLE),
        }
        .map_err(|_| crate::updates::Reason::Busy.message())?;
        channel.page = Some(request);
        channel.notice = "Ожидаем ответ связанного мастера…";
        self.send_channel(frame)
    }

    pub(super) fn channel_tick(
        &mut self,
        active: Activity,
        effects: &mut Vec<Effect>,
    ) -> Result<(), &'static str> {
        let Some(channel) = self.channel.as_mut() else {
            return Ok(());
        };
        channel.polls = channel.polls.saturating_add(1);
        if channel.failed {
            return Ok(());
        }
        if channel.deadline.is_some_and(|at| Instant::now() >= at) {
            // Closing the retained transport also retires the owner's live
            // worker; a timed-out UI must not silently keep an acquisition.
            return Err(UNAVAILABLE);
        }
        if let Some(policy) = PENDING_POLICY.take() {
            match channel.client.set_policy(policy) {
                Ok(Some(frame)) => {
                    if let Some(page) = channel.page.take() {
                        effects.push(Effect::Finish(
                            page,
                            "Сохранённый режим изменён. Предыдущий запрос отменён.",
                        ));
                    }
                    channel.notice = "Сохранённый режим передан мастеру.";
                    effects.push(Effect::UpdateNotice(None));
                    return self.send_channel(frame);
                }
                Ok(None) => {}
                Err(wire::ClientError::Busy) => PENDING_POLICY.set(Some(policy)),
                Err(_) => return Err(UNAVAILABLE),
            }
        }
        if !self.hello
            || self.pending.is_some()
            || self.closing.is_some()
            || self.client.phase() != ClientPhase::Attached
            || self.client.offer().is_some()
        {
            return Ok(());
        }
        let frame =
            if channel.client.configured().is_none() && channel.client.pending_id().is_none() {
                Some(channel.client.hello().map_err(|_| UNAVAILABLE)?)
            } else {
                channel
                    .client
                    .automatic(active == Activity::Idle)
                    .map_err(|_| UNAVAILABLE)?
            };
        if let Some(frame) = frame {
            channel.notice = "Проверяю обновления в фоне…";
            self.send_channel(frame)?;
        }
        Ok(())
    }

    pub(super) fn receive_channel(
        &mut self,
        raw: &[u8],
        stale: bool,
        active: Activity,
        effects: &mut Vec<Effect>,
    ) -> Result<(), &'static str> {
        if !self.hello || self.channel.is_none() {
            return Err(UNAVAILABLE);
        }
        match wire::Packet::decode(raw).map_err(|_| UNAVAILABLE)? {
            wire::Packet::Return(packet) => {
                if self
                    .channel
                    .as_ref()
                    .is_none_or(|channel| channel.returning.client().is_none())
                {
                    return Err(UNAVAILABLE);
                }
                self.receive_owner(packet, true, stale, active, effects)
            }
            wire::Packet::Message(frame) => {
                let channel = self.channel.as_mut().ok_or(UNAVAILABLE)?;
                if channel.failed {
                    return Ok(());
                }
                let event = channel.client.receive(frame).map_err(|_| UNAVAILABLE)?;
                match event {
                    wire::ClientEvent::Ignored => return Ok(()),
                    wire::ClientEvent::DormantReturnReady(offer) => {
                        // The retired request may already have an initial
                        // wrapped Status in the pipe. Consume it in a dormant
                        // client without reviving page consent or BeginReturn.
                        channel.returning.observe(offer).map_err(|_| UNAVAILABLE)?;
                        return Ok(());
                    }
                    wire::ClientEvent::Progress { received, total } => {
                        channel.progress = Some((received, total));
                        return Ok(());
                    }
                    wire::ClientEvent::Negotiated { configured } => {
                        channel.terminal = 1;
                        channel.notice = if configured {
                            "Канал готов к проверке."
                        } else {
                            crate::updates::Reason::ChannelUnconfigured.message()
                        };
                    }
                    wire::ClientEvent::Synced => {
                        channel.terminal = 2;
                        channel.notice = "Сохранённый режим подтверждён мастером.";
                    }
                    wire::ClientEvent::NoUpdate => {
                        channel.notice = "Новой версии нет.";
                        channel.terminal = 3;
                        effects.push(Effect::UpdateNotice(None));
                    }
                    wire::ClientEvent::Available(_) => {
                        channel.notice = "Новая версия доступна. Загрузка запускается отдельно.";
                        channel.terminal = 4;
                        effects.push(Effect::UpdateNotice(Some(channel.view().caption())));
                    }
                    wire::ClientEvent::Staged { automatic, .. } => {
                        channel.notice = if automatic {
                            "Пакет проверен. Установка — при следующем запуске."
                        } else {
                            "Пакет проверен. Для установки нужна отдельная команда."
                        };
                        channel.terminal = if automatic { 6 } else { 5 };
                        effects.push(Effect::UpdateNotice(Some(channel.view().caption())));
                    }
                    wire::ClientEvent::Cancelled => {
                        channel.notice = "Запрос отменён. Studio продолжает работу.";
                        channel.terminal = 7;
                        effects.push(Effect::UpdateNotice(None));
                    }
                    wire::ClientEvent::Refused(reason) => {
                        channel.terminal = 8;
                        channel.refusal = refusal_number(reason);
                        channel.notice = refusal(reason);
                    }
                    wire::ClientEvent::ReturnReady(offer) => {
                        channel.terminal = 9;
                        channel.deadline = None;
                        channel.returning.observe(offer).map_err(|_| UNAVAILABLE)?;
                        return self.begin_channel_return(stale, active, effects);
                    }
                }
                channel.deadline = None;
                channel.progress = None;
                if let Some(page) = channel.page.take() {
                    effects.push(Effect::Finish(page, channel.notice));
                }
                Ok(())
            }
        }
    }

    /// A ReturnReady reference is only preparation. The first actual wrapped
    /// Status must attach the original client, and every Begin remains bound
    /// to the still-current explicit page action. Repeated attempts reuse it.
    pub(super) fn begin_channel_return(
        &mut self,
        stale: bool,
        active: Activity,
        effects: &mut Vec<Effect>,
    ) -> Result<(), &'static str> {
        let channel = self.channel.as_mut().ok_or(UNAVAILABLE)?;
        if !channel.client.return_active() || self.pending.is_some() || self.closing.is_some() {
            return Ok(());
        }
        let page = channel.page.ok_or(UNAVAILABLE)?;
        if stale || active != Activity::Idle {
            channel.page = None;
            let cancel = channel.client.abandon_ready().map_err(|_| UNAVAILABLE)?;
            effects.push(Effect::Finish(page, CANCELLED));
            return self.send_channel(cancel);
        }
        let client = channel.returning.client().ok_or(UNAVAILABLE)?;
        if client.phase() == ClientPhase::Connecting {
            channel.deadline = Some(Instant::now() + TIMEOUT);
            return Ok(());
        }
        let offer = client.offer().ok_or(UNAVAILABLE)?;
        channel.deadline = None;
        channel.page = None;
        let id = self.next_id()?;
        let request = self
            .return_client(true)?
            .begin_return(id, offer.id, id.get(), active)
            .map_err(|_| UNAVAILABLE)?;
        self.pending = Some(Page {
            request: page,
            generation: id.get(),
            abandoned: false,
            channel: true,
        });
        self.send_return(request, true)
    }
}

pub(super) fn metric(key: usize) -> isize {
    BRIDGE.with(|slot| {
        let Ok(slot) = slot.try_borrow() else {
            return -1;
        };
        let Some(channel) = slot.as_ref().and_then(|bridge| bridge.channel.as_ref()) else {
            return if key == 0 { 0 } else { -1 };
        };
        let number = |value: u64| isize::try_from(value).unwrap_or(-1);
        let offer = match channel.client.offer() {
            Some(wire::OfferState::Available(offer) | wire::OfferState::Staged { offer, .. }) => {
                Some(offer)
            }
            None => None,
        };
        match key {
            0 => {
                if channel.failed {
                    2
                } else {
                    1
                }
            }
            1 => channel.client.configured().map_or(-1, isize::from),
            2 => number(channel.client.policy().epoch().get()),
            3 => channel.client.pending_kind() as isize,
            4 => channel.client.pending_id().map_or(0, |id| number(id.get())),
            5 => match channel.client.offer() {
                None => 0,
                Some(wire::OfferState::Available(_)) => 1,
                Some(wire::OfferState::Staged {
                    automatic: false, ..
                }) => 2,
                Some(wire::OfferState::Staged {
                    automatic: true, ..
                }) => 3,
            },
            // Diagnostic projection only. The complete u128 OfferId remains
            // in the strict raw PNUPCH frames and is never inferred from this.
            6 => offer.map_or(0, |offer| (offer.id.get() & 0x7fff_ffff_ffff_ffff) as isize),
            7 => offer.map_or(0, |offer| number(offer.sequence)),
            8 => channel.client.policy().policy() as isize,
            9 => number(channel.polls),
            10 => number(channel.sent),
            11 => channel.terminal as isize,
            12 => channel.refusal as isize,
            13 => number(channel.progress.map_or(0, |value| value.0)),
            14 => number(channel.progress.map_or(0, |value| value.1)),
            15 => channel
                .returning
                .client()
                .map_or(-1, |client| phase_metric(client.phase())),
            16 => isize::from(channel.client.return_active()),
            _ => -1,
        }
    })
}

fn refusal_number(value: wire::Refusal) -> u8 {
    match value {
        wire::Refusal::Unconfigured => 1,
        wire::Refusal::Disabled => 2,
        wire::Refusal::Busy => 3,
        wire::Refusal::StalePolicy => 4,
        wire::Refusal::StaleOffer => 5,
        wire::Refusal::Cancelled => 6,
        wire::Refusal::Invalid => 7,
        wire::Refusal::Unavailable => 8,
    }
}

fn refusal(value: wire::Refusal) -> &'static str {
    match value {
        wire::Refusal::Unconfigured => crate::updates::Reason::ChannelUnconfigured.message(),
        wire::Refusal::Disabled => "Автоматическая проверка отключена сохранённым режимом.",
        wire::Refusal::Busy => crate::updates::Reason::Busy.message(),
        wire::Refusal::StalePolicy => {
            "Сохранённый режим изменился. Повторите действие с текущим выбором."
        }
        wire::Refusal::StaleOffer => "Предложение обновления устарело. Выполните новую проверку.",
        wire::Refusal::Cancelled => CANCELLED,
        wire::Refusal::Invalid => "Мастер отклонил запрос обновления. Установка не изменена.",
        wire::Refusal::Unavailable => UNAVAILABLE,
    }
}
