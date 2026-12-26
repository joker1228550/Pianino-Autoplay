//! The approved root shell exposes exactly the controls used for paint and
//! pointer input. Choosing a mode or destination is preparation, not playback.
use super::*;
use crate::studio_shell::{Action, Geometry, Mode, Page, State};
use pianino_neon::appearance::reflow::Rect;

fn selection_group(action: Action) -> Option<&'static str> {
    match action {
        Action::Mode(_) => Some("r2.modes"),
        Action::Destination(_) => Some("r2.destinations"),
        _ => None,
    }
}

fn controls(
    geometry: &Geometry,
    shell: &State,
    mode: Mode,
    bounds: impl Fn(Rect) -> Bounds,
) -> Vec<(Node, Option<Action>)> {
    let mut nodes = vec![(
        Node::new(
            "r2.navigation",
            "Разделы Pianino",
            Role::Pane,
            bounds(geometry.rail),
        ),
        None,
    )];
    for (id, name) in [
        ("r2.modes", "Режим исполнения"),
        ("r2.destinations", "Где играть"),
    ] {
        let mut rects = geometry
            .controls
            .iter()
            .filter_map(|(action, rect)| (selection_group(*action) == Some(id)).then_some(*rect));
        let Some(mut group) = rects.next() else {
            continue;
        };
        for rect in rects {
            let right = group.right().max(rect.right());
            let bottom = group.bottom().max(rect.bottom());
            group.x = group.x.min(rect.x);
            group.y = group.y.min(rect.y);
            group.width = right - group.x;
            group.height = bottom - group.y;
        }
        let mut node = Node::new(id, name, Role::List, bounds(group));
        node.selection_required = true;
        nodes.push((node, None));
    }
    for (action, rect) in &geometry.controls {
        let mut node = Node::button(action.id(), action.label(), bounds(*rect));
        node.identity = format!("{}:{}", shell.revision, action.id());
        node.focused = shell.focus == Some(*action);
        match action {
            Action::Mode(value) => {
                node.role = Role::ListItem;
                node.parent = "r2.modes".into();
                node.selected = Some(*value == mode);
                node.help = "Выбор режима подготавливает исполнение. Запуск — отдельной кнопкой воспроизведения.".into();
            }
            Action::Destination(value) => {
                node.role = Role::ListItem;
                node.parent = "r2.destinations".into();
                node.selected = Some(*value == shell.destination);
                node.help =
                    "Выбор места исполнения не запускает звук и не отправляет нажатия в игру."
                        .into();
            }
            action if crate::studio_shell::NAVIGATION.contains(action) => {
                node.parent = "r2.navigation".into();
                if matches!(
                    (action, shell.page),
                    (Action::Studio, Page::Studio) | (Action::Learning, Page::Learning)
                ) {
                    node.help = "Текущий раздел".into();
                }
            }
            _ => {}
        }
        nodes.push((node, Some(*action)));
    }
    nodes
}

