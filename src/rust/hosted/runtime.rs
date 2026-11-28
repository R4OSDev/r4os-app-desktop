//! Main-task coordination of hosted clients. Painting borrows copied
//! console/text snapshots; process synchronization never spans that paint loan.
use super::{
    client::Origin,
    console_snapshot::{Key, Reader, Snapshot},
    frame_reader::SessionReader,
    gui::Host,
    launch::{self, Failure},
    model::{self, GraphicsRetirement, Model},
    process::Programs,
    text_surface::Surface,
};
use crate::{
    input::console::Pending,
    render::{
        compositor,
        geometry::{Dirty, Rect},
    },
    windows::{
        controller::{Changes, DisplayBounds},
        service_mirror::Mirror,
        window::Kind,
    },
};
use alloc::vec::Vec;
use core::ffi::CStr;
use r4os_sdk::{
    App2, abi as a,
    gui::Session,
    resources::Resources,
    storage::{Error, Result},
};
pub const TERMINAL: &[u8] = b"C:\\R4OS\\SOFTWARE\\TERMINAL\\TERMINAL.R4X";
pub const DESKTOP_ARGS: &[u8] = b"/NOAUTOEXEC";
#[derive(Clone, Copy, Default)]
pub struct Scroll {
    pub owner: a::ProgramProcessHandle,
    pub offset: u32,
    pub follow_tail: bool,
    pub clear_count: u32,
}
#[derive(Default)]
pub struct ConsoleLaunch {
    bytes: Vec<u8>,
    title_end: usize,
    path_end: usize,
}
impl ConsoleLaunch {
    pub(crate) fn new(title: &[u8], path: &[u8], args: &[u8]) -> Option<Self> {
        let path_end = title.len().checked_add(path.len())?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(path_end.checked_add(args.len())?).ok()?;
        bytes.extend_from_slice(title);
        bytes.extend_from_slice(path);
        bytes.extend_from_slice(args);
        Some(Self { bytes, title_end: title.len(), path_end })
    }
    pub(crate) fn title(&self) -> &[u8] { &self.bytes[..self.title_end] }
    pub(crate) fn path(&self) -> &[u8] { &self.bytes[self.title_end..self.path_end] }
    pub(crate) fn args(&self) -> &[u8] { &self.bytes[self.path_end..] }
}
fn copy(out: &mut [u8], value: &[u8]) -> bool {
    if value.len() >= out.len() || value.contains(&0) {
        return false;
    }
    out.fill(0);
    out[..value.len()].copy_from_slice(value);
    true
}
#[derive(Debug)]
pub enum OpenError {
    Memory,
    Sdk(Error),
    Render(crate::render::primitive_assets::Error),
}
impl From<Error> for OpenError {
    fn from(v: Error) -> Self {
        Self::Sdk(v)
    }
}
impl From<crate::render::primitive_assets::Error> for OpenError {
    fn from(v: crate::render::primitive_assets::Error) -> Self {
        Self::Render(v)
    }
}
fn filename(path: &[u8]) -> &[u8] {
    path.rsplit(|&b| b == b'\\' || b == b'/')
        .next()
        .unwrap_or(&[])
}
use crate::windows::slots::{Slots, WindowBits};
pub struct State {
    pub model: Model,
    pub consoles: Slots<Snapshot>,
    pub texts: Slots<Surface>,
    pub pending: Slots<Pending>,
    reader: Reader,
    pub scroll: Slots<Scroll>,
    mode_owner: Option<(usize, crate::windows::window::WindowId)>,
    launches: Slots<ConsoleLaunch>,
    pub mirror: Mirror,
    pub bounds: DisplayBounds,
    reset: Option<crate::windows::service_mirror::ResetAcknowledged>,
    focus_dirty: bool,
    failed_spawns: Vec<a::ProgramProcessHandle>,
}
impl State {
    pub fn new() -> core::result::Result<Self, OpenError> {
        Ok(Self {
            model: Model::default(),
            consoles: Slots::from_fn(crate::windows::slots::INITIAL, |_| Snapshot::empty()),
            texts: Slots::default(),
            pending: Slots::default(),
            reader: Reader::new()?,
            scroll: Slots::default(),
            mode_owner: None,
            launches: Slots::default(),
            mirror: Mirror::default(),
            bounds: DisplayBounds::new(Rect::new(0, 0, 1280, 720), 1280, 720),
            reset: None,
            focus_dirty: false,
            failed_spawns: Vec::new(),
        })
    }
    pub fn terminal_index(&self) -> Option<usize> {
        let (index, id) = self.mode_owner?;
        (self.model.windows.windows().get(index)?.id() == Some(id)).then_some(index)
    }
    pub fn count(&self) -> usize { self.model.windows.windows().len() }
    pub fn reserve(&mut self, len: usize) -> bool {
        self.consoles.reserve(len) && self.texts.reserve(len) && self.pending.reserve(len)
            && self.scroll.reserve(len) && self.launches.reserve(len) && self.mirror.reserve(len)
            && self.model.reserve(len)
    }
    pub fn ensure(&mut self, len: usize) -> bool {
        len <= i32::MAX as usize + 1 && self.consoles.ensure_with(len, |_| Snapshot::empty())
            && self.texts.ensure(len) && self.pending.ensure(len) && self.scroll.ensure(len)
            && self.launches.ensure(len) && self.mirror.ensure(len) && self.model.ensure(len)
    }
    pub(crate) fn choose_slot(&self, primary: bool) -> usize {
        if primary && self.model.free(0) { return 0; }
        (1..self.count()).find(|&i| self.model.free(i))
            .or_else(|| self.model.free(0).then_some(0)).unwrap_or(self.count())
    }
    pub fn view(&self, font: u32, blink: bool) -> compositor::Hosted<'_> {
        compositor::Hosted {
            windows: &self.model.windows,
            clients: &self.model.clients,
            consoles: &self.consoles,
            texts: &self.texts,
            launches: &self.launches,
            font,
            terminal: self.terminal_index(),
            blink,
        }
    }
    pub fn changes(
        &mut self,
        change: &Changes,
        session: &mut Session<'_, '_>,
        _app: &App2<'_>,
        tick: u64,
        dirty: &mut Dirty,
    ) {
        change.invalidate(&self.model.windows, self.bounds, dirty);
        self.announce_changes(change, session, tick);
    }
    pub(crate) fn announce_changes(
        &mut self,
        change: &Changes,
        session: &mut Session<'_, '_>,
        tick: u64,
    ) {
        model::announce(
            &mut self.model.windows,
            &self.model.clients,
            &mut self.model.gui_pending,
            change,
            session,
            tick,
        );
        self.focus_dirty |= change.focus_mirror.is_some();
        for i in 0..self.count() {
            if change.geometry.contains(i) {
                self.mirror.queue_geometry(i, tick, 1);
            }
        }
    }
    pub fn synchronize_mirror<M: super::window_image::Memory>(
        &mut self,
        host: &mut crate::runtime::service::Host<'_>,
        graphics: &mut super::window_set::Set<M, crate::render::gpu::receipt::Consumer>,
        tick: u64,
        hz: u32,
    ) -> bool {
        use crate::windows::service_mirror::Outcome;
        let retry = u64::from(hz).max(1) * 2;
        if !host.claimed() && self.mirror.gate.available() {
            self.mirror.unavailable(tick, retry);
            graphics.disconnect();
        }
        if self.mirror.gate.retry_due(tick, true) {
            self.reset = self.mirror.reset(host, tick, retry);
        }
        if let Some(proof) = &self.reset {
            if !graphics.acknowledge_reset(proof, host) {
                return false;
            }
            self.reset = None;
            self.focus_dirty = true;
        }
        if !self.mirror.gate.available() {
            return false;
        }
        let mut changed = false;
        for index in 0..self.count() {
            let win = &self.model.windows.windows()[index];
            let client = &self.model.clients.slots()[index];
            let operation = if self.mirror.mirrored(index) && !self.mirror.matches(index, win) {
                // Retire the acknowledged owner, even when a new loader has already used the cell.
                a::window_service_op_remove
            } else if win.instance_id() == 0 || filename(client.launch_path()).eq_ignore_ascii_case(b"KLICKIFAX.R4X") {
                continue;
            } else if !self.mirror.mirrored(index) {
                a::window_service_op_register
            } else if self.mirror.geometry_due(index, tick, false) {
                a::window_service_op_update
            } else {
                continue;
            };
            match self.mirror.send(
                host,
                index,
                operation,
                win,
                index == self.model.windows.active(),
                self.terminal_index() == Some(index),
                client.launch_path(),
                self.launches[index].path(),
                tick,
                retry,
            ) {
                Outcome::Acknowledged => changed = true,
                Outcome::Unavailable => {
                    graphics.disconnect();
                    return changed;
                }
                Outcome::Skipped => {}
            }
        }
        if self.focus_dirty {
            let index = self.model.windows.active();
            let win = &self.model.windows.windows()[index];
            if win.instance_id() != 0 && self.mirror.mirrored(index) {
                match self.mirror.send(
                    host,
                    index,
                    a::window_service_op_focus,
                    win,
                    true,
                    self.terminal_index() == Some(index),
                    self.model.clients.slots()[index].launch_path(),
                    self.launches[index].path(),
                    tick,
                    retry,
                ) {
                    Outcome::Acknowledged => self.focus_dirty = false,
                    Outcome::Unavailable => graphics.disconnect(),
                    Outcome::Skipped => {}
                }
            }
        }
        changed
    }
    /// A release carries the final coordinate even without preceding motion.
    /// Publish that exact geometry immediately through the existing mirror.
    pub fn flush_geometry(
        &mut self,
        index: usize,
        host: &mut crate::runtime::service::Host<'_>,
        tick: u64,
        hz: u32,
    ) -> bool {
        if index >= self.count() || !self.mirror.geometry_due(index, tick, true) {
            return true;
        }
        matches!(
            self.mirror.send(
                host,
                index,
                a::window_service_op_update,
                &self.model.windows.windows()[index],
                index == self.model.windows.active(),
                self.terminal_index() == Some(index),
                self.model.clients.slots()[index].launch_path(),
                self.launches[index].path(),
                tick,
                u64::from(hz) * 2
            ),
            crate::windows::service_mirror::Outcome::Acknowledged
        )
    }
    pub fn refresh_frames(
        &mut self, indices: core::ops::Range<usize>, session: &mut Session<'_, '_>,
        areas: &[Rect], dirty: &mut Dirty, tick: u64,
    ) -> bool {
        let frames = self.model.refresh_frames(indices.clone(), session, areas, dirty, tick);
        if frames.metadata.any() {
            dirty.invalidate(self.bounds.taskbar);
            for i in indices {
                if frames.metadata.contains(i) {
                    self.mirror.queue_geometry(i, tick, 1);
                }
            }
        }
        frames.changed
    }
    /// # Safety
    /// Caller holds the actual current Desktop host claim and keeps exact
    /// process/resource retirement in `graphics` through every detach.
    pub unsafe fn synchronize(
        &mut self,
        app: &App2<'_>,
        resources: &Resources<'_>,
        programs: &Programs<'_>,
        session: &mut Session<'_, '_>,
        graphics: &mut impl GraphicsRetirement,
        dirty: &mut Dirty,
        tick: u64,
        hz: u32,
        areas: &[Rect],
        lifecycle_due: bool,
        font_size: u8,
        codepage: u16,
    ) -> bool {
        self.poll_failed_spawns(programs);
        let last = app
            .context()
            .lookup(
                1,
                core::mem::offset_of!(a::generation2::R4XStartR4Sys2, program_status) as u32,
            )
            .map_or(0, |address| {
                let call: a::R4SysFns::program_status = unsafe { core::mem::transmute(address) };
                let mut status = a::ProgramStatus::default();
                unsafe { call(&mut status) };
                status.last_exit_code
            });
        let report = if lifecycle_due {
            unsafe {
                self.model.synchronize(
                    app,
                    resources,
                    programs,
                    session,
                    graphics,
                    dirty,
                    tick,
                    hz,
                    last,
                    areas,
                    self.bounds,
                )
            }
        } else {
            model::Report::default()
        };
        self.focus_dirty |= report.focus_mirror.is_some();
        if self.mode_owner.is_some_and(|(i, _)| report.leave_terminal_mode.contains(i) || report.retired.contains(i)) {
            self.mode_owner = None;
            dirty.invalidate(self.bounds.desktop);
        }
        for i in 0..self.count() {
            if report.retired.contains(i) {
                self.texts[i].clear();
                self.consoles[i] = Snapshot::empty();
                self.launches[i] = ConsoleLaunch::default();
                self.scroll[i] = Scroll::default();
            }
        }
        let frames_changed = self.refresh_frames(0..self.count(), session, areas, dirty, tick);
        let mut changed = report.changed || frames_changed;
        for i in 0..self.count() {
            let win = &self.model.windows.windows()[i];
            let handle = self.model.clients.slots()[i].handle();
            let _ = self.pending[i].bind(handle);
            let _ = self.pending[i]
                .flush(|owner, events| crate::input::native::push_console(app, owner, events));
            if handle.instance_id == 0 || !win.visible() || win.minimized() {
                continue;
            }
            if win.kind() == Kind::Terminal {
                if let Ok(revision) = Host::new(session).console_revision(handle.instance_id) {
                    let rect = if self.terminal_index() == Some(i) {
                        self.bounds.desktop
                    } else {
                        win.client_surface().rect
                    };
                    let scroll = &mut self.scroll[i];
                    if !super::process::same(scroll.owner, handle) {
                        *scroll = Scroll {
                            owner: handle,
                            follow_tail: true,
                            ..Default::default()
                        };
                    }
                    let key = Key {
                        owner: handle,
                        revision,
                        width: rect.w,
                        height: rect.h,
                        font_size,
                        codepage,
                        scroll_offset: if scroll.follow_tail { 0 } else { scroll.offset },
                    };
                    if !self.consoles[i].matches(key) {
                        let previous_cursor = self.consoles[i].cursor_damage(rect);
                        let refresh = self.reader.refresh(session, &mut self.consoles[i], key);
                        scroll.offset = self.consoles[i].effective_offset;
                        if self.consoles[i].state.clear_count != scroll.clear_count {
                            scroll.clear_count = self.consoles[i].state.clear_count;
                            scroll.follow_tail = true;
                            scroll.offset = 0;
                        }
                        self.consoles[i].invalidate_refresh(rect, previous_cursor, &refresh, dirty);
                        changed = true;
                    }
                }
            } else if win.kind() == Kind::App
                && self.model.clients.slots()[i]
                    .frames()
                    .view()
                    .commands
                    .is_empty()
            {
                if self.texts[i].refresh(session, handle, win.gui_revision()) {
                    dirty.invalidate(win.client_surface().rect);
                    changed = true;
                }
            }
        }
        changed
    }
    pub fn invalidate_console_cursors(&self, dirty: &mut Dirty) {
        for i in 0..self.count() {
            let win = &self.model.windows.windows()[i];
            let visible = if let Some(owner) = self.terminal_index() {
                i == owner && win.instance_id() != 0
            } else {
                win.kind() == Kind::Terminal && win.visible() && !win.minimized()
            };
            if !visible
                || !super::process::same(
                    self.consoles[i].key.owner,
                    self.model.clients.slots()[i].handle(),
                )
            {
                continue;
            }
            let rect = if self.terminal_index() == Some(i) {
                self.bounds.desktop
            } else {
                win.client_surface().rect
            };
            if let Some(cursor) = self.consoles[i].cursor_damage(rect) {
                if self.terminal_index() == Some(i) || !self.model.windows.covered(i, cursor) {
                    dirty.invalidate(cursor);
                }
            }
        }
    }
    pub fn focus(
        &mut self,
        index: usize,
        session: &mut Session<'_, '_>,
        app: &App2<'_>,
        tick: u64,
        dirty: &mut Dirty,
    ) {
        let change = self.model.windows.focus_or_restore(index);
        self.changes(&change, session, app, tick, dirty);
    }
    pub fn launch(
        &mut self,
        programs: &Programs<'_>,
        app: &App2<'_>,
        session: &mut Session<'_, '_>,
        path: &[u8],
        args: &[u8],
        title: &[u8],
        policy: a::LaunchPolicy,
        tick: u64,
        dirty: &mut Dirty,
    ) -> core::result::Result<usize, Failure> {
        self.launch_observed(
            programs, app, session, path, args, title, policy, tick, dirty, &mut None, false,
        )
    }
    fn launch_observed(
        &mut self,
        programs: &Programs<'_>,
        app: &App2<'_>,
        session: &mut Session<'_, '_>,
        path: &[u8],
        args: &[u8],
        title: &[u8],
        policy: a::LaunchPolicy,
        tick: u64,
        dirty: &mut Dirty,
        spawned: &mut Option<a::ProgramProcessHandle>,
        for_mode: bool,
    ) -> core::result::Result<usize, Failure> {
        let name = launch::path(path).map_err(Failure::Path)?;
        let class = programs
            .class(&name, policy)
            .map_err(Failure::Classification)?;
        let console = class == a::R4XStartAppClass::console;
        if !self.launch_capacity() {
            return Err(Failure::Memory);
        }
        if !console {
            if let Some(existing) = self.single_instance(path) {
                *spawned = Some(self.model.clients.slots()[existing].handle());
                self.focus(existing, session, app, tick, dirty);
                return Ok(existing);
            }
        }
        let primary = console
            && (path.eq_ignore_ascii_case(TERMINAL)
                || path.eq_ignore_ascii_case(b"/R4OS/SOFTWARE/TERMINAL/TERMINAL.R4X"));
        let index = self.choose_slot(primary);
        if !self.ensure(index + 1) { return Err(Failure::Memory); }
        // The normal primary window suppresses AUTOEXEC. Explicit terminal
        // mode may intentionally pass empty arguments for the Test handoff.
        let args = if primary && args.is_empty() && !for_mode {
            DESKTOP_ARGS
        } else {
            args
        };
        let mut arg_z = [0; 128];
        let mut title_z = [0; 41];
        if !copy(&mut arg_z, args) || !copy(&mut title_z, title) {
            return Err(Failure::Arguments);
        }
        let args = CStr::from_bytes_until_nul(&arg_z).map_err(|_| Failure::Arguments)?;
        let title = CStr::from_bytes_until_nul(&title_z).map_err(|_| Failure::Arguments)?;
        let handle = programs
            .spawn(
                &name,
                args,
                policy,
                console.then_some(if for_mode {
                    a::ConsoleHostKind::terminal_mode
                } else {
                    a::ConsoleHostKind::terminal_window
                }),
            )
            .map_err(Failure::Loader)?;
        *spawned = Some(handle);
        self.accept_spawned(
            programs,
            app,
            session,
            index,
            handle,
            console,
            path,
            args.to_bytes(),
            title.to_bytes(),
            tick,
            true,
            dirty,
        )
    }
    /// Exact worker completion has returned the handle; only this main-task
    /// owner binds clients/windows/frames, publishes GUI association and focuses.
    pub(crate) fn accept_spawned(
        &mut self,
        programs: &Programs<'_>,
        app: &App2<'_>,
        session: &mut Session<'_, '_>,
        index: usize,
        handle: a::ProgramProcessHandle,
        console: bool,
        path: &[u8],
        args: &[u8],
        title: &[u8],
        tick: u64,
        focus: bool,
        dirty: &mut Dirty,
    ) -> core::result::Result<usize, Failure> {
        let mut title_z = [0; 41];
        if !copy(&mut title_z, title) {
            return Err(Failure::Arguments);
        }
        let title = CStr::from_bytes_until_nul(&title_z).map_err(|_| Failure::Arguments)?;
        let metadata = if console {
            let Some(metadata) = ConsoleLaunch::new(title.to_bytes(), path, args) else {
                self.discard_loaded(handle);
                return Err(Failure::Memory);
            };
            if self.consoles[index].prepare().is_err() {
                self.discard_loaded(handle);
                return Err(Failure::Memory);
            }
            Some(metadata)
        } else {
            None
        };
        let win = self.model.windows.window_mut(index).unwrap();
        if !win.starting() && !win.begin_launch(title, None) {
            self.discard_loaded(handle);
            return Err(Failure::Memory);
        }
        // Reap authority is retained even if old frame retirement refuses this
        // otherwise free slot. Never lose a successfully spawned generation.
        if !self.model.clients.slot_mut(index).unwrap().bind(
            handle,
            Origin::Spawned,
            path,
            &mut SessionReader::new(session),
        ) {
            self.discard_loaded(handle);
            let _ = self.model.windows.close_unbound(index);
            return Err(Failure::Attachment);
        }
        let win = self.model.windows.window_mut(index).unwrap();
        if console {
            win.bind_console(handle.instance_id, title);
        } else {
            win.bind_app(handle.instance_id, title);
        }
        if Host::new(session).associate(&handle, index) < 0 {
            // The bound client retains exact reap/frame retirement authority.
            // A refused association must never be reported as an attached window.
            let _ = programs.kill(handle);
            return Err(Failure::Attachment);
        }
        if !console {
            let change = Changes {
                geometry: WindowBits::one(index),
                resized: WindowBits::one(index),
                ..Default::default()
            };
            self.changes(&change, session, app, tick, dirty);
        }
        if let Some(metadata) = metadata {
            self.launches[index] = metadata;
        }
        self.scroll[index] = Scroll {
            owner: handle,
            follow_tail: true,
            ..Default::default()
        };
        if focus {
            self.focus(index, session, app, tick, dirty);
        } else {
            dirty.invalidate(self.model.windows.windows()[index].frame_surface().rect);
        }
        Ok(index)
    }
    pub(crate) fn pending_launches(&self) -> usize {
        self.model.pending_launches()
    }
    pub(crate) fn launch_capacity(&mut self) -> bool {
        self.failed_spawns.try_reserve(self.pending_launches() + 1).is_ok()
    }
    pub(crate) fn discard_loaded(&mut self, handle: a::ProgramProcessHandle) {
        if self
            .failed_spawns
            .iter()
            .any(|old| super::process::same(*old, handle))
        {
            return;
        }
        self.failed_spawns.push(handle);
    }
    pub fn failed_spawns_drained(&self) -> bool {
        self.failed_spawns.is_empty()
    }
    pub fn enter_terminal(
        &mut self,
        programs: &Programs<'_>,
        app: &App2<'_>,
        session: &mut Session<'_, '_>,
        tick: u64,
        dirty: &mut Dirty,
    ) -> Result<()> {
        self.enter_terminal_with_args(programs, app, session, tick, dirty, DESKTOP_ARGS)
    }
    pub fn enter_terminal_with_args(
        &mut self,
        programs: &Programs<'_>,
        app: &App2<'_>,
        session: &mut Session<'_, '_>,
        tick: u64,
        dirty: &mut Dirty,
        args: &[u8],
    ) -> Result<()> {
        if self.terminal_index().is_some() { return Ok(()); }
        let index = self.launch_observed(programs, app, session, TERMINAL, args, b"Terminal Mode",
            a::LaunchPolicy::console, tick, dirty, &mut None, true).map_err(Error::from)?;
        let id = self.model.windows.windows()[index].id().ok_or(Error::InvalidProvider)?;
        self.mode_owner = Some((index, id));
        self.focus(index, session, app, tick, dirty);
        dirty.invalidate(self.bounds.desktop);
        Ok(())
    }
    pub fn poll_failed_spawns(&mut self, programs: &Programs<'_>) {
        for index in (0..self.failed_spawns.len()).rev() {
            let handle = self.failed_spawns[index];
            let gone = match programs.status(handle) {
                Ok(None) => true,
                Err(Error::Raw(code)) if super::process::gone(code) => true,
                Ok(Some(info)) if info.state == a::ProgramInstanceState::done.0 => {
                    match unsafe { programs.reap_host_owned(handle) } {
                        Ok(r4os_sdk::resources::Wait::Completed(_)) => true,
                        Err(Error::Raw(code)) if super::process::gone(code) => true,
                        _ => false,
                    }
                }
                _ => {
                    let _ = programs.kill(handle);
                    false
                }
            };
            if gone {
                self.failed_spawns.swap_remove(index);
            }
        }
    }
    pub(crate) fn single_instance(&self, path: &[u8]) -> Option<usize> {
        let name = filename(path);
        if !single_instance_name(path) {
            return None;
        }
        (0..self.count()).find(|&i| {
            let c = &self.model.clients.slots()[i];
            c.bound() && !c.retiring() && filename(c.launch_path()).eq_ignore_ascii_case(name)
        })
    }
    pub fn close_window(
        &mut self,
        index: usize,
        programs: &Programs<'_>,
        session: &mut Session<'_, '_>,
        app: &App2<'_>,
        tick: u64,
        dirty: &mut Dirty,
    ) {
        let Some(client) = self.model.clients.slots().get(index) else {
            return;
        };
        if !client.bound() {
            if self.model.cancel_launch(index) {
                if let Some(change) = self.model.windows.close_unbound(index) {
                    self.changes(&change, session, app, tick, dirty);
                }
            }
            return;
        }
        let handle = client.handle();
        if self.model.windows.windows()[index].kind() == Kind::App {
            self.model.gui_pending[index].cancel_for(
                &mut super::gui_pending::Native(session),
                handle,
                index as i32,
                a::gui_input_reset_reason_window_closed,
                tick,
            );
        }
        Host::new(session).cancel_pointer_for_close(handle, index, tick);
        let _ = programs.request_close(handle);
        self.model
            .windows
            .window_mut(index)
            .unwrap()
            .request_close(tick);
        let event = a::GuiEvent {
            kind: a::GuiEventKind::close.0,
            window_id: index as i32,
            tick,
            ..Default::default()
        };
        if self.model.windows.windows()[index].kind() == Kind::App {
            self.model.gui_pending[index].send(
                &mut super::gui_pending::Native(session),
                handle,
                index as i32,
                event,
            );
        }
        dirty.invalidate(self.model.windows.windows()[index].frame_surface().rect);
    }
}

pub(crate) fn single_instance_name(path: &[u8]) -> bool {
    let name = filename(path);
    [
        b"NETCFG.R4X".as_slice(),
        b"CLOCK.R4X",
        b"TIMESET.R4X",
        b"REGEDIT.R4X",
        b"CALC.R4X",
        b"APPDEF.R4X",
        b"LOGCENTER.R4X",
        b"CTRLCTR.R4X",
    ]
    .iter()
    .any(|v| name.eq_ignore_ascii_case(v))
}
