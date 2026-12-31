//! One active popup. Only menu triggers can claim an outside click, so
//! dismissing a menu never activates a normal button behind it.
use crate::state::{MenuAction, MenuOrigin, Popup};
use eframe::egui::{Context, Id, Key, Pos2, Response};

#[derive(Default)]
pub(crate) struct MenuController {
    current: Option<Popup>,
    outside: Option<OutsideClick>,
}

enum OutsideClick {
    Context(Pos2),
    Primary(Pos2, MenuOrigin),
}

impl MenuController {
    pub fn current(&self) -> Option<&Popup> {
        self.current.as_ref()
    }

    pub fn show(&mut self, popup: Popup) {
        self.outside = None;
        self.current = Some(popup);
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn backdrop_id() -> Id {
        Id::unique("popup-outside")
    }

    pub fn row_id(index: usize) -> Id {
        Id::unique(("popup-item", index))
    }

    /// egui routes input using the previous pass. Decide what stays open
    /// before registering any hit targets for the next press.
    pub fn begin(&mut self, ctx: &Context) -> Option<MenuAction> {
        self.outside = None;
        let popup = self.current.as_ref()?;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close();
            return None;
        }
        for (index, item) in popup.items.iter().enumerate() {
            if item.enabled
                && !item.is_separator()
                && ctx
                    .read_response(Self::row_id(index))
                    .is_some_and(|r| r.clicked())
            {
                let action = item.action.clone();
                self.close();
                return Some(action);
            }
        }
        let response = ctx.read_response(Self::backdrop_id())?;
        let pos = response.interact_pointer_pos()?;
        if response.secondary_clicked() {
            self.close();
            self.outside = Some(OutsideClick::Context(pos));
        } else if response.clicked() {
            let origin = self.current.take()?.origin;
            self.outside = Some(OutsideClick::Primary(pos, origin));
        }
        None
    }

    pub fn context_click(&self, resp: &Response) -> Option<Pos2> {
        if resp.secondary_clicked() {
            return resp.interact_pointer_pos();
        }
        match self.outside {
            Some(OutsideClick::Context(pos)) if resp.interact_rect.contains(pos) => Some(pos),
            _ => None,
        }
    }

    pub fn button_clicked(&self, resp: &Response, button: MenuOrigin) -> bool {
        resp.clicked()
            || matches!(&self.outside, Some(OutsideClick::Primary(pos, old))
            if *old != button && resp.interact_rect.contains(*pos))
    }

    pub fn previous_folder(&self, resp: &Response) -> Option<&std::path::Path> {
        match &self.outside {
            Some(OutsideClick::Primary(pos, MenuOrigin::Folder(path)))
                if resp.interact_rect.contains(*pos) =>
            {
                Some(path)
            }
            _ => None,
        }
    }
}
