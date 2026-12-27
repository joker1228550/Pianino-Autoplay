//! L02 exposes only the current owned menu, never the covered library rows.
use super::*;
use music::context::{self, Item};

fn id(item: Item) -> String {
    use Item::*;
    format!(
        "library.context.{}",
        match item {
            Open => "open",
            Update => "update-open",
            Listen => "listen",
            Game => "game",
            Prepare => "prepare",
            Automatic => "automatic",
            Manual => "manual",
            Queue => "queue",
            Insert => "insert",
            Append => "append",
            RemoveQueue => "remove-queue",
            ShowQueue => "show-queue",
            Favorite => "favorite",
            Edit => "edit",
            Rename => "rename",
            Number => "number",
            Tags => "tags",
            AddTags => "add-tags",
            RemoveTags => "remove-tags",
            ReplaceTags => "replace-tags",
            MoveSet => "move-set",
            Verify => "verify",
            Unverify => "unverify",
            Cover => "cover",
            Up => "up",
            Down => "down",
            Details => "details",
            Locate => "locate",
            Remove => "remove",
            Back => "back",
            Close => "close",
        }
    )
}

fn nodes(layout: &canvas::Layout, panel: &music::Panel) -> Vec<(Node, Option<Command>)> {
    let Some(menu) = &panel.context else {
        return Vec::new();
    };
    let stamp = context::stamp_for(panel).unwrap();
    let mut nodes = Vec::new();
    for (item, bounds, name) in layout.accessible_music_context(panel) {
        let mut node = Node::button(id(item), name, bounds);
        node.identity.clone_from(&stamp);
        node.enabled = context::enabled_for(panel, item);
        node.focused = menu.focus == item;
        node.help = context::help(panel, item).into();
        nodes.push((
            node,
            Some(Command::MusicContext {
                item,
                stamp: stamp.clone(),
            }),
        ));
    }
    let mut summary = Node::new(
        "library.context.summary",
        format!("{}. {}", menu.heading(), menu.title),
        Role::Text,
        layout.accessible_music_context_summary(panel),
    );
    summary.help = menu.description();
    summary.identity = stamp;
    nodes.push((summary, None));
    nodes
}
impl Builder<'_> {
    pub(super) fn music_context(&mut self) {
        let Some(panel) = &self.app.music else {
            return;
        };
        for (mut node, command) in nodes(&self.layout, panel) {
            node.focused &= self.app.workspace.focus.is_none();
            self.add(node, command);
        }
        self.status(panel.message.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Published, Scene};
    use music::context::tests::{edit, fixture, game, open_group, root};

    fn scene(layout: &canvas::Layout, panel: &music::Panel) -> Scene {
        let mut scene = Scene {
            context: "library-context".into(),
            nodes: vec![Node::new(
                "pianino.studio",
                "Pianino Studio",
                Role::Pane,
                layout.accessible_client(),
            )],
        };
        scene
            .nodes
            .extend(nodes(layout, panel).into_iter().map(|(node, _)| node));
        assert!(scene.valid());
        scene
    }

    #[test]
    fn context_provider_retires_through_submenu_return_and_never_retargets_a_new_selection() {
        let mut f = fixture();
        let layout = canvas::Layout::new(880, 520, 96);
        open_group(&mut f, &layout);
        let mut published = Published::default();
        published.publish(scene(&layout, &f.panel));
        assert!(
            !published
                .scene()
                .node("library.context.open")
                .unwrap()
                .enabled
        );
        let remove = published.ticket("library.context.remove").unwrap();
        edit(&mut f.panel);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&remove).is_none());
        assert!(
            !published
                .scene()
                .node("library.context.cover")
                .unwrap()
                .enabled
        );
        assert!(
            published
                .scene()
                .node("library.context.number")
                .unwrap()
                .enabled
        );
        root(&mut f.panel);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&remove).is_none());
        let group_remove = published.ticket("library.context.remove").unwrap();
        context::dismiss(&mut f.panel);
        f.panel.view.set_mark(2, false);
        open_group(&mut f, &layout);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&group_remove).is_none());
        assert!(
            published
                .scene()
                .node("library.context.open")
                .unwrap()
                .enabled
        );
        assert!(
            published
                .scene()
                .nodes
                .iter()
                .all(|node| !node.id.starts_with("library.song.")
                    && !node.id.starts_with("library.action."))
        );
    }

    #[test]
    fn menu_rows_use_the_painted_rectangles_and_fit_all_supported_scales() {
        let mut f = fixture();
        open_group(&mut f, &canvas::Layout::new(880, 520, 96));
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let layout = canvas::Layout::new(width, height, dpi);
                let client = layout.accessible_client();
                for submenu in [root, edit, game] {
                    submenu(&mut f.panel);
                    if f.panel.context.as_ref().unwrap().page == context::Page::Game {
                        let current = scene(&layout, &f.panel);
                        for id in ["library.context.automatic", "library.context.manual"] {
                            assert!(current.node(id).is_some());
                        }
                    }
                    for (item, bounds, _) in layout.accessible_music_context(&f.panel) {
                        assert!(bounds.width > 0. && bounds.height > 0.);
                        assert!(bounds.x >= 0. && bounds.y >= 0.);
                        assert!(bounds.x + bounds.width <= client.width + 1.);
                        assert!(bounds.y + bounds.height <= client.height + 1.);
                        assert_eq!(
                            layout.music_context_hit(
                                &f.panel,
                                (bounds.x + bounds.width / 2.) as i32,
                                (bounds.y + bounds.height / 2.) as i32
                            ),
                            Some(item)
                        );
                    }
                    let _ = scene(&layout, &f.panel);
                }
            }
        }
    }

    #[test]
    fn named_mode_provider_retires_on_back_reopen_and_selection_change() {
        let mut f = fixture();
        f.panel.view.set_mark(2, false);
        let layout = canvas::Layout::new(880, 520, 96);
        open_group(&mut f, &layout);
        game(&mut f.panel);
        let mut published = Published::default();
        published.publish(scene(&layout, &f.panel));
        let manual = published.ticket("library.context.manual").unwrap();
        assert!(published.scene().node(&manual.id).unwrap().enabled);
        root(&mut f.panel);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&manual).is_none());
        game(&mut f.panel);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&manual).is_none());
        let automatic = published.ticket("library.context.automatic").unwrap();
        f.panel.view.set_mark(2, true);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&automatic).is_none());
        assert!(
            !published
                .scene()
                .node("library.context.automatic")
                .unwrap()
                .enabled
        );
    }
}
