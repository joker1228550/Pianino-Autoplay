//! Quiet K01 entry into the existing queue and its own model editor.
//! It never connects a queue, picks a recording or starts a model operation.
use super::*;

pub(in crate::win) fn requirement(models: bool) -> Option<&'static str> {
    if RETIRED.get().is_some() || DRAINING.get() || OPENING.get() || LAYOUT_ACTIVE.get() {
        return Some("Дождитесь завершения закрытия окна распознавания.");
    }
    PANEL.with(|slot| {
        let Ok(panel) = slot.try_borrow() else {
            return Some("Окно распознавания занято.");
        };
        if models
            && panel
                .as_ref()
                .is_some_and(|p| p.pending.is_some() || p.worker.is_some() || p.handoff_pending())
        {
            Some("Сначала завершите фоновую команду в окне распознавания.")
        } else {
            None
        }
    })
}

pub(in crate::win) fn open(owner: Handle, app: &mut App, models: bool) -> Result<()> {
    if let Some(reason) = requirement(models) {
        return Err(reason.into());
    }
    if PANEL.with(|slot| {
        slot.try_borrow().map_or(true, |panel| {
            panel.as_ref().is_some_and(|p| p.owner != owner)
        })
    }) {
        return Err("Окно распознавания принадлежит другой студии.".into());
    }
    let previous = IDENTITY.get();
    super::open(owner, app);
    if let Some(reason) = &app.hud_error {
        return Err(reason.clone());
    }
    PANEL.with(|slot| {
        let mut panel = slot
            .try_borrow_mut()
            .map_err(|_| "Окно распознавания занято.")?;
        let panel = panel
            .as_mut()
            .filter(|p| p.owner == owner)
            .ok_or("Окно распознавания принадлежит другой студии.")?;
        // Restoring an existing HWND sends synchronous native callbacks.
        // Its retained Rust owner can outlive destruction, and a callback
        // may open another generation before ShowWindow returns. Neither
        // case grants this old navigation request the successor's Models.
        let identity = panel.identity();
        if !identity.alive() || previous.is_some_and(|old| old != identity) {
            return Err("Окно распознавания изменилось или закрылось. Повторите открытие.".into());
        }
        if models {
            // The queue remains the model editor's owner. This reuses its
            // current/saved selection and the ordinary admission checks;
            // Apply, Install and inference remain separate user actions.
            panel.dispatch(panel.hwnd, MODELS)
        } else {
            Ok(())
        }
    })
}

#[cfg(test)]
mod tests;
