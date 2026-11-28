//! Desktop windows and their focus/pointer transitions. The caller applies
//! returned damage, WINSVC updates and client events after this short borrow.
//! Process handles, close acknowledgements and frame leases live with clients.
use super::window::{self, Kind, ResizeHandle, Window};
use crate::{
    input::event::{Target, WindowPart},
    windows::slots::{Slots, WindowBits, INITIAL},
    render::geometry::{self, Dirty, Rect},
    shell::style::TASKBAR_H,
};

#[derive(Default, Debug)]
pub struct Changes {
    pub dirty: WindowBits,
    pub geometry: WindowBits,
    pub resized: WindowBits,
    pub minimized: WindowBits,
    pub restored: WindowBits,
    pub maximized: WindowBits,
    pub focus_lost: Option<usize>,
    pub focus_gained: Option<usize>,
    pub focus_mirror: Option<usize>,
    pub previous_frame: Option<Rect>,
    pub taskbar: bool,
    pub full_damage: bool,
    pub client_pointer_down: Option<usize>,
}
/// The taskbar belongs to the primary output; windows can span the desktop.
#[derive(Clone, Copy)]
pub struct DisplayBounds {
    pub desktop: Rect,
    pub taskbar: Rect,
}
impl DisplayBounds {
    pub fn new(desktop: Rect, primary_width: i32, primary_height: i32) -> Self {
        Self {
            desktop,
            taskbar: geometry::taskbar(primary_width, primary_height, TASKBAR_H).rect,
        }
    }
}
impl Changes {
    pub fn invalidate(&self, windows: &Controller, bounds: DisplayBounds, dirty: &mut Dirty) {
        if let Some(before) = self.previous_frame {
            dirty.invalidate(before);
        }
        for (i, window) in windows.windows().iter().enumerate() {
            if self.dirty.contains(i) {
                dirty.invalidate(window.frame_surface().rect);
            }
        }
        if self.taskbar {
            dirty.invalidate(bounds.taskbar);
        }
        if self.full_damage {
            dirty.invalidate(bounds.desktop);
        }
    }
}

