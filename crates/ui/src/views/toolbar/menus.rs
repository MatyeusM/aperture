//! Toolbar popup menus: sort, more, per-file, and empty-area.

use aperture_core::settings::ThemeMode;
use aperture_core::sort::SortKey;

use crate::app::ApertureApp;
use crate::state::{MenuAction, MenuEntry, MenuOrigin, Popup};

impl ApertureApp {
    pub fn sort_menu(&self, pos: eframe::egui::Pos2) -> Popup {
        let key = self.settings.sort_key;
        let dir_label = if self.settings.sort_ascending {
            "Descending"
        } else {
            "Ascending"
        };
        Popup {
            origin: MenuOrigin::Sort,
            pos,
            items: vec![
                MenuEntry::checkable(
                    "Name",
                    key == SortKey::Name,
                    MenuAction::SortBy(SortKey::Name),
                ),
                MenuEntry::checkable(
                    "Size",
                    key == SortKey::Size,
                    MenuAction::SortBy(SortKey::Size),
                ),
                MenuEntry::checkable(
                    "Modified",
                    key == SortKey::Modified,
                    MenuAction::SortBy(SortKey::Modified),
                ),
                MenuEntry::checkable(
                    "Kind",
                    key == SortKey::Kind,
                    MenuAction::SortBy(SortKey::Kind),
                ),
                MenuEntry::separator(),
                MenuEntry::item(dir_label, MenuAction::ToggleSortOrder),
            ],
        }
    }

    pub fn more_menu(&self, pos: eframe::egui::Pos2) -> Popup {
        let here = self.listing.path.clone();
        let mode = self.settings.theme;
        let size = self.settings.icon_size;
        Popup {
            origin: MenuOrigin::More,
            pos,
            items: vec![
                MenuEntry::item("Open terminal here", MenuAction::OpenTerminal(here.clone())),
                MenuEntry::item("Properties", MenuAction::ShowProperties(here)),
                MenuEntry::separator(),
                MenuEntry::checkable(
                    "Theme: System",
                    mode == ThemeMode::System,
                    MenuAction::SetTheme(ThemeMode::System),
                ),
                MenuEntry::checkable(
                    "Theme: Dark",
                    mode == ThemeMode::Dark,
                    MenuAction::SetTheme(ThemeMode::Dark),
                ),
                MenuEntry::checkable(
                    "Theme: Light",
                    mode == ThemeMode::Light,
                    MenuAction::SetTheme(ThemeMode::Light),
                ),
                MenuEntry::checkable("Icon size: 64 px", size == 64, MenuAction::SetIconSize(64)),
                MenuEntry::checkable("Icon size: 96 px", size == 96, MenuAction::SetIconSize(96)),
                MenuEntry::checkable(
                    "Icon size: 128 px",
                    size == 128,
                    MenuAction::SetIconSize(128),
                ),
                MenuEntry::separator(),
                MenuEntry::item("Keyboard shortcuts", MenuAction::ShowShortcuts),
            ],
        }
    }

    pub(crate) fn handle_item_menu(
        &mut self,
        vi: usize,
        resp: &eframe::egui::Response,
        rect: eframe::egui::Rect,
    ) {
        let switch = self.menus.previous_folder(resp).is_some_and(|old| {
            self.kind_at_visible(vi) == Some(aperture_core::entry::FileKind::Folder)
                && self.path_at_visible(vi).as_deref() != Some(old)
        });
        if !switch && self.menus.context_click(resp).is_none() {
            return;
        }
        let pos = eframe::egui::pos2(rect.min.x + 12.0, rect.max.y);
        if !self.is_selected_visible(vi) {
            self.select_single(vi);
        }
        if let Some(menu) = self.file_menu(vi, pos) {
            self.menus.show(menu);
        }
    }

    /// Right-click file menu (built per target row).
    pub fn file_menu(&self, vi: usize, pos: eframe::egui::Pos2) -> Option<Popup> {
        let path = self.path_at_visible(vi)?;
        let is_dir = self.kind_at_visible(vi) == Some(aperture_core::entry::FileKind::Folder);
        let is_archive = self.kind_at_visible(vi) == Some(aperture_core::entry::FileKind::Archive);
        let is_image = self.kind_at_visible(vi) == Some(aperture_core::entry::FileKind::Image);
        let is_desktop = self.kind_at_visible(vi) == Some(aperture_core::entry::FileKind::Desktop);
        let is_multi = self.selection.paths.len() > 1;
        let is_exe = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .is_some_and(|e| matches!(e.as_str(), "exe" | "msi" | "bat" | "cmd" | "com"));
        let mut items: Vec<MenuEntry> = Vec::new();
        if !is_multi && (is_dir || is_archive || is_image || is_desktop) {
            items.push(MenuEntry::item("Open", MenuAction::OpenRow(path.clone())));
        } else if !is_multi && !is_dir {
            let app_name = if is_exe {
                Some("Wine".to_string())
            } else if is_desktop {
                None
            } else {
                aperture_core::desktop::default_app_name(&path)
            };
            let label = match &app_name {
                Some(name) => format!("Open with {name}"),
                None => "Open with default application".into(),
            };
            items.push(MenuEntry::item(label, MenuAction::OpenRow(path.clone())));
        }
        if !is_multi && is_dir {
            items.push(MenuEntry::item(
                "Open in New Window",
                MenuAction::OpenNewWindow(path.clone()),
            ));
        }
        if !is_multi && is_archive {
            items.push(MenuEntry::item(
                "Extract here…",
                MenuAction::ExtractHere(path.clone()),
            ));
        }
        items.push(MenuEntry::separator());
        items.push(MenuEntry::item("Cut", MenuAction::CopySelection(true)));
        items.push(MenuEntry::item("Copy", MenuAction::CopySelection(false)));
        items.push(MenuEntry::item("Paste", MenuAction::Paste));
        items.push(MenuEntry::separator());
        if self.is_trash() {
            items.push(MenuEntry::item("Restore", MenuAction::RestoreSelection));
            items.push(MenuEntry::item(
                "Delete permanently",
                MenuAction::DeletePermanentSelection,
            ));
        } else {
            items.push(MenuEntry::item("Move to trash", MenuAction::TrashSelection));
        }
        items.push(MenuEntry::separator());
        if !is_multi && !self.is_trash() {
            items.push(MenuEntry::item(
                "Rename",
                MenuAction::RenameRow(path.clone()),
            ));
        }
        if (is_dir || is_multi) && !self.is_trash() {
            if is_multi {
                items.push(MenuEntry::item(
                    "Create Archive",
                    MenuAction::CreateArchiveSelection,
                ));
            } else {
                items.push(MenuEntry::item(
                    "Create Archive",
                    MenuAction::CreateArchiveRow(path.clone()),
                ));
            }
        }
        items.push(MenuEntry::separator());
        if !is_multi {
            items.push(MenuEntry::item(
                "Properties",
                MenuAction::ShowProperties(path.clone()),
            ));
        }
        Some(Popup {
            origin: if is_dir {
                MenuOrigin::Folder(path)
            } else {
                MenuOrigin::Context
            },
            pos,
            items,
        })
    }

    pub fn empty_menu(&self, pos: eframe::egui::Pos2) -> Popup {
        Popup {
            origin: MenuOrigin::Context,
            pos,
            items: vec![
                MenuEntry::item("New Folder", MenuAction::NewFolder),
                MenuEntry::item("New File", MenuAction::NewFile),
                MenuEntry::separator(),
                MenuEntry::item(
                    "Properties",
                    MenuAction::ShowProperties(self.listing.path.clone()),
                ),
            ],
        }
    }
}
