//! Exercise worker events against the folder model without opening
//! a window, launching programs or writing the real settings file.
use super::*;
use crate::state::{EditKind, TabKind};
use crate::worker::Outcome;
use std::fs;
use std::time::Duration;

fn model() -> ApertureApp {
    ApertureApp::model(
        SystemInfo::default(),
        Settings::default(),
        CoreTheme::builtin(),
        true,
    )
}
fn finish(app: &mut ApertureApp, ctx: &Context) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.listing.loading || !app.ops.is_empty() {
        assert!(Instant::now() < deadline);
        app.drain_events(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn listing(app: &mut ApertureApp, path: &Path, skipped: usize) {
    let listing = aperture_core::listing::read_directory(path, &Default::default()).unwrap();
    app.scan_tx_keep
        .send(ScanEvent::Final {
            generation: app.generation,
            listing,
            errors: skipped,
        })
        .unwrap();
    app.drain_events(&Context::default());
}
#[test]
fn refresh_and_filter_remap_both_ends_of_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = model();
    for name in ["b.txt", "c.txt"] {
        fs::write(dir.path().join(name), []).unwrap();
    }
    listing(&mut app, dir.path(), 0);
    app.select_single(0);
    app.move_caret(1, true);
    let cursor = app.cursor_paths();
    fs::write(dir.path().join("a"), []).unwrap();
    listing(&mut app, dir.path(), 2);
    assert_eq!(app.listing.skipped, 2);
    assert_eq!(app.selection.caret, Some(2));
    assert_eq!(app.selection.anchor, Some(1));
    assert_eq!(app.cursor_paths(), cursor);
    app.set_filter("txt");
    assert_eq!(app.cursor_paths(), cursor);
    app.set_filter("b");
    assert_eq!(app.selection.caret, None);
    assert_eq!(app.selection.anchor, Some(0));
}
#[test]
fn quiet_refresh_preserves_edit_and_filter() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = model();
    listing(&mut app, dir.path(), 0);
    app.set_filter("abc");
    app.edit = Some(InlineEdit {
        kind: EditKind::NewFile,
        text: "draft".into(),
        focus_requested: false,
    });
    app.reload_quiet();
    finish(&mut app, &Context::default());
    assert_eq!(app.edit.unwrap().text, "draft");
    assert_eq!(app.filter, "abc");
}
#[test]
fn watcher_changes_coalesce_until_folder_is_visible_and_idle() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = model();
    let ctx = Context::default();
    listing(&mut app, dir.path(), 0);
    app.listing.loading = true;
    for _ in 0..2 {
        app.task_tx.send(TaskEvent::WatchChanged(0)).unwrap();
    }
    app.drain_events(&ctx);
    assert!(app.refresh_pending);
    app.listing.loading = false;
    app.tabs.push(Tab {
        kind: TabKind::Image("unused".into()),
    });
    app.active_tab = 1;
    app.drain_events(&ctx);
    assert_eq!(app.generation, 0);
    app.active_tab = 0;
    app.drain_events(&ctx);
    finish(&mut app, &ctx);
    assert_eq!(app.generation, 1);
    app.task_tx.send(TaskEvent::WatchChanged(42)).unwrap();
    app.drain_events(&ctx);
    assert!(!app.refresh_pending);
    assert_eq!(app.generation, 1);
}
#[test]
fn stale_open_and_unrelated_op_cannot_change_location() {
    let mut app = model();
    let id = app.register_op("copy", None, false, None);
    app.listing.path = "new".into();
    app.generation = 3;
    app.scan_tx_keep
        .send(ScanEvent::File {
            generation: 2,
            path: "old".into(),
            kind: aperture_core::entry::FileKind::Folder,
        })
        .unwrap();
    app.on_op_done(id, Outcome::Done(String::new()), true, vec![]);
    app.drain_events(&Context::default());
    assert_eq!(app.listing.path, Path::new("new"));
    assert_eq!(app.generation, 3);
}
#[test]
fn successful_history_navigation_updates_restore_path() {
    let root = tempfile::tempdir().unwrap();
    let mut app = model();
    let ctx = Context::default();
    let child = root.path().join("child");
    fs::create_dir(&child).unwrap();
    for path in [root.path(), &child] {
        app.navigate(path.into());
        finish(&mut app, &ctx);
    }
    app.go_back();
    finish(&mut app, &ctx);
    assert_eq!(app.settings.last_path.as_deref(), Some(root.path()));
    app.go_forward();
    finish(&mut app, &ctx);
    assert_eq!(app.settings.last_path, Some(child));
}
#[test]
fn partial_move_keeps_only_unmoved_clipboard_paths() {
    let root = tempfile::tempdir().unwrap();
    let mut app = model();
    let ctx = Context::default();
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    app.listing.path = dest.clone();
    let file = root.path().join("first");
    let missing = root.path().join("missing");
    fs::write(&file, "value").unwrap();
    app.set_clipboard(vec![file, missing.clone()], true, &ctx);
    app.paste();
    app.paste();
    assert_eq!(app.ops.len(), 1);
    finish(&mut app, &ctx);
    assert_eq!(app.clipboard, vec![missing]);
    assert!(app.clipboard_cut);
    assert_eq!(fs::read(dest.join("first")).unwrap(), b"value");
}
#[test]
fn completed_move_cannot_clear_a_new_cut() {
    let mut app = model();
    let ctx = Context::default();
    app.set_clipboard(vec!["same".into()], true, &ctx);
    let id = app.register_op("move", None, false, None);
    app.ops[0].cut_version = Some(app.clipboard_version);
    app.set_clipboard(vec!["same".into()], true, &ctx);
    app.on_op_done(id, Outcome::Done(String::new()), true, vec!["same".into()]);
    assert_eq!(app.clipboard, vec![PathBuf::from("same")]);
}

