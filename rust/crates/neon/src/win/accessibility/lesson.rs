//! Saved attempt actions own the exact training and panel revision. Historical
//! event nodes are text only and cannot recreate a live input/scoring session.
use super::*;
use crate::training::reviews;

impl Builder<'_> {
    pub(super) fn lesson_controls(&mut self) {
        let Some(training) = &self.app.practice else {
            return;
        };
        let panel = &training.reviews;
        for (key, bounds, name) in self.layout.accessible_lesson(self.app) {
            let id = match key {
                0x42 if training.desk.is_none() => "studio.lesson".into(),
                27 => "review.back".into(),
                reviews::SAVE => "review.save".into(),
                reviews::SAVED => "review.saved".into(),
                reviews::PREVIOUS => "review.previous".into(),
                reviews::NEXT => "review.next".into(),
                reviews::OPEN => "review.open".into(),
                reviews::DELETE => "review.delete".into(),
                reviews::CONFIRM_DELETE => "review.confirm-delete".into(),
                reviews::CANCEL_DELETE => "review.cancel-delete".into(),
                reviews::CURRENT => "review.current".into(),
                reviews::EVENT_PREVIOUS => "review.event-previous".into(),
                reviews::EVENT_NEXT => "review.event-next".into(),
                reviews::ITEM.. => format!("review.item.{}", key - reviews::ITEM),
                _ => format!("lesson.command.{key}"),
            };
            let mut node = Node::button(id, name, bounds);
            node.enabled = lesson::enabled(self.app, key);
            node.focused = training.history_focus == Some(key);
            node.identity = format!("{}:{}:{key}", panel.owner, panel.revision);
            if key >= reviews::ITEM
                && let Some(row) = panel.rows.get(key - reviews::ITEM)
            {
                node.help = format!(
                    "{} · {} музыкальных событий · {} попаданий",
                    reviews::outcome(row.outcome),
                    row.event_count,
                    row.score.results.hits()
                );
            }
            if key == reviews::CURRENT {
                node.help = "Закрыть сохранённые подробности и вернуться к текущему упражнению. Партия и результат сохранённой попытки не применяются; воспроизведение не начинается".into();
            }
            self.add(
                node,
                Some(Command::Lesson {
                    key,
                    owner: panel.owner,
                    revision: panel.revision,
                }),
            );
        }
    }

    pub(super) fn lesson(&mut self) {
        self.lesson_controls();
        let Some(training) = &self.app.practice else {
            return;
        };
        if training.reviews.opened() {
            for (id, bounds, text) in self.layout.accessible_review_text(training) {
                if !text.is_empty() {
                    let mut node = Node::new(&id, text, Role::Text, bounds);
                    // Exact diagnostic fields are read-only in the owned CI
                    // process; ordinary assistive readers hear musical labels.
                    if self.app.ci
                        && let Some(index) = id
                            .strip_prefix("review.event.")
                            .and_then(|n| n.parse::<usize>().ok())
                        && let Some(event) = training
                            .reviews
                            .detail
                            .as_ref()
                            .and_then(|(_, d)| d.snapshot.events.get(index))
                    {
                        node.help = event_help(event);
                    }
                    self.add(node, None);
                }
            }
        } else {
            self.status(if !training.reviews.status.is_empty() {
                training.reviews.status.as_str()
            } else {
                "Разбор и упражнение. Сохранение подробных событий выполняется только по выбранной команде"
            });
        }
    }
}

fn event_help(event: &pianino_preview::practice::ReviewEvent) -> String {
    let number = |n: Option<u64>| n.map_or_else(|| "none".into(), |n| n.to_string());
    format!(
        "event={};attack={};expected_frame={};actual_frame={};expected_pitch={};actual_pitch={};error_bits={};grade={:?}",
        event.id,
        number(event.attack_id),
        number(event.expected_frame),
        number(event.actual_frame),
        number(event.expected_pitch.map(u64::from)),
        number(event.actual_pitch.map(u64::from)),
        event
            .error_ms
            .map_or_else(|| "none".into(), |n| format!("{:016x}", n.to_bits())),
        event.grade,
    )
}
