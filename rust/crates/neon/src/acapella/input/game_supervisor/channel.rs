use super::{
    Error,
    capture::{CaptureCursor, ObservedBatch},
    protocol::{Descriptor, Message, ObservedFailure, ObservedFinal, ObservedReady, identity},
};
use crate::acapella::input::game_wire::{CheckedReply, Pending, Reply, Request};
use std::collections::VecDeque;

pub(super) const CAPTURE_BATCHES: usize = 16;

/// The reader for one private child channel owns this cursor. There is no
/// process-global lookup by a numeric session or epoch.
pub(super) struct Channel {
    pub descriptor: Descriptor,
    pub prepared: bool,
    pub arm_requested: bool,
    pub ready: Option<ObservedReady>,
    pub final_receipt: Option<ObservedFinal>,
    pub arm_failure: Option<ObservedFailure>,
    pub failure: Option<Error>,
    pub exit: Option<i32>,
    pub stopped: bool,
    cursor: Option<CaptureCursor>,
    pending: Option<(Request, Pending)>,
    response: Option<CheckedReply>,
    refused: bool,
    captures: VecDeque<ObservedBatch>,
}

impl Channel {
    pub fn new(descriptor: Descriptor) -> Self {
        Self {
            descriptor,
            prepared: false,
            arm_requested: false,
            ready: None,
            final_receipt: None,
            arm_failure: None,
            failure: None,
            exit: None,
            stopped: false,
            cursor: None,
            pending: None,
            response: None,
            refused: false,
            captures: VecDeque::new(),
        }
    }

    pub fn arm(&mut self) -> Result<Message, Error> {
        if !self.prepared || self.arm_requested || self.stopped || self.failure.is_some() {
            return Err(Error::Phase);
        }
        self.arm_requested = true;
        Ok(Message::Arm(self.descriptor.clone()))
    }

    pub fn begin(&mut self, request: Request) -> Result<(), Error> {
        if self
            .ready
            .is_none_or(|ready| ready.identity() != request.identity())
        {
            return Err(Error::Identity);
        }
        if self.pending.is_some() || self.stopped || self.failure.is_some() {
            return Err(Error::Phase);
        }
        self.pending = Some((request, Pending::new(request)));
        self.response = None;
        self.refused = false;
        Ok(())
    }

    pub fn accept(&mut self, message: Message) -> Result<(), Error> {
        match message {
            Message::Prepared(descriptor)
                if !self.prepared && !self.arm_requested && descriptor == self.descriptor =>
            {
                self.prepared = true;
            }
            Message::Armed(ready)
                if self.arm_requested
                    && self.ready.is_none()
                    && ready.generation() == self.descriptor.generation =>
            {
                self.cursor = Some(CaptureCursor::new(
                    ready.generation(),
                    ready.identity(),
                    self.descriptor.mapping.clone(),
                    ready.through_ns(),
                )?);
                self.ready = Some(ready);
            }
            Message::Reply(reply) if self.ready.is_some() && self.final_receipt.is_none() => {
                let pending = &mut self.pending.as_mut().ok_or(Error::Sequence)?.1;
                let checked = pending.accept(reply).map_err(|_| Error::Sequence)?;
                let terminal = match reply {
                    Reply::Edge(edge) => edge.snapshot().terminal(),
                    Reply::State(state) => state.snapshot().terminal(),
                };
                self.stopped |= terminal;
                self.response = Some(checked);
            }
            Message::Capture(batch) if self.ready.is_some() && self.final_receipt.is_none() => {
                if self.captures.len() >= CAPTURE_BATCHES {
                    return Err(Error::Capacity);
                }
                self.cursor.as_mut().ok_or(Error::Phase)?.accept(&batch)?;
                self.captures.push_back(batch);
            }
            Message::Final(receipt) if self.ready.is_some() && self.final_receipt.is_none() => {
                let ready = self.ready.expect("guarded");
                if receipt.generation() != ready.generation()
                    || identity(receipt.reply()) != ready.identity()
                    || receipt.last_capture_batch()
                        != self
                            .cursor
                            .as_ref()
                            .ok_or(Error::Phase)?
                            .last_batch_sequence()
                {
                    return Err(Error::Identity);
                }
                self.stopped = true;
                self.final_receipt = Some(receipt);
            }
            Message::Refused(request)
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.0 == request) =>
            {
                self.refused = true;
                self.stopped = true;
            }
            Message::Failed(failure)
                if failure.generation() == self.descriptor.generation
                    && self.ready.is_none()
                    && self.arm_failure.is_none() =>
            {
                self.arm_failure = Some(failure);
                self.fail(Error::Phase);
            }
            _ => return Err(Error::Phase),
        }
        Ok(())
    }

    pub fn fail(&mut self, error: Error) {
        self.failure.get_or_insert(error);
        self.stopped = true;
    }

    /// Keep a late exact receipt even if the waiting caller already timed
    /// out. No Terminal or process exit is substituted for that receipt.
    pub fn take_response(&mut self) -> Result<Option<CheckedReply>, Error> {
        if let Some(response) = self.response.take() {
            self.pending = None;
            return Ok(Some(response));
        }
        if self.refused {
            return Err(Error::Phase);
        }
        Ok(None)
    }

    pub fn drain_capture(&mut self, output: &mut Vec<ObservedBatch>) {
        output.extend(self.captures.drain(..));
    }
}