#[test]
fn reveal_selects_download_without_launching_or_changing_restore_path() {
    let root = tempfile::tempdir().unwrap();
    let mut app = model();
    let item = root.path().join("download #1.png");
    fs::write(&item, []).unwrap();
    fs::write(root.path().join("another"), []).unwrap();
    app.start_request(crate::Startup::Reveal {
        folder: root.path().into(),
        items: vec![item.clone()],
        properties: false,
    });
    finish(&mut app, &Context::default());
    assert_eq!(app.visible_selected_paths(), vec![item.clone()]);
    assert_eq!(app.cursor_paths(), [Some(item.clone()), Some(item)]);
    assert!(app.scroll_to_reveal);
    assert_eq!(app.tabs.len(), 1);
    assert!(app.opening.is_none());
    assert!(app.settings.last_path.is_none());
    app.reload_quiet();
    finish(&mut app, &Context::default());
    assert!(app.settings.last_path.is_none());
}

#[test]
fn cancelled_cut_remains_ready_to_retry() {
    let mut app = model();
    let ctx = Context::default();
    let paths = vec![PathBuf::from("a"), PathBuf::from("b")];
    app.set_clipboard(paths.clone(), true, &ctx);
    let id = app.register_op("Moving…", None, true, Some(Default::default()));
    app.ops[0].cut_version = Some(app.clipboard_version);
    app.on_op_done(
        id,
        Outcome::Cancelled("Move cancelled. Originals restored."),
        true,
        vec![],
    );
    assert_eq!(app.clipboard, paths);
    assert!(app.clipboard_cut);
    assert!(app.ops.is_empty());
    assert!(app.refresh_pending);
}

fn drain_until(app: &mut ApertureApp, done: impl Fn(&ApertureApp) -> bool) {
    let ctx = Context::default();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        app.drain_events(&ctx);
        if done(app) {
            return;
        }
        assert!(
            Instant::now() < until,
            "Timed out waiting for folder update"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn live_download_updates_size_without_restarting_scan_or_clearing_counts() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("folder");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("child"), []).unwrap();
    let file = root.path().join("download.part");
    fs::write(&file, []).unwrap();
    let mut app = model();
    app.navigate(root.path().to_owned());
    drain_until(&mut app, |a| {
        a.listing.loaded
            && a.watcher.lock().unwrap().is_some()
            && a.listing.entries[0].item_count() == Some(1)
    });
    let generation = app.generation;
    for size in [10, 20, 40] {
        fs::write(&file, vec![1; size]).unwrap();
        drain_until(&mut app, |a| {
            assert_eq!(a.listing.entries[0].item_count(), Some(1));
            assert_eq!(a.generation, generation);
            a.listing.total_size == size as u64
        });
    }
    fs::rename(file, root.path().join("done")).unwrap();
    drain_until(&mut app, |a| {
        assert_eq!(a.listing.entries[0].item_count(), Some(1));
        a.listing.name_at(1) == "done"
    });
}

#[test]
fn visible_child_count_changes_from_parent_without_scan() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("downloads");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(".hidden"), []).unwrap();
    let mut app = model();
    app.view_params = Some(ViewParams {
        rect: Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(900.0, 480.0)),
        grid_cols: 4,
        list_row_h: 32.0,
        grid_row_h: 130.0,
    });
    app.navigate(root.path().to_owned());
    drain_until(&mut app, |a| {
        a.listing.loaded && a.listing.entries[0].item_count() == Some(0)
    });
    let generation = app.generation;
    let file = dir.join("item");
    for expected in [1, 0] {
        if expected == 1 {
            fs::write(&file, []).unwrap();
        } else {
            fs::remove_file(&file).unwrap();
        }
        drain_until(&mut app, |a| {
            assert_eq!(a.generation, generation);
            let count = a.listing.entries[0]
                .item_count()
                .expect("count must stay visible");
            count == expected
        });
        app.settings.view_mode = ViewMode::Icons;
    }
    app.toggle_hidden();
    drain_until(&mut app, |a| {
        !a.listing.loading && a.listing.entries[0].item_count() == Some(1)
    });
}

