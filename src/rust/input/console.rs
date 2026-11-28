//! Per-session input queue. Only the prefix acknowledged by the guest is
//! retired. Storage is acquired on first input and released on rebind.
use alloc::collections::VecDeque;
use r4os_contract as abi;
use r4os_sdk::storage::{Error, Result};
pub const CAPACITY: usize = 4096;

#[derive(Default)]
pub struct Pending {
    handle: abi::ProgramProcessHandle,
    queue: VecDeque<abi::ConsoleInputEvent>,
    last_error: i32,
}
impl Pending {
    pub fn queued(&self) -> usize { self.queue.len() }
    pub fn last_error(&self) -> i32 { self.last_error }
    pub fn bind(&mut self, handle: abi::ProgramProcessHandle) -> Result<()> {
        if self.handle.instance_id != handle.instance_id || self.handle.generation != handle.generation {
            self.queue = VecDeque::new();
            self.last_error = 0;
            self.handle = handle;
        }
        Ok(())
    }
    pub fn flush(&mut self, mut push: impl FnMut(abi::ProgramProcessHandle, &[abi::ConsoleInputEvent]) -> i32) -> Result<()> {
        if self.handle.instance_id == 0 || self.queue.is_empty() { return Ok(()); }
        let (first, _) = self.queue.as_slices();
        let count = first.len().min(64);
        let result = push(self.handle, &first[..count]);
        if result < 0 || result as usize > count {
            self.last_error = if result < 0 { result } else { -1 };
        } else {
            self.queue.drain(..result as usize);
            self.last_error = 0;
        }
        Ok(())
    }
    fn reserve(&mut self, count: usize) -> Result<bool> {
        if count > CAPACITY - self.queue.len() { return Ok(false); }
        self.queue.try_reserve(count).map_err(|_| Error::Raw(r4os_contract::program_handle_error_no_memory))?;
        Ok(true)
    }
    pub fn bytes(&mut self, input: &[u8]) -> Result<bool> {
        if !self.reserve(input.len())? { return Ok(false); }
        self.queue.extend(input.iter().map(|byte| abi::ConsoleInputEvent {
            kind: abi::console_input_event_utf8_byte, value: u32::from(*byte), ..Default::default()
        }));
        Ok(true)
    }
    pub fn key(&mut self, value: u32) -> Result<bool> {
        let kind = if super::keys::is_text_key(value) { abi::console_input_event_text }
            else if value <= 255 && super::keys::is_app_key(value) { abi::console_input_event_key }
            else { return Ok(false); };
        if !self.reserve(1)? { return Ok(false); }
        self.queue.push_back(abi::ConsoleInputEvent { kind, value, ..Default::default() });
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_zero_partial_failed_ack_suffix_and_exact_old_binding() {
        let mut pending = Pending::default();
        pending
            .bind(abi::ProgramProcessHandle {
                instance_id: 37,
                generation: 1,
                ..abi::ProgramProcessHandle::default()
            })
            .unwrap();
        let mut result = 0;
        fn flush(p: &mut Pending, result: i32) -> (u32, u32) {
            let (mut value, mut kind) = (0, 0);
            p.flush(|handle, events| {
                assert!(handle.instance_id == 37 && handle.generation == 1 && !events.is_empty());
                value = events[0].value;
                kind = events[0].kind;
                result
            })
            .unwrap();
            (value, kind)
        }
        assert!(pending.bytes(&[0xd0]).unwrap());
        flush(&mut pending, result);
        assert_eq!(pending.queued(), 1);
        assert!(pending.bytes(&[0x81, 0xc4, 0x80]).unwrap());
        result = 1;
        let (value, _) = flush(&mut pending, result);
        assert_eq!(pending.queued(), 3);
        assert_eq!(value, 0xd0);
        let (value, kind) = flush(&mut pending, result);
        assert_eq!(value, 0x81);
        assert_eq!(kind, abi::console_input_event_utf8_byte);
        result = -1;
        flush(&mut pending, result);
        assert_eq!(pending.queued(), 2);
        pending
            .bind(abi::ProgramProcessHandle {
                instance_id: 37,
                generation: 2,
                ..abi::ProgramProcessHandle::default()
            })
            .unwrap();
        assert_eq!(pending.queued(), 0);
        assert!(pending.bytes(&[0x80; CAPACITY]).unwrap());
        assert!(!pending.bytes(&[0x81]).unwrap());
        assert_eq!(pending.queued(), CAPACITY);
        pending
            .bind(abi::ProgramProcessHandle {
                instance_id: 37,
                generation: 3,
                ..Default::default()
            })
            .unwrap();
        assert!(pending.key(0x1f680).unwrap());
        assert!(pending.key(13).unwrap());
        pending
            .flush(|owner, events| {
                assert_eq!(owner.generation, 3);
                assert_eq!(events.len(), 2);
                assert_eq!(
                    (events[0].kind, events[0].value),
                    (abi::console_input_event_text, 0x1f680)
                );
                assert_eq!(
                    (events[1].kind, events[1].value),
                    (abi::console_input_event_key, 13)
                );
                1
            })
            .unwrap();
        assert_eq!(pending.queued(), 1);
    }
}
