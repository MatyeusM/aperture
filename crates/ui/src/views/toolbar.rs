//! Browser toolbar: navigation buttons, breadcrumbs doubling as the
//! location/filter editor, view toggles, sort and more menus.
//! Mirrors `BrowserToolbar.qml` + `Breadcrumbs.qml`.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{Align2, Frame, Id, Key, Rect, TextEdit, pos2, vec2};

use aperture_core::settings::{ThemeMode, ViewMode};
use aperture_core::sort::SortKey;

use crate::app::ApertureApp;
use crate::shapes;
use crate::state::{MenuAction, MenuEntry, Popup};
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_XL, font};
use crate::views::{child, paint_text};

pub const TOOLBAR_H: f32 = 46.0;

fn is_path_like(text: &str) -> bool {
    let text = text.trim();
    text.starts_with('/')
        || text.starts_with('~')
        || text.starts_with("./")
        || text.starts_with("../")
}

#[derive(Debug, Clone)]
pub struct Crumb {
    pub label: String,
    pub path: PathBuf,
    pub ellipsis: bool,
}

/// Breadcrumb segments for `path` (home collapsed to `~`, deep paths
/// collapsed to first … last five). Pure string work.
pub fn build_crumbs(path: &str, home: &str) -> Vec<Crumb> {
    let current = path.trim_end_matches('/');
    if current.is_empty() {
        return Vec::new();
    }
    let home = home.trim_end_matches('/');
    let mut list: Vec<Crumb> = Vec::new();
    let rest = if !home.is_empty() && (current == home || current.starts_with(&format!("{home}/")))
    {
        list.push(Crumb {
            label: "~".into(),
            path: PathBuf::from(home),
            ellipsis: false,
        });
        if current == home {
            String::new()
        } else {
            current[home.len() + 1..].to_owned()
        }
    } else {
        list.push(Crumb {
            label: "/".into(),
            path: PathBuf::from("/"),
            ellipsis: false,
        });
        current.trim_start_matches('/').to_owned()
    };
    let mut base = list[0].path.clone();
    for part in rest.split('/').filter(|part| !part.is_empty()) {
        base = if base.as_os_str() == "/" {
            PathBuf::from(format!("/{part}"))
        } else {
            base.join(part)
        };
        list.push(Crumb {
            label: part.to_owned(),
            path: base.clone(),
            ellipsis: false,
        });
    }
    if list.len() > 7 {
        let mut out = vec![
            list[0].clone(),
            Crumb {
                label: "…".into(),
                path: PathBuf::new(),
                ellipsis: true,
            },
        ];
        out.extend(list[list.len() - 5..].iter().cloned());
        out
    } else {
        list
    }
}

impl ApertureApp {
    pub fn open_path_editor(&mut self) {
        self.path_text = self.listing.path.display().to_string();
        self.path_editing = true;
        self.path_focus_pending = true;
    }

    pub fn cancel_path_edit(&mut self) {
        self.set_filter("");
        self.path_editing = false;
    }

    fn accept_path_edit(&mut self) {
        let text = self.path_text.trim().to_owned();
        if text.is_empty() {
            self.cancel_path_edit();
            return;
        }
        if is_path_like(&text) {
            self.set_filter("");
            self.path_editing = false;
            let target = self.expand_path(&text);
            self.navigate(target);
        } else if self.visible_count() == 1 {
            // Sole match: capture it before clearing the filter (the
            // unfiltered listing would open the wrong row).
            let path = self.path_at_visible(0);
            let kind = self.kind_at_visible(0);
            self.set_filter("");
            self.path_editing = false;
            if let (Some(path), Some(kind)) = (path, kind) {
                self.open_classified(path, kind);
            }
        } else {
            self.path_editing = false;
        }
    }

    pub fn paint_toolbar(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, _dt: Duration) -> bool {
        let p = self.tokens.palette;
        let btn = 32.0;
        let cy = rect.center().y;
        let mut x = rect.min.x + 12.0;

        let nav = [
            ("arrow-left", "Back", self.can_go_back()),
            ("arrow-right", "Forward", self.can_go_forward()),
            ("arrow-up", "Parent folder", self.can_go_up()),
        ];
        for (icon, label, enabled) in nav {
            let r = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
            let resp = self.icon_button(ui, r, icon, label, 18.0, p.text, false, enabled);
            if resp.clicked() && enabled {
                match label {
                    "Back" => self.go_back(),
                    "Forward" => self.go_forward(),
                    _ => self.go_up(),
                }
            }
            x += btn + 12.0;
        }

        // Breadcrumbs / location editor fill the middle.
        let right_buttons = 5.0 * btn + 4.0 * 12.0;
        let crumbs_rect = Rect::from_min_size(
            pos2(x, cy - 15.0),
            vec2((rect.max.x - 8.0 - right_buttons - x).max(80.0), 30.0),
        );
        self.paint_breadcrumbs(ui, crumbs_rect);
        x = rect.max.x - 8.0 - right_buttons;

        let toggles = [
            ("eye", "Show hidden files", self.settings.show_hidden),
            (
                "view-list",
                "List view",
                self.settings.view_mode == ViewMode::List,
            ),
            (
                "view-grid",
                "Icons view",
                self.settings.view_mode == ViewMode::Icons,
            ),
        ];
        for (icon, label, active) in toggles {
            let r = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
            let resp = self.icon_button(ui, r, icon, label, 18.0, p.text, active, true);
            if resp.clicked() {
                match label {
                    "Show hidden files" => self.toggle_hidden(),
                    "List view" => self.set_view_mode(ViewMode::List),
                    _ => self.set_view_mode(ViewMode::Icons),
                }
            }
            x += btn + 12.0;
        }

        let sort_rect = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
        if self
            .icon_button(ui, sort_rect, "sort", "Sort", 18.0, p.text, false, true)
            .clicked()
        {
            self.popup = Some(self.sort_menu(pos2(sort_rect.min.x, sort_rect.max.y + 2.0)));
        }
        x += btn + 12.0;
        let more_rect = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
        if self
            .icon_button(
                ui,
                more_rect,
                "dots-vertical",
                "More",
                18.0,
                p.text,
                false,
                true,
            )
            .clicked()
        {
            self.popup = Some(self.more_menu(pos2(more_rect.min.x, more_rect.max.y + 2.0)));
        }
        false
    }