#[test]
fn same_folder_move_is_silent_and_keeps_cut_available() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = model();
    let ctx = Context::default();
    let file = dir.path().join("notes");
    fs::write(&file, "hello").unwrap();
    app.listing.path = dir.path().to_owned();
    app.set_clipboard(vec![file.clone()], true, &ctx);
    app.toast = None;
    app.paste();
    finish(&mut app, &ctx);
    assert!(app.toast.is_none());
    assert!(app.clipboard_cut);
    assert_eq!(app.clipboard, [file]);
    let dest = dir.path().join("other");
    fs::create_dir(&dest).unwrap();
    app.listing.path = dest.clone();
    app.paste();
    finish(&mut app, &ctx);
    assert!(app.toast.is_some());
    assert_eq!(fs::read(dest.join("notes")).unwrap(), b"hello");
}

#[test]
fn trash_keeps_keyboard_position_across_watcher_and_worker_refreshes() {
    use aperture_core::settings::ViewMode;
    for (mode, delta) in [
        (ViewMode::List, 1),
        (ViewMode::Icons, 1),
        (ViewMode::Icons, 3),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = model();
        app.settings.view_mode = mode;
        for i in 0..12 {
            fs::write(dir.path().join(format!("row{i:02}")), []).unwrap();
        }
        listing(&mut app, dir.path(), 0);
        app.move_caret(5, false);
        app.focus_after_trash();
        fs::remove_file(dir.path().join("row05")).unwrap();
        for _ in 0..2 {
            listing(&mut app, dir.path(), 0);
            assert_eq!(app.selection.caret, Some(5));
            assert_eq!(app.selection.anchor, Some(5));
            assert!(app.visible_selected_paths().is_empty());
        }
        app.move_caret(delta, false);
        assert_eq!(
            app.visible_selected_paths(),
            [dir.path().join(format!("row{:02}", 6 + delta))]
        );
    }
}

#[test]
fn trash_skips_selected_rows_and_handles_filtered_tail_and_empty_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = model();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "other"] {
        fs::write(dir.path().join(name), []).unwrap();
    }
    listing(&mut app, dir.path(), 0);
    app.set_filter("txt");
    app.select_single(3);
    app.move_caret(-1, true);
    let paths = app.visible_selected_paths();
    app.focus_after_trash();
    for path in paths {
        fs::remove_file(path).unwrap();
    }
    listing(&mut app, dir.path(), 0);
    assert_eq!(app.selection.caret, Some(1));
    app.move_caret(-1, true);
    assert_eq!(app.visible_selected_paths().len(), 2);
    app.focus_after_trash();
    assert_eq!(app.selection.caret, None);
    assert_eq!(app.selection.anchor, None);
}

#[test]
fn folder_popup_switches_in_one_click_in_both_views() {
    use aperture_core::settings::ViewMode;
    use egui::{Event, PointerButton, pos2};
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    for mode in [ViewMode::List, ViewMode::Icons] {
        let mut app = model();
        listing(&mut app, root.path(), 0);
        app.settings.view_mode = mode;
        let window = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(900.0, 640.0));
        let ctx = Context::default();
        crate::fonts::install(&ctx);
        let frame = |app: &mut ApertureApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                app.paint(ui);
            });
            out.textures_delta.clear();
        };
        let click = |app: &mut ApertureApp, pos, button| {
            for pressed in [true, false] {
                frame(
                    app,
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
        };
        frame(&mut app, vec![]);
        let view = app.view_params.unwrap();
        let first = view.rect.min + Vec2::new(30., 12.);
        let second = match mode {
            ViewMode::List => pos2(view.rect.right() - 70., first.y + view.list_row_h),
            ViewMode::Icons => first + Vec2::new(view.rect.width() / view.grid_cols as f32, 0.),
        };
        click(&mut app, first, PointerButton::Secondary);
        assert_eq!(
            app.popup.as_ref().unwrap().folder_target,
            app.path_at_visible(0)
        );
        frame(&mut app, vec![]);
        click(&mut app, second, PointerButton::Primary);
        assert!(app.is_selected_visible(1));
        assert_eq!(
            app.popup.as_ref().unwrap().folder_target,
            app.path_at_visible(1)
        );
        frame(&mut app, vec![]);
        click(&mut app, first, PointerButton::Secondary);
        assert!(app.is_selected_visible(0));
        assert_eq!(
            app.popup.as_ref().unwrap().folder_target,
            app.path_at_visible(0)
        );
        frame(&mut app, vec![]);
        click(
            &mut app,
            view.rect.max - Vec2::splat(15.),
            PointerButton::Primary,
        );
        assert!(app.popup.is_none());
        frame(&mut app, vec![]);
        click(&mut app, first, PointerButton::Secondary);
        frame(&mut app, vec![]);
        click(&mut app, second, PointerButton::Primary);
        // No idle frame between switching and using the new menu.
        let menu = app.popup.as_ref().unwrap();
        let copy_y = menu
            .items
            .iter()
            .take_while(|item| item.label != "Copy")
            .map(|item| if item.is_separator() { 9. } else { 30. })
            .sum::<f32>();
        let copy = menu.pos + Vec2::new(30., copy_y + 15.);
        click(&mut app, copy, PointerButton::Primary);
        assert_eq!(app.clipboard, [root.path().join("b")]);
        assert!(app.popup.is_none());
    }
}
