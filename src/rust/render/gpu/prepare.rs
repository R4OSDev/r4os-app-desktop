//! Cold preparation and reuse are methods of the single native transaction.
//! Jobs/scanout/borrowed consumer receipts are drained by its coordinator.
use super::*;
impl Engine {
    pub(super) fn allows_direct_sdr(&self, cache: &Cache, recording: Option<&Frame>) -> bool {
        if self.output_format != g::format_xrgb8888
            || self.color_output
            || !color::same_description(self.output_color, software::description(false, true))
            || self.has_hdr(cache)
        {
            return false;
        }
        let Some(frame) = recording else {
            return false;
        };
        // Establish full-layer opacity from the captured ordered writes.
        // Source opacity was measured during the existing atlas conversion,
        // never by rescanning pixels in a composition turn. Over preserves
        // an opaque destination; an unproven replacement revokes that proof.
        let mut local = [false; layers::CAPACITY];
        let mut extra = Vec::new();
        let opaque: &mut [bool] = if cache.entries().len() <= local.len() { &mut local } else {
            if !layers::extend(&mut extra, cache.entries().len()) { return false; }
            &mut extra
        };
        for command in frame.commands() {
            if command.over {
                continue;
            }
            let i = command.layer as usize;
            let Some(area) = intersect(command.target, command.scissor) else {
                continue;
            };
            if !command.opaque {
                opaque[i] = false;
            } else if command.grid.enabled == 0
                && intersect(
                    area,
                    Rect::new(
                        0,
                        0,
                        cache.entries()[i].bounds.w,
                        cache.entries()[i].bounds.h,
                    ),
                ) == Some(Rect::new(
                    0,
                    0,
                    cache.entries()[i].bounds.w,
                    cache.entries()[i].bounds.h,
                ))
            {
                opaque[i] = true;
            }
        }
        cache.commands().iter().all(|command| {
            let i = command.entry as usize;
            if let Some(source) = self.external_source(i) {
                source.descriptor.format == g::format_xrgb8888
                    && color::same_description(source.color, self.output_color)
            } else {
                !cache.entries()[i].external && opaque[i]
            }
        })
    }

