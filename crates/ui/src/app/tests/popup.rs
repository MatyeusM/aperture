use super::*;
use crate::state::MenuAction;
use aperture_core::settings::ViewMode;
use egui::{Event, PointerButton, pos2};

struct Browser {
    app: ApertureApp,
    ctx: Context,
    first: egui::Pos2,
    second: egui::Pos2,
    file: egui::Pos2,
    blank: egui::Pos2,
    _root: tempfile::TempDir,
}

fn frame(app: &mut ApertureApp, ctx: &Context, events: Vec<Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(900.0, 640.0),
        )),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.paint(ui);
    });
    output.textures_delta.clear();
}

impl Browser {
    fn new(mode: ViewMode) -> Self {
        let root = tempfile::tempdir().unwrap();
        for name in ["a", "b"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        fs::write(root.path().join("c.txt"), []).unwrap();
        let mut app = model();
        listing(&mut app, root.path(), 0);
        app.settings.view_mode = mode;
        let ctx = Context::default();
        crate::fonts::install(&ctx);
        frame(&mut app, &ctx, vec![]);
        let view = app.view_params.unwrap();
        let first = view.rect.min + Vec2::new(30., 12.);
        let second = match mode {
            ViewMode::List => pos2(view.rect.right() - 70., first.y + view.list_row_h),
            ViewMode::Icons => first + Vec2::new(view.rect.width() / view.grid_cols as f32, 0.),
        };
        let file = match mode {
            ViewMode::List => second + Vec2::new(0., view.list_row_h),
            ViewMode::Icons => second + (second - first),
        };

        Self {
            app,
            ctx,
            first,
            second,
            file,
            blank: view.rect.max - Vec2::splat(15.),
            _root: root,
        }
    }

    // No idle passes between clicks. A stale hit target can consume the
    // next press even though the old menu has already disappeared.
    fn click(&mut self, pos: egui::Pos2, button: PointerButton) {
        for pressed in [true, false] {
            frame(
                &mut self.app,
                &self.ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }

    fn assert_target(&self, vi: usize) {
        let path = self.app.path_at_visible(vi).unwrap();
        assert_eq!(
            self.app.visible_selected_paths(),
            std::slice::from_ref(&path)
        );
        let menu = self.app.menus.current().expect("menu did not open");
        assert!(
            menu.items
                .iter()
                .any(|item| matches!(&item.action, MenuAction::OpenRow(p) if p == &path))
        );
    }
}

#[test]
fn dismissal_releases_the_next_press() {
    for mode in [ViewMode::List, ViewMode::Icons] {
        let mut b = Browser::new(mode);
        b.click(b.first, PointerButton::Secondary);
        b.assert_target(0);
        for pos in [b.file, b.blank, b.first] {
            b.click(pos, PointerButton::Primary);
            assert!(b.app.menus.current().is_none());
            b.click(b.first, PointerButton::Secondary);
            b.assert_target(0);
        }
    }
}

#[test]
fn right_click_retargets_files_folders_and_background() {
    for mode in [ViewMode::List, ViewMode::Icons] {
        let mut b = Browser::new(mode);
        for (pos, vi) in [(b.first, 0), (b.file, 2), (b.second, 1), (b.first, 0)] {
            b.click(pos, PointerButton::Secondary);
            b.assert_target(vi);
        }
        b.click(b.blank, PointerButton::Secondary);
        assert!(
            b.app
                .menus
                .current()
                .unwrap()
                .items
                .iter()
                .any(|item| matches!(item.action, MenuAction::NewFolder))
        );
        b.click(b.file, PointerButton::Secondary);
        b.assert_target(2);
    }
}

#[test]
fn folder_popup_switches_in_one_click_in_both_views() {
    for mode in [ViewMode::List, ViewMode::Icons] {
        let mut b = Browser::new(mode);
        b.click(b.first, PointerButton::Secondary);
        frame(&mut b.app, &b.ctx, vec![]);
        b.click(b.second, PointerButton::Primary);
        b.assert_target(1);
        let menu = b.app.menus.current().unwrap();
        let copy_y = menu
            .items
            .iter()
            .take_while(|item| item.label != "Copy")
            .map(|item| if item.is_separator() { 9. } else { 30. })
            .sum::<f32>();
        let copy = menu.pos + Vec2::new(30., copy_y + 15.);
        b.click(copy, PointerButton::Primary);
        assert_eq!(b.app.clipboard, [b.app.path_at_visible(1).unwrap()]);
        assert!(b.app.menus.current().is_none());
        b.click(b.file, PointerButton::Secondary);
        b.assert_target(2);
    }
}

#[test]
fn menus_switch_across_browser_breadcrumb_and_trash_without_click_through() {
    let mut b = Browser::new(ViewMode::List);
    b.app.places = aperture_core::places_for(&b.app.system)
        .into_iter()
        .filter(|p| p.id == "trash")
        .collect();
    b.app.trash_empty = true;
    frame(&mut b.app, &b.ctx, vec![]);
    let trash = b
        .ctx
        .read_response(egui::Id::unique(("place", "trash")))
        .unwrap()
        .rect
        .center();
    let crumb = pos2(149., 61.);
    b.click(b.blank, PointerButton::Secondary);
    b.click(crumb, PointerButton::Secondary);
    assert!(matches!(
        b.app.menus.current().unwrap().items[0].action,
        MenuAction::CopyPath(_)
    ));
    b.click(trash, PointerButton::Secondary);
    let menu = b.app.menus.current().unwrap();
    assert!(matches!(menu.items[0].action, MenuAction::RestoreAllTrash));
    let disabled = menu.pos + Vec2::new(35., 15.);
    b.click(disabled, PointerButton::Primary);
    assert!(b.app.menus.current().is_some());
    b.click(b.second, PointerButton::Secondary);
    b.assert_target(1);
    let here = b.app.listing.path.clone();
    b.click(trash, PointerButton::Primary);
    assert_eq!(b.app.listing.path, here);
    assert!(b.app.menus.current().is_none());
    b.click(b.blank, PointerButton::Secondary);
    assert!(matches!(
        b.app.menus.current().unwrap().items[0].action,
        MenuAction::NewFolder
    ));
}

#[test]
fn background_action_works_in_an_empty_directory() {
    for mode in [ViewMode::List, ViewMode::Icons] {
        let mut b = Browser::new(mode);
        let empty = b.app.path_at_visible(0).unwrap();
        listing(&mut b.app, &empty, 0);
        frame(&mut b.app, &b.ctx, vec![]);
        b.click(b.blank, PointerButton::Secondary);
        b.click(b.first, PointerButton::Secondary);
        assert_eq!(b.app.menus.current().unwrap().pos, b.first);
        b.click(b.first + Vec2::new(30., 15.), PointerButton::Primary);
        frame(&mut b.app, &b.ctx, vec![]);
        assert!(matches!(
            b.app.edit.as_ref().map(|edit| &edit.kind),
            Some(EditKind::NewFolder)
        ));
    }
}

#[test]
fn menu_buttons_switch_and_toggle_without_activating_other_controls() {
    use crate::state::MenuOrigin;
    let mut b = Browser::new(ViewMode::List);
    let button = |label: &str| {
        b.ctx
            .read_response(egui::Id::unique(("icon-btn", label)))
            .unwrap()
            .rect
            .center()
    };
    frame(&mut b.app, &b.ctx, vec![]);
    let sort = button("Sort");
    let more = button("More");
    let theme = button("Change theme");
    let icons = button("Icons view");
    b.click(b.first, PointerButton::Secondary);
    for (pos, expected) in [
        (sort, MenuOrigin::Sort),
        (more, MenuOrigin::More),
        (theme, MenuOrigin::Theme),
    ] {
        b.click(pos, PointerButton::Primary);
        assert_eq!(b.app.menus.current().unwrap().origin, expected);
    }
    b.click(theme, PointerButton::Primary);
    assert!(b.app.menus.current().is_none());
    b.click(sort, PointerButton::Primary);
    b.click(icons, PointerButton::Primary);
    assert!(b.app.menus.current().is_none());
    assert_eq!(b.app.settings.view_mode, ViewMode::List);
}

#[test]
fn scrolled_items_keep_multi_selection_until_switching_to_another_target() {
    for mode in [ViewMode::List, ViewMode::Icons] {
        let mut b = Browser::new(mode);
        let path = b.app.listing.path.clone();
        for n in 0..40 {
            fs::create_dir(path.join(format!("dir{n:02}"))).unwrap();
        }
        listing(&mut b.app, &path, 0);
        frame(&mut b.app, &b.ctx, vec![]);
        let view = b.app.view_params.unwrap();
        let cols = if mode == ViewMode::List {
            1
        } else {
            view.grid_cols
        };
        b.app.scroll.snap_to_row(2, view.row_h_for(mode), 1000.);
        frame(&mut b.app, &b.ctx, vec![]);
        let start = 2 * cols;
        b.app.select_single(start);
        b.app.click_select(start + 1, true, false);
        b.click(b.first, PointerButton::Secondary);
        b.click(b.second, PointerButton::Secondary);
        assert_eq!(b.app.visible_selected_paths().len(), 2);
        let menu = b.app.menus.current().unwrap();
        assert!(
            menu.items
                .iter()
                .any(|i| matches!(i.action, MenuAction::CreateArchiveSelection))
        );
        b.click(b.file, PointerButton::Secondary);
        b.assert_target(start + 2);
        frame(
            &mut b.app,
            &b.ctx,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(b.app.menus.current().is_none());
        b.click(b.first, PointerButton::Secondary);
        b.assert_target(start);
    }
}