impl Builder<'_> {
    pub(super) fn r2(&mut self) {
        let studio = self.app.shell.page == Page::Studio && !self.app.book.is_home();
        if studio
            && self.layout.quick_count(self.app) != 0
            && (self.app.quick_music.more || self.app.quick_music.edit_kind().is_some())
        {
            self.compact();
            return;
        }
        let geometry = self.layout.r2_geometry(self.app);
        let mode = r2::effective_mode(self.app);
        let revision = self.app.shell.revision;
        for (mut node, action) in controls(&geometry, &self.app.shell, mode, |rect| {
            self.layout.accessible_r2(rect)
        }) {
            if let Some(action) = action {
                node.enabled = r2::enabled(self.app, action);
                if let Some(reason) = r2::reason(self.app, action) {
                    node.help = reason.into();
                }
                self.add(node, Some(Command::Shell { action, revision }));
            } else {
                self.add(node, None);
            }
        }
        self.add(
            Node::new(
                "r2.title",
                r2::title(self.app),
                Role::Text,
                self.layout.accessible_r2(geometry.title),
            ),
            None,
        );
        self.add(
            Node::new(
                "r2.subtitle",
                r2::subtitle(self.app),
                Role::Text,
                self.layout.accessible_r2(Rect::new(
                    geometry.title.x,
                    106,
                    geometry.context.width,
                    20,
                )),
            ),
            None,
        );
        if !self.app.book.is_home() {
            self.transport();
        }
        if studio {
            self.compact();
            self.add(
                Node::new(
                    "screen.status",
                    r2::context(self.app),
                    Role::Text,
                    self.layout.accessible_r2(geometry.context),
                ),
                None,
            );
        } else {
            let bottom = r2::landing_bottom(&geometry);
            for (id, text, top) in [
                ("r2.help", r2::landing_help(self.app), bottom + 20),
                ("screen.status", r2::landing_status(self.app), bottom + 47),
            ] {
                self.add(
                    Node::new(
                        id,
                        text,
                        Role::Text,
                        self.layout.accessible_r2(Rect::new(
                            geometry.title.x,
                            top,
                            geometry.context.width,
                            20,
                        )),
                    ),
                    None,
                );
            }
        }
    }

    pub(super) fn transport(&mut self) {
        for (index, bounds, mut name) in self.layout.accessible_transport() {
            if index == 3 {
                let mut node = Node::new("studio.volume", name, Role::Slider, bounds);
                node.focusable = true;
                node.focused = self.app.shell.focus.is_none() && self.app.focus == Some(3);
                node.range = Some(Range {
                    value: self.app.player.volume() as f64,
                    min: 0.,
                    max: 100.,
                    step: 1.,
                });
                self.add(node, Some(Command::Volume));
                continue;
            }
            let state = self.app.state;
            let enabled = playback::transport_enabled(self.app, index);
            if index == 0 && state == Phase::Finished {
                name = "Повторить".into();
            } else if index == 0
                && (r2::visible(self.app)
                    || self.app.practice.is_some()
                    || self.app.manual.is_some())
            {
                name = "Начать".into();
            }
            if index == 1 && matches!(state, Phase::Paused | Phase::CountPaused) {
                name = "Продолжить".into();
            }
            let mut node = Node::button(
                ["studio.play", "studio.pause", "studio.stop"][index],
                name,
                bounds,
            );
            node.enabled = enabled;
            node.focused = self.app.shell.focus.is_none() && self.app.focus == Some(index);
            self.add(node, Some(Command::Transport(index)));
        }
        if playback::seek_visible(self.app) {
            let mut node = Node::new(
                "studio.seek",
                "Позиция воспроизведения, секунды",
                Role::Slider,
                self.layout.accessible_seek(),
            );
            let rate = f64::from(pianino_preview::RATE);
            let end = self.app.duration.saturating_sub(1);
            node.range_continuous = true;
            node.range = Some(Range {
                value: self.app.scrub_frame.unwrap_or(self.app.frame).min(end) as f64 / rate,
                min: 0.,
                max: end as f64 / rate,
                step: 5.,
            });
            node.focusable = true;
            node.focused =
                self.app.shell.focus.is_none() && self.app.focus == Some(playback::SEEK_FOCUS);
            node.help = "Стрелки — пять секунд; Home — начало; End — конец".into();
            self.add(node, Some(Command::Seek));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio_shell::Destination;

    fn bounds(rect: Rect) -> Bounds {
        Bounds {
            x: f64::from(rect.x),
            y: f64::from(rect.y),
            width: f64::from(rect.width),
            height: f64::from(rect.height),
        }
    }

    #[test]
    fn r2_accessible_targets_match_each_visible_page_without_legacy_controls() {
        for (page, empty) in [
            (Page::Studio, false),
            (Page::Studio, true),
            (Page::Learning, false),
            (Page::Learning, true),
        ] {
            for (width, height) in [(1000, 640), (1280, 800)] {
                let geometry = Geometry::new(width, height, page, empty);
                let shell = State {
                    page,
                    revision: 41,
                    ..Default::default()
                };
                let nodes = controls(&geometry, &shell, Mode::Automatic, bounds);
                let targets = nodes
                    .iter()
                    .filter_map(|(node, action)| action.map(|action| (node, action)))
                    .collect::<Vec<_>>();
                assert_eq!(targets.len(), geometry.controls.len());
                for ((node, action), (painted, rect)) in targets.iter().zip(&geometry.controls) {
                    assert_eq!(action, painted);
                    assert_eq!(node.id, painted.id());
                    assert_eq!(node.bounds, bounds(*rect));
                    assert_eq!(node.identity, format!("41:{}", painted.id()));
                    assert!(node.invoke && node.focusable);
                }
                let ids = nodes
                    .iter()
                    .map(|(node, _)| &node.id)
                    .collect::<std::collections::BTreeSet<_>>();
                assert_eq!(ids.len(), nodes.len());
                assert!(
                    nodes.iter().all(|(node, _)| !node.id.starts_with("home.")
                        && !node.id.starts_with("studio."))
                );
                assert_eq!(
                    nodes
                        .iter()
                        .filter(|(node, _)| node.role == Role::List)
                        .count(),
                    if page == Page::Studio && !empty { 2 } else { 0 }
                );
            }
        }
    }

    #[test]
    fn r2_mode_and_destination_have_independent_required_selections_and_focus() {
        let geometry = Geometry::new(1280, 800, Page::Studio, false);
        let shell = State {
            mode: Mode::Manual,
            destination: Destination::Game,
            focus: Some(Action::Destination(Destination::Game)),
            ..Default::default()
        };
        // A live practice session owns the effective mode even if the earlier
        // root-shell preference was manual.
        let nodes = controls(&geometry, &shell, Mode::Assisted, bounds);
        for (id, selected) in [
            ("r2.modes", "r2.mode.assisted"),
            ("r2.destinations", "r2.destination.game"),
        ] {
            let group = nodes.iter().find(|(node, _)| node.id == id).unwrap();
            assert!(group.0.selection_required && !group.0.multiple);
            let members = nodes
                .iter()
                .filter(|(node, _)| node.parent == id)
                .collect::<Vec<_>>();
            assert_eq!(
                members
                    .iter()
                    .filter(|(node, _)| node.selected == Some(true))
                    .count(),
                1
            );
            for (node, _) in members {
                assert_eq!(node.role, Role::ListItem);
                assert_eq!(node.selected, Some(node.id == selected));
            }
        }
        let focused = nodes
            .iter()
            .filter(|(node, _)| node.focused)
            .collect::<Vec<_>>();
        assert_eq!(focused.len(), 1);
        assert_eq!(focused[0].0.id, "r2.destination.game");
    }
}