    fn paint_breadcrumbs(&mut self, ui: &mut eframe::egui::Ui, rect: Rect) {
        let p = self.tokens.palette;

        if self.path_editing {
            let mut child_ui = child(ui, rect);
            let painter = ui.painter();
            let focused_border = p.focus;
            shapes::fill_rect(painter, rect, p.surface_raised);
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, p.border);
            let text_id = Id::unique("location-edit");
            if self.path_focus_pending {
                ui.ctx().memory_mut(|m| m.request_focus(text_id));
                self.path_focus_pending = false;
            }
            let edit = TextEdit::singleline(&mut self.path_text)
                .id(text_id)
                .desired_width(rect.width())
                .font(font(FONT_BASE, F_MEDIUM))
                .text_color(p.text)
                .frame(Frame::NONE);
            let resp = child_ui.add(edit);
            if resp.gained_focus() {
                let text = self.path_text.clone();
                crate::views::select_text_range(
                    ui.ctx(),
                    text_id,
                    eframe::egui::text_selection::CCursorRange::select_all_str(&text),
                );
            }
            let border_color = if resp.has_focus() {
                focused_border
            } else {
                p.border
            };
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, border_color);
            if resp.changed() {
                let text = self.path_text.clone();
                if is_path_like(&text) {
                    self.set_filter("");
                } else {
                    self.set_filter(&text);
                }
            }
            let enter = ui.ctx().input(|i| i.key_pressed(Key::Enter));
            let escape = ui.ctx().input(|i| i.key_pressed(Key::Escape));
            // TextEdit surrenders focus on Enter before we see the
            // response, so accept on was-focused (has or just lost).
            let was_focused = resp.has_focus() || resp.lost_focus();
            if escape && was_focused {
                self.cancel_path_edit();
                ui.ctx().memory_mut(|m| m.surrender_focus(text_id));
            } else if enter && was_focused {
                self.accept_path_edit();
            } else if resp.lost_focus() && self.path_editing {
                self.cancel_path_edit();
            }
            return;
        }

        let painter = ui.painter();
        let crumbs = build_crumbs(
            &self.listing.path.display().to_string(),
            &self.system.home_dir.display().to_string(),
        );
        let last = crumbs.len().saturating_sub(1);
        let mut x = rect.min.x;
        let sep_font = font(FONT_XL, F_SEMIBOLD);
        for (index, crumb) in crumbs.iter().enumerate() {
            if index > 0 {
                let sep_w = shapes::text_width(painter, "›", &sep_font);
                paint_text(
                    painter,
                    pos2(x + sep_w / 2.0, rect.center().y - 2.0),
                    Align2::CENTER_CENTER,
                    "›",
                    &sep_font,
                    p.text_muted,
                );
                x += sep_w;
            }
            let label_font = font(FONT_BASE, F_SEMIBOLD);
            let w = shapes::text_width(painter, &crumb.label, &label_font) + 8.0;
            let btn = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height()));
            let is_last = index == last;
            let label_color = if is_last {
                p.accent
            } else if crumb.ellipsis {
                p.text_muted
            } else {
                p.text
            };
            let resp = self.flat_text_button(ui, btn, &crumb.label, label_color, &label_font);
            if resp.clicked() {
                if is_last {
                    self.open_path_editor();
                } else if !crumb.path.as_os_str().is_empty() {
                    let path = crumb.path.clone();
                    self.execute_menu_action(MenuAction::Navigate(path), ui.ctx());
                }
            }
            if resp.secondary_clicked() && !crumb.path.as_os_str().is_empty() {
                let path = crumb.path.clone();
                self.popup = Some(Popup {
                    pos: pos2(btn.min.x, btn.max.y + 2.0),
                    items: vec![
                        MenuEntry::item("Copy path", MenuAction::CopyPath(path.clone())),
                        MenuEntry::item(
                            "Open terminal here",
                            MenuAction::OpenTerminal(path.clone()),
                        ),
                        MenuEntry::item("Open in new window", MenuAction::OpenNewWindow(path)),
                    ],
                });
            }
            x += w;
        }
    }

    pub fn sort_menu(&self, pos: eframe::egui::Pos2) -> Popup {
        let key = self.settings.sort_key;
        let dir_label = if self.settings.sort_ascending {
            "Descending"
        } else {
            "Ascending"
        };
        Popup {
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
            items.push(MenuEntry::item("Open", MenuAction::OpenRow(vi)));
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
            items.push(MenuEntry::item(label, MenuAction::OpenRow(vi)));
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
            items.push(MenuEntry::item("Rename", MenuAction::RenameRow(vi)));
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
                    MenuAction::CreateArchiveRow(vi),
                ));
            }
        }
        items.push(MenuEntry::separator());
        if !is_multi {
            items.push(MenuEntry::item(
                "Properties",
                MenuAction::ShowProperties(path),
            ));
        }
        Some(Popup { pos, items })
    }

    pub fn empty_menu(&self, pos: eframe::egui::Pos2) -> Popup {
        Popup {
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