#[derive(Clone, Copy)]
enum Pointer {
    Drag {
        index: usize,
        grab_x: i32,
        grab_y: i32,
        last: (i32, i32),
    },
    Resize {
        index: usize,
        handle: ResizeHandle,
        start: Rect,
        mouse: (i32, i32),
        last: (i32, i32),
    },
}
impl Pointer {
    fn index(self) -> usize {
        match self {
            Self::Drag { index, .. } | Self::Resize { index, .. } => index,
        }
    }
}
pub struct Controller {
    windows: Slots<Window>,
    active: usize,
    order: alloc::vec::Vec<usize>,
    taskbar_anchor: Option<(usize, window::WindowId)>,
    keyboard_focus: Target,
    pointer: Option<Pointer>,
}
impl Default for Controller {
    fn default() -> Self {
        let windows = Slots::from_fn(INITIAL, Self::empty_window);
        Self {
            windows,
            active: 0,
            order: (0..INITIAL).collect(),
            taskbar_anchor: None,
            keyboard_focus: Target::None,
            pointer: None,
        }
    }
}
/// A window is opaque over its frame. Ignore hidden and minimized entries of
/// the same top-to-bottom stack used by input routing and composition.
pub(crate) fn covered_in_stack(
    windows: &[Window],
    index: usize,
    stack: impl Iterator<Item = usize>,
    damage: Rect,
) -> bool {
    let Some(window) = windows.get(index) else { return false };
    if !window.visible() || window.minimized() { return false; }
    let Some(area) = crate::render::scene::intersect(window.frame_surface().rect, damage) else {
        return false;
    };
    stack.take_while(|&other| other != index).any(|other| {
        let above = &windows[other];
        let frame = above.frame_surface().rect;
        above.visible() && !above.minimized() && frame.x <= area.x && frame.y <= area.y
            && frame.right() >= area.right() && frame.bottom() >= area.bottom()
    })
}
impl Controller {
    fn empty_window(i: usize) -> Window {
        let (kind, rect) = match i {
            0 => (Kind::Terminal, Rect::new(78, 72, 470, 248)),
            1 => (Kind::Manager, Rect::new(620, 110, 450, 250)),
            2 => (Kind::App, Rect::new(680, 160, 430, 240)),
            3 => (Kind::App, Rect::new(520, 250, 430, 240)),
            _ => {
                let step = (i % 12) as i32 * 24;
                (Kind::App, Rect::new(80 + step, 72 + step, 430, 240))
            }
        };
        let mut window = Window::new(kind, rect);
        window.close();
        window
    }
    pub fn reserve(&mut self, len: usize) -> bool {
        if len <= self.windows.len() { return true; }
        self.order.try_reserve(len - self.order.len()).is_ok() && self.windows.reserve(len)
    }
    pub fn ensure(&mut self, len: usize) -> bool {
        if len <= self.windows.len() { return true; }
        if !self.reserve(len) ||
            !self.windows.ensure_with(len, Self::empty_window) { return false; }
        self.order.extend(self.order.len()..len);
        true
    }
    pub fn covered(&self, index: usize, damage: Rect) -> bool {
        covered_in_stack(&self.windows, index, self.stack().rev(), damage)
    }
    /// Bottom to top. Inactive windows keep their relative order.
    pub fn stack(&self) -> impl DoubleEndedIterator<Item=usize> + '_ {
        self.order.iter().copied().filter(|&i| i != self.active)
            .chain(core::iter::once(self.active))
    }
    pub fn taskbar_anchor(&self) -> usize {
        self.taskbar_anchor.filter(|(i, id)| self.windows.get(*i).and_then(Window::id) == Some(*id))
            .map_or(self.active, |(i, _)| i)
    }
    pub fn show_taskbar_page(&mut self, first: usize) {
        self.taskbar_anchor = self.windows.get(first).and_then(Window::id).map(|id| (first, id));
    }
    pub fn target_owner(&self, target: Target) -> Option<window::WindowId> {
        self.windows.get(Self::index_for_target(target)?).and_then(Window::id)
    }
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }
    pub fn window_mut(&mut self, index: usize) -> Option<&mut Window> {
        self.windows.get_mut(index)
    }
    pub fn active(&self) -> usize {
        self.active
    }
    pub fn keyboard_focus(&self) -> Target {
        self.keyboard_focus
    }
    pub fn set_keyboard_focus(&mut self, target: Target) {
        self.keyboard_focus = target;
    }
    pub fn dragged_window(&self) -> Option<usize> {
        match self.pointer {
            Some(Pointer::Drag { index, .. }) => Some(index),
            _ => None,
        }
    }
    pub fn pointer_window(&self) -> Option<usize> {
        self.pointer.map(Pointer::index)
    }
    pub fn window_target(index: usize) -> Target { Target::window(index, WindowPart::Body) }
    pub fn close_target(index: usize) -> Target { Target::window(index, WindowPart::Close) }
    pub fn info_target(index: usize) -> Target { Target::window(index, WindowPart::Info) }
    pub fn min_target(index: usize) -> Target { Target::window(index, WindowPart::Minimize) }
    pub fn taskbar_target(index: usize) -> Target { Target::window(index, WindowPart::Taskbar) }
    pub fn max_target(&self, index: usize) -> Target {
        self.windows.get(index).map_or(Target::None, |w| Target::window(index,
            if w.maximized() { WindowPart::Restore } else { WindowPart::Maximize }))
    }
    pub fn index_for_target(target: Target) -> Option<usize> { target.window_index() }
    pub fn target_for_window(&self, index: usize, x: i32, y: i32) -> Target {
        let Some(win) = self.windows.get(index) else {
            return Target::None;
        };
        if win.close_hit(x, y) {
            Self::close_target(index)
        } else if win.min_hit(x, y) {
            Self::min_target(index)
        } else if win.max_hit(x, y) {
            self.max_target(index)
        } else {
            Self::window_target(index)
        }
    }
    pub fn target_at(&self, x: i32, y: i32) -> Option<Target> {
        self.stack().rev().find(|&i| {
            let win = &self.windows[i];
            win.visible() && !win.minimized() && win.frame_surface().rect.contains(x, y)
        }).map(|index| self.target_for_window(index, x, y))
    }
    pub fn active_target_at(&self, x: i32, y: i32) -> Target {
        let win = &self.windows[self.active];
        if !win.visible() || win.minimized() {
            Target::None
        } else {
            self.target_for_window(self.active, x, y)
        }
    }
    fn bound_gui(&self, index: usize) -> bool {
        self.windows[index].kind() == Kind::App && self.windows[index].instance_id() != 0
    }
    fn hosted_gui(&self, index: usize) -> bool {
        self.bound_gui(index) && self.windows[index].visible() && !self.windows[index].minimized()
    }
    fn activate(&mut self, index: usize, announce_same: bool, change: &mut Changes) {
        self.taskbar_anchor = None;
        let previous = self.active;
        if previous != index {
            if let Some(at) = self.order.iter().position(|&i| i == previous) {
                self.order[at..].rotate_left(1);
            }
            change.full_damage |=
                self.windows[index].fullscreen() || self.windows[previous].fullscreen();
            if self.bound_gui(previous) {
                change.focus_lost = Some(previous);
            }
        }
        self.active = index;
        if (previous != index || announce_same) && self.hosted_gui(index) {
            change.focus_gained = Some(index);
        }
    }
    pub fn focus_or_restore(&mut self, index: usize) -> Changes {
        let mut change = Changes::default();
        if index >= self.windows.len() {
            return change;
        }
        // The active slot can remain unchanged while its window is minimized.
        // In that case restore really regains input focus and needs a gain
        // event even though activate() sees the same slot number.
        let had_input_focus = self.active == index
            && self.hosted_gui(index)
            && self.keyboard_focus == Self::window_target(index);
        change.dirty.insert(self.active);
        change.dirty.insert(index);
        self.windows[index].restore();
        self.activate(index, !had_input_focus, &mut change);
        self.keyboard_focus = Self::window_target(index);
        change.focus_mirror = Some(index);
        change.taskbar = true;
        change
    }
    fn focus_first(&mut self, change: &mut Changes) {
        let next = self.stack().rev().find(|&i| self.windows[i].visible() && !self.windows[i].minimized());
        if let Some(index) = next {
            self.activate(index, false, change);
            self.keyboard_focus = Self::window_target(index);
            change.focus_mirror = Some(index);
            change.dirty.insert(index);
        } else {
            if self.bound_gui(self.active) {
                change.focus_lost = Some(self.active);
            }
            self.keyboard_focus = Target::None;
        }
    }
    pub fn cycle(&mut self, previous: bool) -> Changes {
        for step in 1..=self.windows.len() {
            let index =
                (self.active + if previous { self.windows.len() - step } else { step }) % self.windows.len();
            if self.windows[index].visible() {
                return self.focus_or_restore(index);
            }
        }
        Changes::default()
    }
    pub fn minimize(&mut self, index: usize) -> Changes {
        let mut change = Changes::default();
        if index >= self.windows.len() {
            return change;
        }
        change.dirty.insert(index);
        self.windows[index].minimize();
        change.minimized.insert(index);
        change.geometry.insert(index);
        if self.active == index {
            self.focus_first(&mut change);
        }
        change.taskbar = true;
        change
    }
    pub fn show_desktop(&mut self) -> Changes {
        let mut change = Changes::default();
        for (index, win) in self.windows.iter_mut().enumerate() {
            if !win.visible() || win.minimized() {
                continue;
            }
            win.minimize();
            change.dirty.insert(index);
            change.minimized.insert(index);
            change.geometry.insert(index);
        }
        if change.dirty.any() {
            self.focus_first(&mut change);
            change.taskbar = true;
        }
        change
    }
    /// Called only after the client owner has cleared its instance binding.
    pub fn close_unbound(&mut self, index: usize) -> Option<Changes> {
        let win = self.windows.get_mut(index)?;
        if win.instance_id() != 0 {
            return None;
        }
        let mut change = Changes {
            dirty: WindowBits::one(index),
            // Closing a fullscreen window restores its saved geometry.
            previous_frame: Some(win.frame_surface().rect),
            taskbar: true,
            ..Changes::default()
        };
        win.close();
        if self.active == index {
            self.focus_first(&mut change);
        }
        Some(change)
    }
    pub fn toggle_maximize(&mut self, index: usize, work_area: Rect) -> Changes {
        let mut change = Changes::default();
        let Some(win) = self.windows.get_mut(index) else {
            return change;
        };
        if win.fullscreen() {
            return change;
        }
        change.previous_frame = Some(win.geometry());
        win.toggle_maximize_in(work_area);
        change.dirty.insert(index);
        change.geometry.insert(index);
        change.resized.insert(index);
        if win.maximized() {
            change.maximized.insert(index);
        } else {
            change.restored.insert(index);
        }
        self.activate(index, false, &mut change);
        self.keyboard_focus = Self::window_target(index);
        change.focus_mirror = Some(index);
        change.taskbar = true;
        change
    }
    pub fn set_fullscreen(
        &mut self,
        index: usize,
        enabled: bool,
        output: Rect,
        work_area: Rect,
    ) -> Changes {
        let mut change = Changes::default();
        let Some(win) = self.windows.get_mut(index) else {
            return change;
        };
        let old = win.geometry();
        if !win.set_fullscreen(enabled, output, work_area) {
            return change;
        }
        if self.pointer_window() == Some(index) {
            self.pointer = None;
        }
        change.previous_frame = Some(old);
        change.dirty.insert(index);
        change.geometry.insert(index);
        change.resized.insert(index);
        change.full_damage = true;
        change
    }
    pub fn resize_client(
        &mut self,
        index: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        area: Rect,
    ) -> Option<Changes> {
        let window = self.windows.get_mut(index)?;
        if window.kind() != Kind::App {
            return None;
        }
        let before = window.geometry();
        let changed = window.set_client_rect_in(x, y, width, height, area)?;
        let mut change = Changes::default();
        if changed {
            change.previous_frame = Some(before);
            change.dirty.insert(index);
            change.geometry.insert(index);
            change.resized.insert(index);
        }
        if self.pointer_window() == Some(index) {
            self.pointer = None;
        }
        Some(change)
    }
    pub fn delegated_restore(&mut self, index: usize) -> Changes {
        let mut change = self.focus_or_restore(index);
        if index < self.windows.len() {
            change.geometry.insert(index);
            change.restored.insert(index);
            change.resized.insert(index);
        }
        change
    }
    pub fn pointer_down(&mut self, index: usize, x: i32, y: i32) -> Changes {
        let mut change = Changes::default();
        if index >= self.windows.len() {
            return change;
        }
        change.dirty.insert(self.active);
        change.dirty.insert(index);
        self.activate(index, false, &mut change);
        self.keyboard_focus = self.target_for_window(index, x, y);
        change.focus_mirror = Some(index);
        change.taskbar = true;
        let win = &self.windows[index];
        if let Some(handle) = win.resize_hit(x, y) {
            self.pointer = Some(Pointer::Resize {
                index,
                handle,
                start: win.geometry(),
                mouse: (x, y),
                last: (x, y),
            });
        } else if win.title_hit(x, y) {
            let frame = win.geometry();
            self.pointer = Some(Pointer::Drag {
                index,
                grab_x: x - frame.x,
                grab_y: y - frame.y,
                last: (x, y),
            });
        } else if self.hosted_gui(index) {
            change.client_pointer_down = Some(index);
        }
        change
    }
    /// `rescue` is supplied by the output-layout owner. Single-output callers
    /// clamp to their work area; managed outputs use the existing R4GFX rescue.
    pub fn pointer_motion(
        &mut self,
        x: i32,
        y: i32,
        resize_area: Rect,
        mut rescue: impl FnMut(Rect) -> Option<Rect>,
    ) -> Changes {
        let mut change = Changes::default();
        let Some(pointer) = self.pointer else {
            return change;
        };
        let index = pointer.index();
        let win = &mut self.windows[index];
        let old = win.geometry();
        match pointer {
            Pointer::Drag {
                grab_x,
                grab_y,
                last,
                ..
            } => {
                if last == (x, y) {
                    return change;
                }
                self.pointer = Some(Pointer::Drag {
                    index,
                    grab_x,
                    grab_y,
                    last: (x, y),
                });
                if let Some(next) = rescue(Rect::new(x - grab_x, y - grab_y, old.w, old.h)) {
                    win.set_normal(next);
                }
            }
            Pointer::Resize {
                handle,
                start,
                mouse,
                last,
                ..
            } => {
                if last == (x, y) {
                    return change;
                }
                self.pointer = Some(Pointer::Resize {
                    index,
                    handle,
                    start,
                    mouse,
                    last: (x, y),
                });
                win.resize_in(start, handle, x - mouse.0, y - mouse.1, resize_area);
            }
        }
        if win.geometry() == old {
            return change;
        }
        change.previous_frame = Some(old);
        change.dirty.insert(index);
        change.geometry.insert(index);
        if matches!(pointer, Pointer::Resize { .. }) {
            change.resized.insert(index);
        }
        self.activate(index, false, &mut change);
        change
    }
    /// Release coordinates are applied even without an intervening motion
    /// packet. The runtime must then force its geometry-publication queue.
    pub fn pointer_release(
        &mut self,
        x: i32,
        y: i32,
        resize_area: Rect,
        rescue: impl FnMut(Rect) -> Option<Rect>,
    ) -> Changes {
        let change = self.pointer_motion(x, y, resize_area, rescue);
        self.pointer = None;
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: Rect = Rect::new(0, 0, 1280, 684);
    #[test]
    fn reserving_storage_never_publishes_a_partial_window() {
        let mut windows = Controller::default();
        let initial = windows.windows().len();
        let id = windows.windows()[0].id();
        assert!(windows.reserve(21));
        assert_eq!(windows.windows().len(), initial);
        assert_eq!(windows.stack().count(), initial);
        assert!(!windows.reserve(usize::MAX));
        assert_eq!(windows.windows()[0].id(), id);
        assert_eq!(windows.stack().count(), initial);
        assert!(windows.ensure(21));
        assert_eq!(windows.stack().count(), 21);
    }
    #[test]
    fn stacking_survives_focus_changes_and_taskbar_pages() {
        let mut wm = Controller::default();
        assert!(wm.ensure(23));
        for i in 0..23 {
            let w = wm.window_mut(i).unwrap();
            w.bind_app(i as u32 + 1, c"App");
            w.set_normal(Rect::new(50, 50, 240, 160));
        }
        wm.focus_or_restore(19);
        wm.focus_or_restore(1);
        wm.focus_or_restore(9);
        assert_eq!(wm.target_at(130, 120), Some(Controller::window_target(9)));
        wm.minimize(9);
        assert_eq!(wm.target_at(130, 120), Some(Controller::window_target(1)));
        wm.minimize(1);
        assert_eq!(wm.target_at(130, 120), Some(Controller::window_target(19)));
        wm.show_taskbar_page(17);
        assert_eq!(wm.taskbar_anchor(), 17);
        assert_eq!(wm.active(), 19);
        wm.focus_or_restore(3);
        assert_eq!(wm.taskbar_anchor(), 3);
    }
    #[test]
    fn growth_keeps_routing_and_damage_for_high_indices() {
        let mut windows = Controller::default();
        assert!(windows.ensure(70));
        for i in [1, 8, 16, 69] {
            windows.window_mut(i).unwrap().bind_app(i as u32 + 1, c"App");
            assert_eq!(Controller::index_for_target(Controller::taskbar_target(i)), Some(i));
            assert!(windows.focus_or_restore(i).dirty.contains(i));
        }
        let id = windows.windows()[69].id().unwrap();
        assert!(!windows.ensure(usize::MAX));
        assert_eq!(windows.windows()[69].id(), Some(id));
        assert!(windows.minimize(69).minimized.contains(69));
        assert!(windows.focus_or_restore(69).dirty.contains(69));
    }
    #[test]
    fn current_four_slot_focus_minimize_cycle_and_hosted_close_trace() {
        let mut windows = Controller::default();
        assert!(windows.windows().iter().all(|win| !win.visible()));
        windows.window_mut(0).unwrap().bind_console(10, c"Console");
        windows.window_mut(2).unwrap().bind_app(12, c"App");
        windows.focus_or_restore(0);
        let focused = windows.focus_or_restore(2);
        assert_eq!(focused.focus_gained, Some(2));
        let minimized = windows.minimize(2);
        assert_eq!(minimized.focus_lost, Some(2));
        assert_eq!(windows.active(), 0);
        assert_eq!(windows.keyboard_focus(), Target::TerminalWindow);
        let cycled = windows.cycle(false);
        assert_eq!(windows.active(), 2);
        assert!(!windows.windows()[2].minimized());
        assert_eq!(cycled.focus_gained, Some(2));
        assert_eq!(cycled.focus_mirror, Some(2));
        assert!(windows.close_unbound(2).is_none());
        windows.window_mut(2).unwrap().unbind_instance();
        let closing = windows.windows()[2].geometry();
        let remaining = windows.windows()[0].geometry();
        let change = windows.close_unbound(2).unwrap();
        let bounds = DisplayBounds::new(Rect::new(-1280, 0, 2560, 1080), 1280, 720);
        let mut dirty = Dirty::default();
        change.invalidate(&windows, bounds, &mut dirty);
        assert_eq!(change.previous_frame, Some(closing));
        for rect in [closing, remaining, Rect::new(0, 688, 1280, 32)] {
            assert!(dirty.regions().contains(&rect));
        }
        assert_eq!(dirty.regions().len(), 3);
        assert_eq!(windows.active(), 0);
        windows.show_desktop();
        assert_eq!(windows.keyboard_focus(), Target::None);
        assert!(windows.windows()[0].minimized());
        windows.cycle(true);
        assert!(!windows.windows()[0].minimized());
    }
    #[test]
    fn restore_of_only_active_app_delivers_one_real_focus_gain() {
        let mut windows = Controller::default();
        windows.window_mut(2).unwrap().bind_app(12, c"App");
        assert_eq!(windows.focus_or_restore(2).focus_gained, Some(2));
        let minimized = windows.minimize(2);
        assert_eq!(minimized.focus_lost, Some(2));
        assert_eq!(windows.active(), 2);
        assert_eq!(windows.keyboard_focus(), Target::None);
        let restored = windows.focus_or_restore(2);
        assert_eq!(restored.focus_gained, Some(2));
        assert_eq!(restored.focus_lost, None);
        assert_eq!(windows.keyboard_focus(), Controller::window_target(2));
        assert_eq!(windows.focus_or_restore(2).focus_gained, None);
    }
    #[test]
    fn current_release_packet_applies_final_drag_and_resize_coordinates() {
        let mut windows = Controller::default();
        windows.focus_or_restore(0);
        windows.pointer_down(0, 100, 80);
        assert_eq!(windows.pointer_window(), Some(0));
        let moved = windows.pointer_release(200, 180, AREA, |rect| Some(rect.clamp_inside(AREA)));
        assert_eq!(moved.previous_frame, Some(Rect::new(78, 72, 470, 248)));
        assert_eq!(
            windows.windows()[0].geometry(),
            Rect::new(178, 172, 470, 248)
        );
        assert_eq!(windows.pointer_window(), None);
        windows.pointer_down(0, 647, 419);
        let resized = windows.pointer_release(700, 450, AREA, |_| panic!("resize uses bounds"));
        assert!(resized.resized.contains(0));
        assert_eq!(
            windows.windows()[0].geometry(),
            Rect::new(178, 172, 523, 279)
        );
        let unchanged = windows.pointer_release(900, 600, AREA, |_| panic!("released"));
        assert!(!unchanged.dirty.any());
    }
    #[test]
    fn current_fullscreen_focus_and_chrome_ids_keep_slot_identity() {
        let mut windows = Controller::default();
        windows.window_mut(2).unwrap().bind_app(20, c"Game");
        windows.focus_or_restore(2);
        for index in 0..windows.windows().len() {
            for target in [
                Controller::window_target(index),
                Controller::close_target(index),
                Controller::min_target(index),
                windows.max_target(index),
                Controller::info_target(index),
                Controller::taskbar_target(index),
            ] {
                assert_eq!(Controller::index_for_target(target), Some(index));
            }
        }
        let output = Rect::new(-1280, 0, 1280, 720);
        let work = Rect::new(-1280, 0, 1280, 684);
        let changed = windows.set_fullscreen(2, true, output, work);
        assert!(changed.full_damage);
        assert_eq!(windows.target_at(-100, 100), Some(Target::App2Window));
        assert!(!windows.toggle_maximize(2, work).dirty.any());
        assert_eq!(
            windows.pointer_down(2, -100, 100).client_pointer_down,
            Some(2)
        );
        assert_eq!(windows.pointer_window(), None);
        windows.focus_or_restore(0);
        assert_eq!(windows.windows()[2].geometry(), output);
        windows.set_fullscreen(2, false, output, work);
        windows.toggle_maximize(2, work);
        assert_eq!(windows.max_target(2), Target::App2MaxFull);
        assert_eq!(windows.windows()[2].geometry(), work);
    }
}
