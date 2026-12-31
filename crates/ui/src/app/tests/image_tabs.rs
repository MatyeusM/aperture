use super::*;

fn images(root: &Path) -> [PathBuf; 2] {
    [("first", 3), ("second", 7)].map(|(folder, width)| {
        let dir = root.join(folder);
        fs::create_dir(&dir).unwrap();
        let path = dir.join("same.png");
        image::RgbaImage::new(width, 2).save(&path).unwrap();
        path
    })
}

fn check_image(app: &mut ApertureApp, ctx: &Context, path: &Path, width: u32) {
    assert!(matches!(&app.active_tab().kind, TabKind::Image(p) if p == path));
    assert_eq!(app.viewer_path.as_deref(), Some(path));
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.viewer_loading {
        assert!(Instant::now() < deadline);
        app.drain_events(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        app.viewer_tex.as_ref().unwrap().resolution(),
        [width as usize, 2]
    );
}

#[test]
fn closing_active_image_loads_the_remaining_tab_in_either_direction() {
    for close_first in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let [a, b] = images(root.path());
        let mut app = model();
        let ctx = Context::default();
        app.open_image_tab(a.clone());
        check_image(&mut app, &ctx, &a, 3);
        app.open_image_tab(b.clone());
        check_image(&mut app, &ctx, &b, 7);
        if close_first {
            app.activate_tab(1);
            check_image(&mut app, &ctx, &a, 3);
        }
        let closed = app.viewer_path.clone().unwrap();
        app.close_tab(app.active_tab);
        assert!(app.viewer_tex.is_none());
        let (remaining, width) = if close_first { (&b, 7) } else { (&a, 3) };
        check_image(&mut app, &ctx, remaining, width);
        app.task_tx
            .send(crate::worker::TaskEvent::ImageLoaded {
                path: closed,
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            })
            .unwrap();
        app.drain_events(&ctx);
        check_image(&mut app, &ctx, remaining, width);
    }
}

#[test]
fn reopening_an_existing_image_activates_it_and_background_close_keeps_its_texture() {
    let root = tempfile::tempdir().unwrap();
    let [a, b] = images(root.path());
    let mut app = model();
    let ctx = Context::default();
    app.open_image_tab(a.clone());
    app.open_image_tab(b.clone());
    app.activate_tab(0);
    app.open_image_tab(a.clone());
    assert_eq!(app.tabs.len(), 3);
    check_image(&mut app, &ctx, &a, 3);
    app.activate_tab(2);
    check_image(&mut app, &ctx, &b, 7);
    let id = app.viewer_tex.as_ref().unwrap().id();
    app.close_tab(1);
    check_image(&mut app, &ctx, &b, 7);
    assert_eq!(app.viewer_tex.as_ref().unwrap().id(), id);
    app.close_tab(1);
    assert!(app.is_browser_active());
    assert!(app.viewer_path.is_none());
    assert!(app.viewer_tex.is_none());
}
