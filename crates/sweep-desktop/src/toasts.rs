//! Worker messages shown as a queue of toasts, so one no longer replaces another.

use crate::worker::Notice;
use crate::{ACT_TOAST_BASE, SLOTS, SweepMsg, msg};
use eayui_components::{ToastManager, ToastPosition, ToastSpec, ToastTone};
use eayui_core::{EayTheme, NodeId, UiArena};

pub struct Toasts {
    queue: ToastManager,
    /// Ids pushed and not closed yet: action ids only carry `id % SLOTS`.
    ids: Vec<u64>,
}

impl Default for Toasts {
    fn default() -> Self {
        Self {
            queue: ToastManager::new(ToastPosition::BottomRight),
            ids: Vec::new(),
        }
    }
}

fn dismiss_msg(id: u64) -> SweepMsg {
    msg(ACT_TOAST_BASE + id % SLOTS)
}

impl Toasts {
    /// Queues `notices` and moves the timers on. `secs == 0` keeps toasts until closed.
    pub fn advance(&mut self, arena: &mut UiArena, notices: Vec<Notice>, secs: u64) {
        for n in notices {
            let spec = ToastSpec::new(n.title).message(n.text).tone(if n.ok {
                ToastTone::Success
            } else {
                ToastTone::Warning
            });
            let spec = if secs == 0 {
                spec.persistent()
            } else {
                spec.duration(secs as f32)
            };
            self.ids.push(self.queue.push(spec));
        }
        self.queue.advance(arena, dismiss_msg);
        self.ids.retain(|id| self.queue.contains(*id));
    }

    /// Closes the toast whose action carried `slot`.
    pub fn dismiss(&mut self, slot: u64) {
        if let Some(&id) = self.ids.iter().find(|id| *id % SLOTS == slot) {
            self.queue.dismiss(id);
        }
    }

    pub fn view(&self, arena: &mut UiArena, t: &EayTheme) -> Option<NodeId> {
        self.queue.view(arena, t, dismiss_msg)
    }
}