    pub fn prepared(
        &mut self,
        s: &Session<'_, '_>,
        cache: &Cache,
        recording: Option<&Frame>,
    ) -> bool {
        if self.chain_status.is_some_and(|status| status.life >= 2)
            || self.direct_sdr != self.allows_direct_sdr(cache, recording)
        {
            return false;
        }
        let resources = &mut self.resources;
        let screen = cache.screen();
        if resources.over.slot == 0
            || resources.blit.slot == 0
            || resources.fill.slot == 0
            || resources.sampler.slot == 0
            || (!self.direct_sdr
                && !resources.workings[self.output_index].fits(
                    s,
                    screen.w,
                    screen.h,
                    g::format_abgr16161616f,
                ))
            || !resources.outputs[self.output_index].fits(s, screen.w, screen.h, self.output_format)
            || !resources.staging.fits(
                s,
                if recording.is_some() { 512 } else { screen.w },
                if recording.is_some() { 512 } else { screen.h },
                g::format_argb8888,
            )
        {
            return false;
        }
        if self.has_hdr(cache) != self.hdr_frame {
            return false;
        }
        for (i, image) in self.resources.layers.iter().enumerate() {
            if image.resource.slot != 0
                && (cache.complete_scene || image.external_reference.id != 0)
                && cache.entries()[i].frame != cache.frame()
            {
                return false;
            }
        }
        let mut local = [false; layers::CAPACITY];
        let mut extra = Vec::new();
        let visited: &mut [bool] = if cache.entries().len() <= local.len() { &mut local } else {
            if !layers::extend(&mut extra, cache.entries().len()) { return false; }
            &mut extra
        };
        for command in cache.commands() {
            let i = command.entry as usize;
            if visited[i] {
                continue;
            }
            visited[i] = true;
            let entry = &cache.entries()[i];
            if let Some(source) = self.external_source(i) {
                let image = &mut self.resources.layers[i];
                if !same_external(image, source)
                    || !image.fits(
                        s,
                        source.descriptor.width as i32,
                        source.descriptor.height as i32,
                        source.descriptor.format,
                    )
                {
                    return false;
                }
                continue;
            }
            if entry.external {
                return false;
            }
            if !self.resources.layers[i].fits(s, entry.bounds.w, entry.bounds.h, g::format_argb8888)
                || (if self.direct_sdr {
                    self.resources.layers[i].opaque_view
                } else {
                    self.resources.layers[i].color_view
                })
                .slot
                    == 0
            {
                return false;
            }
        }
        if let Some(frame) = recording {
            if self.snapshot.capacity() < frame.commands().len() {
                return false;
            }
            for i in 0..primitive_assets::TEXTURE_CAPACITY {
                let texture = frame.assets.texture(i);
                if texture.pinned == cache.frame()
                    && !self.resources.assets[i].fits(
                        s,
                        texture.width as i32,
                        texture.height as i32,
                        g::format_argb8888,
                    )
                {
                    return false;
                }
            }
        }
        true
    }
    pub fn prepare(
        &mut self,
        s: &Session<'_, '_>,
        cache: &Cache,
        recording: Option<&Frame>,
        deadline: u64,
        mut clock: impl FnMut() -> u64,
        cancelled: impl Fn() -> bool,
    ) -> Result<()> {
        let result = self.prepare_once(s, cache, recording, deadline, &mut clock, &cancelled);
        if result == Err(Error::Limit)
            && self.allows_direct_sdr(cache, recording)
            && self
                .resources
                .workings
                .iter()
                .any(|image| image.resource.slot != 0)
        {
            // Idle linear SDR storage is optional. Reclaim it once before
            // reporting a real budget limit; submitted jobs are already drained.
            for image in &mut self.resources.workings {
                image.release(s, &mut self.resources.charged)?;
            }
            return self.prepare_once(s, cache, recording, deadline, clock, cancelled);
        }
        result
    }
    fn prepare_once(
        &mut self,
        s: &Session<'_, '_>,
        cache: &Cache,
        recording: Option<&Frame>,
        deadline: u64,
        mut clock: impl FnMut() -> u64,
        cancelled: impl Fn() -> bool,
    ) -> Result<()> {
        let mut check = || {
            if cancelled() {
                Err(Error::State)
            } else if clock() >= deadline {
                Err(Error::Deadline)
            } else {
                Ok(())
            }
        };
        check()?;
        if self.active() || !self.jobs.drained() {
            return Err(Error::Busy);
        }
        if !cache.captured() || cache.commands().is_empty() {
            return Err(Error::State);
        }
        let info = s.refresh().map_err(|_| Error::Graphics)?;
        let required = self.required_operations();
        if info.gpu_operations & required != required {
            return Err(Error::Unsupported);
        }
        self.batch_enabled = info.gpu_operations & g::device_gpu_render_list != 0;
        self.grid_enabled = info.gpu_operations & g::device_gpu_grid != 0;
        for (i, image) in self.resources.layers.iter_mut().enumerate() {
            if image.resource.slot != 0
                && (cache.complete_scene || image.external_reference.id != 0)
                && cache.entries()[i].frame != cache.frame()
            {
                image.release(s, &mut self.resources.charged)?;
            }
        }
        if recording.is_some_and(|frame| frame.view().is_some()) && !self.grid_enabled {
            return Err(Error::Unsupported);
        }
        check()?;
        self.resources.prepare_state(s, &mut check)?;
        check()?;
        let screen = cache.screen();
        let mut presentation = None;
        for head in 0..if self.destination == Destination::Display {
            8
        } else {
            0
        } {
            if self.head.is_some_and(|selected| selected != head) {
                continue;
            }
            let mut value = g::R4GfxPresentationInfo::default();
            let rc = unsafe { s.client.presentation_info(s.raw(), head, &mut value) };
            if rc == g::status_busy {
                return Err(Error::Busy);
            }
            if rc != g::status_ok
                || value.flags & g::present_native == 0
                || value.adapter_id != info.adapter_id
                || value.device_generation != info.device_generation
                || value.reset_generation != info.reset_generation
            {
                continue;
            }
            if value.width != screen.w as u32
                || value.height != screen.h as u32
                || value.format != self.output_format
            {
                if self.head.is_some() {
                    return Err(Error::Busy);
                }
                continue;
            }
            presentation = Some(value);
            break;
        }
        if (self.head.is_some() || self.color_output) && presentation.is_none() {
            return Err(Error::Stale);
        }
        if self.chain.slot != 0
            && (presentation.is_none()
                || self.presentation.is_none_or(|old| {
                    presentation.is_some_and(|new| {
                        old.display_generation != new.display_generation
                            || old.width != new.width
                            || old.height != new.height
                    })
                }))
        {
            self.close_chain(s)?;
        }
        let count = presentation.map_or(1, |v| v.buffer_count) as usize;
        if count == 0 || count > self.resources.outputs.len() {
            return Err(Error::Unsupported);
        }
        let direct = presentation.is_some_and(|v| v.flags & g::present_direct != 0)
            && info.gpu_operations & g::device_gpu_direct != 0;
        for image in &mut self.resources.outputs[..count] {
            check()?;
            match image.prepare(
                s,
                &mut self.resources.charged,
                self.resources.budget,
                screen.w,
                screen.h,
                self.output_format,
                true,
                direct,
                deadline,
                self.output_color,
            ) {
                Err(Error::Unsupported | Error::Limit) if direct => image.prepare(
                    s,
                    &mut self.resources.charged,
                    self.resources.budget,
                    screen.w,
                    screen.h,
                    self.output_format,
                    true,
                    false,
                    deadline,
                    self.output_color,
                )?,
                value => value?,
            }
        }
        let hdr = self.has_hdr(cache);
        let direct_sdr = self.allows_direct_sdr(cache, recording);
        if hdr != self.hdr_frame || direct_sdr != self.direct_sdr {
            // A direct-SDR toggle does not change the linear SDR description.
            // Keep its bounded storage for a later translucent frame. HDR
            // transitions still replace the color-bound resource as before.
            if hdr != self.hdr_frame {
                for image in &mut self.resources.workings {
                    image.release(s, &mut self.resources.charged)?;
                }
            }
            self.hdr_frame = hdr;
            self.direct_sdr = direct_sdr;
            self.invalidate();
        }
        let working = if self.hdr_frame {
            color::working(self.output_color)
        } else {
            software::description(true, false)
        };
        for image in &mut self.resources.workings[..if self.direct_sdr { 0 } else { count }] {
            check()?;
            image.prepare(
                s,
                &mut self.resources.charged,
                self.resources.budget,
                screen.w,
                screen.h,
                g::format_abgr16161616f,
                true,
                false,
                deadline,
                working,
            )?;
        }
        if let Some(value) = presentation {
            if self.chain.slot == 0 {
                check()?;
                let handles = [
                    self.resources.outputs[0].resource,
                    self.resources.outputs[1].resource,
                    self.resources.outputs[2].resource,
                ];
                let desc = g::R4GfxSwapchainDesc {
                    version: 1,
                    size: core::mem::size_of::<g::R4GfxSwapchainDesc>() as u32,
                    head_id: value.head_id,
                    policy: g::present_policy_fifo,
                    flags: g::present_require_vsync,
                    count: count as u32,
                    display_generation: value.display_generation,
                    images: handles.as_ptr() as u64,
                };
                accepted(unsafe { s.client.swapchain_open(s.raw(), &desc, &mut self.chain) })?;
                self.presentation = Some(value);
            }
        }
        check()?;
        self.resources.staging.prepare(
            s,
            &mut self.resources.charged,
            self.resources.budget,
            if recording.is_some() { 512 } else { screen.w },
            if recording.is_some() { 512 } else { screen.h },
            g::format_argb8888,
            false,
            false,
            deadline,
            software::description(false, false),
        )?;
        let mut local = [false; layers::CAPACITY];
        let mut extra = Vec::new();
        let visited: &mut [bool] = if cache.entries().len() <= local.len() { &mut local } else {
            if !layers::extend(&mut extra, cache.entries().len()) { return Err(Error::Limit); }
            &mut extra
        };
        for command in cache.commands() {
            let i = command.entry as usize;
            if visited[i] {
                continue;
            }
            visited[i] = true;
            let entry = &cache.entries()[i];
            check()?;
            if !entry.initialized || entry.generation == 0 {
                return Err(Error::State);
            }
            if let Some(source) = self.external_source(i) {
                let required = g::device_gpu_color_grid
                    | g::device_gpu_color
                    | g::device_gpu_grid
                    | g::device_gpu_render_list;
                if info.gpu_operations & required != required {
                    return Err(Error::Unsupported);
                }
                self.resources.layers[i].external(
                    s,
                    &mut self.resources.charged,
                    self.resources.budget,
                    source.reference,
                    source.descriptor,
                    source.color,
                )?;
                continue;
            }
            if entry.external {
                return Err(Error::State);
            }
            self.resources.layers[i].prepare(
                s,
                &mut self.resources.charged,
                self.resources.budget,
                entry.bounds.w,
                entry.bounds.h,
                g::format_argb8888,
                true,
                false,
                deadline,
                software::description(false, false),
            )?;
            check()?;
            self.resources.layers[i].color_view(s, self.direct_sdr)?;
        }
        if let Some(frame) = recording {
            check()?;
            if frame.commands().len() > crate::render::primitive_frame::CAPACITY {
                return Err(Error::Limit);
            }
            if self.snapshot.capacity() < frame.commands().len() {
                // Growing the next capture must preserve the last complete
                // snapshot: a GUI delta can add commands while its retained
                // image remains reusable outside the declared damage.
                self.snapshot
                    .try_reserve_exact(frame.commands().len() - self.snapshot.len())
                    .map_err(|_| Error::Limit)?;
            }
            for i in 0..primitive_assets::TEXTURE_CAPACITY {
                let texture = frame.assets.texture(i);
                if texture.pinned != cache.frame() {
                    continue;
                }
                check()?;
                self.resources.assets[i].prepare(
                    s,
                    &mut self.resources.charged,
                    self.resources.budget,
                    texture.width as i32,
                    texture.height as i32,
                    g::format_argb8888,
                    true,
                    false,
                    deadline,
                    software::description(false, false),
                )?;
            }
        }
        check()
    }
    pub(super) fn plan_reuse(&mut self, cache: &Cache, recording: Option<&Frame>) {
        self.reuse_layers.fill(false);
        self.redraw_regions.fill(None);
        self.atlas_reuse_pending = 0;
        let Some(frame) = recording else {
            return;
        };
        if frame.mirror() || self.snapshot.is_empty() {
            return;
        }
        for (i, entry) in cache.entries().iter().enumerate() {
            let image = &self.resources.layers[i];
            if entry.frame != cache.frame()
                || entry.external
                || image.generation == 0
                || image.resource.slot == 0
                || !same_resource(image.resource, self.snapshot_images[i])
            {
                continue;
            }
            let mut previous = self.snapshot.iter().filter(|c| c.layer as usize == i);
            let mut matched = 0;
            let mut comparable = true;
            let mut changed = Rect::ZERO;
            let mut unrelated_atlas_change = false;
            for command in frame.commands().iter().filter(|c| c.layer as usize == i) {
                let Some(old) = previous.next() else {
                    comparable = false;
                    break;
                };
                if !same_command(command, old) {
                    changed = changed.merged(footprint(command)).merged(footprint(old));
                }
                if let Some(texture) = command.texture {
                    if !frame.assets.resident_content(
                        command.content,
                        texture,
                        command.source,
                        self.resources.assets[texture as usize].generation,
                    ) {
                        changed = changed.merged(footprint(command));
                    } else if frame.assets.texture(texture as usize).generation
                        != self.snapshot_assets[texture as usize]
                    {
                        unrelated_atlas_change = true;
                    }
                }
                matched += 1;
            }
            if comparable && matched != 0 && previous.next().is_none() {
                // Replay the complete ordered layer inside the conservative
                // old/new changed footprint. Its original clear/background
                // commands restore removed pixels too; unchanged assets and
                // pixels outside this region remain resident.
                self.reuse_layers[i] = changed.is_empty();
                self.redraw_regions[i] = (!changed.is_empty()).then_some(changed);
                if changed.is_empty() && unrelated_atlas_change {
                    self.atlas_reuse_pending += 1;
                }
            } else if matched != 0 {
                // GUI delta chains can change command count. The existing
                // output damage contract still bounds all changed pixels on
                // this retained image; newly allocated images never enter.
                if let Some(damage) = self.capture_damage {
                    let area = damage
                        .as_slice()
                        .iter()
                        .filter_map(|&r| intersect(r, entry.bounds))
                        .reduce(Rect::merged);
                    if let Some(area) = area {
                        self.redraw_regions[i] = Some(Rect::new(
                            area.x - entry.bounds.x,
                            area.y - entry.bounds.y,
                            area.w,
                            area.h,
                        ));
                    } else {
                        self.reuse_layers[i] = true;
                    }
                }
            }
        }
    }
    pub fn reuse_capture(
        &mut self,
        cache: &Cache,
        frame: &mut Frame,
        damage: Option<Regions>,
    ) -> Result<()> {
        self.reuse_layers.fill(false);
        self.capture_retained.fill(false);
        self.capture_replay_damage = damage;
        let Some(changed) = damage else {
            return Ok(());
        };
        let Some(view) = cache.view() else {
            return Ok(());
        };
        if !cache.collecting()
            || !cache.commands().is_empty()
            || frame.mirror()
            || self.active()
            || self.fault.is_some()
            || self.snapshot.is_empty()
            || self.frame != cache.frame() - 1
            || self.capture_view != Some(view)
        {
            return Ok(());
        }
        for (i, entry) in cache.entries().iter().enumerate() {
            let image = &self.resources.layers[i];
            self.capture_retained[i] = entry.initialized
                && !entry.external
                && entry.frame == self.frame
                && image.generation == entry.generation
                && image.resource.slot != 0
                && same_resource(image.resource, self.snapshot_images[i]);
            self.reuse_layers[i] =
                self.capture_retained[i] && !changed.intersects(entry.capture_bounds);
        }
        for command in &self.snapshot {
            if let Some(texture) = command.texture {
                if !frame
                    .assets
                    .contains(command.content, texture, command.source)
                {
                    self.reuse_layers[command.layer as usize] = false;
                    self.capture_retained[command.layer as usize] = false;
                }
            }
        }
        for command in &self.snapshot {
            if self.reuse_layers[command.layer as usize] {
                if let Some(texture) = command.texture {
                    frame
                        .assets
                        .reuse_texture(texture as usize)
                        .map_err(|_| Error::State)?;
                }
            }
        }
        Ok(())
    }
    pub fn replay(&self) -> layers::Replay<'_> {
        layers::Replay {
            commands: &self.snapshot,
            reusable: &self.reuse_layers,
            retained: &self.capture_retained,
            changed: self.capture_replay_damage,
        }
    }
    pub(super) fn remember(&mut self, cache: &Cache, recording: Option<&Frame>) {
        self.snapshot.clear();
        let Some(frame) = recording else {
            return;
        };
        if frame.mirror() {
            return;
        }
        // remember follows the actual successful output completion. A failed
        // plan or cancelled GPU transaction never becomes a reuse receipt.
        self.atlas_reused_layers = self
            .atlas_reused_layers
            .saturating_add(self.atlas_reuse_pending);
        self.atlas_reuse_pending = 0;
        self.snapshot.extend_from_slice(frame.commands());
        for (i, entry) in cache.entries().iter().enumerate() {
            self.snapshot_images[i] = if entry.frame == cache.frame() && !entry.external {
                self.resources.layers[i].resource
            } else {
                Default::default()
            };
        }
        for i in 0..primitive_assets::TEXTURE_CAPACITY {
            self.snapshot_assets[i] = self.resources.assets[i].generation;
        }
    }
}
fn same_external(image: &Image, source: External) -> bool {
    image.external_reference.id == source.reference.reference.id
        && image.external_reference.generation == source.reference.reference.generation
        && image.external_reference.reserved0 == source.reference.reference.reserved0
        && image
            .external_color
            .is_some_and(|v| color::same_description(v, source.color))
}
fn footprint(command: &Command) -> Rect {
    intersect(command.target, command.scissor).unwrap_or(Rect::ZERO)
}
fn same_command(x: &Command, y: &Command) -> bool {
    x.same(y)
}
