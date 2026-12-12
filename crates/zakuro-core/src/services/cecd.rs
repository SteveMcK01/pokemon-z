//! cecd:u, StreetPass. the daemon is there and does what it is told, but
//! never meets another console.

use std::collections::{BTreeMap, BTreeSet};

use crate::kernel::ipc::{CommandBuffer, Descriptor, Header};
use crate::kernel::object::{KObject, ObjectId};
use crate::kernel::sync::ResetType;
use crate::System;

/// the daemon's states as GetCecdState reports them.
const WORKING: u32 = 0;
const IDLE: u32 = 1;

/// maximum bytes accepted or returned on a single cecd buffer transfer.
const MAX_CEC_TRANSFER: usize = 1024 * 1024;

/// 3DS CEC MBoxList magic ("hh"), version, max boxes, and fixed size.
const MBOX_LIST_MAGIC: u16 = 0x6868;
const MBOX_LIST_VERSION: u32 = 0x0001_0000;
const MBOX_LIST_MAX_BOXES: usize = 24;
const MBOX_LIST_SIZE: usize = 396;

/// CEC file/directory path types used by `OpenRawFile`, `OpenAndRead`, `OpenAndWrite`, and `Delete`.
const PATH_MBOX_LIST: u32 = 1;
const PATH_MBOX_INFO: u32 = 2;
const PATH_ROOT_DIR: u32 = 10;
const PATH_MBOX_DIR: u32 = 11;
const PATH_INBOX_DIR: u32 = 12;
const PATH_OUTBOX_DIR: u32 = 13;

/// OpenRawFile directory/file flags & not-found error result.
const OPEN_FLAG_CREATE: u32 = 0x08;
const OPEN_FLAG_WRITE_OR_CREATE: u32 = 0x04 | 0x08;
const RESULT_NOT_FOUND: u32 = 0xC881_0BF7;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CecdState {
    state: u32,
    /// the info changed and state changed events.
    events: Option<[ObjectId; 2]>,
    #[serde(default)]
    boxes: BTreeSet<u32>,
    #[serde(default)]
    files: BTreeMap<(u32, u32), Vec<u8>>,
    #[serde(default)]
    open_file: Option<(u32, u32, usize)>,
}

impl Default for CecdState {
    fn default() -> Self {
        CecdState {
            state: IDLE,
            events: None,
            boxes: BTreeSet::new(),
            files: BTreeMap::new(),
            open_file: None,
        }
    }
}

/// Builds the 396-byte `MBoxList` structure with lowercase 8-digit hex title IDs.
fn build_mbox_list(boxes: &BTreeSet<u32>) -> Vec<u8> {
    let mut out = vec![0u8; MBOX_LIST_SIZE];
    out[0..2].copy_from_slice(&MBOX_LIST_MAGIC.to_le_bytes());
    out[4..8].copy_from_slice(&MBOX_LIST_VERSION.to_le_bytes());
    let count = boxes.len().min(MBOX_LIST_MAX_BOXES);
    out[8..12].copy_from_slice(&(count as u32).to_le_bytes());
    for (idx, title_id) in boxes.iter().take(MBOX_LIST_MAX_BOXES).enumerate() {
        let name = format!("{:08x}", title_id);
        let start = 12 + idx * 16;
        out[start..start + 8].copy_from_slice(name.as_bytes());
    }
    out
}

pub fn handle(system: &mut System, buffer: &CommandBuffer, header: Header) -> bool {
    let command = header.command_id();
    let reply = |system: &mut System, values: &[u32]| buffer.reply(&mut system.memory, command, values);
    match command {
        // OpenRawFile(title_id, path_type, open_flag) -> (result, file_size)
        0x0001 => {
            let title_id = buffer.get(&mut system.memory, 1);
            let path_type = buffer.get(&mut system.memory, 2);
            let open_flag = buffer.get(&mut system.memory, 3);
            match path_type {
                PATH_MBOX_DIR => {
                    if (open_flag & OPEN_FLAG_CREATE) != 0 {
                        system.services.cecd.boxes.insert(title_id);
                        reply(system, &[0]);
                    } else if !system.services.cecd.boxes.contains(&title_id) {
                        buffer.set(&mut system.memory, 0, Header::new(command, 2, 0).0);
                        buffer.set(&mut system.memory, 1, RESULT_NOT_FOUND);
                        buffer.set(&mut system.memory, 2, 0);
                    } else {
                        reply(system, &[0]);
                    }
                }
                PATH_ROOT_DIR | PATH_INBOX_DIR | PATH_OUTBOX_DIR => reply(system, &[0]),
                PATH_MBOX_LIST => {
                    let list = build_mbox_list(&system.services.cecd.boxes);
                    let len = list.len() as u32;
                    system.services.cecd.files.insert((0, PATH_MBOX_LIST), list);
                    system.services.cecd.open_file = Some((0, PATH_MBOX_LIST, 0));
                    reply(system, &[len]);
                }
                _ => {
                    let key = (title_id, path_type);
                    if let Some(existing) = system.services.cecd.files.get(&key) {
                        let len = existing.len() as u32;
                        system.services.cecd.open_file = Some((key.0, key.1, 0));
                        reply(system, &[len]);
                    } else if (open_flag & OPEN_FLAG_WRITE_OR_CREATE) != 0 {
                        system.services.cecd.files.insert(key, Vec::new());
                        system.services.cecd.open_file = Some((key.0, key.1, 0));
                        reply(system, &[0]);
                    } else {
                        system.services.cecd.open_file = None;
                        reply(system, &[0]);
                    }
                }
            }
        }
        // Read(buf_size, desc, buf_ptr) -> (result, bytes_read)
        0x0002 => {
            let buf_size = (buffer.get(&mut system.memory, 1) as usize).min(MAX_CEC_TRANSFER);
            let buf_ptr = buffer.get(&mut system.memory, 3);
            let mut bytes_read = 0usize;
            if let Some((kt, ft, offset)) = system.services.cecd.open_file {
                if let Some(data) = system.services.cecd.files.get(&(kt, ft)) {
                    if offset < data.len() {
                        let n = buf_size.min(data.len() - offset);
                        if buf_ptr != 0 && n > 0 {
                            system.memory.write_bytes(buf_ptr, &data[offset..offset + n]);
                        }
                        bytes_read = n;
                        system.services.cecd.open_file = Some((kt, ft, offset + n));
                    }
                }
            }
            reply(system, &[bytes_read as u32]);
        }
        // ReadMessage / ReadMessageWithHMAC: offline console receives no incoming messages
        0x0003 | 0x0004 => reply(system, &[0]),
        // Write(buf_size, desc, buf_ptr) -> (result)
        0x0005 => {
            let buf_size = (buffer.get(&mut system.memory, 1) as usize).min(MAX_CEC_TRANSFER);
            let buf_ptr = buffer.get(&mut system.memory, 3);
            if let Some((kt, ft, offset)) = system.services.cecd.open_file {
                if buf_ptr != 0 && buf_size > 0 {
                    let mut incoming = vec![0u8; buf_size];
                    system.memory.read_bytes(buf_ptr, &mut incoming);
                    let entry = system.services.cecd.files.entry((kt, ft)).or_default();
                    let end = offset.saturating_add(buf_size);
                    if entry.len() < end {
                        entry.resize(end, 0);
                    }
                    entry[offset..end].copy_from_slice(&incoming);
                    system.services.cecd.open_file = Some((kt, ft, end));
                    if ft == PATH_MBOX_INFO && kt != 0 {
                        system.services.cecd.boxes.insert(kt);
                    }
                }
            }
            reply(system, &[]);
        }
        // WriteMessage / WriteMessageWithHMAC: accept outgoing StreetPass message offline
        0x0006 | 0x0007 => reply(system, &[]),
        // Delete(title_id, path_type, ...)
        0x0008 => {
            let title_id = buffer.get(&mut system.memory, 1);
            let path_type = buffer.get(&mut system.memory, 2);
            if path_type == PATH_MBOX_DIR {
                system.services.cecd.boxes.remove(&title_id);
                system.services.cecd.files.retain(|(kt, _), _| *kt != title_id);
            } else if path_type >= PATH_MBOX_INFO {
                system.services.cecd.files.remove(&(title_id, path_type));
            }
            reply(system, &[]);
        }
        // SetData
        0x0009 => reply(system, &[]),
        // ReadData(dest_size, info_type, param_size, desc_param, param_ptr, desc_dest, dest_ptr)
        0x000A => {
            let dest_size = (buffer.get(&mut system.memory, 1) as usize).min(MAX_CEC_TRANSFER);
            let info_type = buffer.get(&mut system.memory, 2);
            let dest_ptr = buffer.get(&mut system.memory, 7);
            if info_type == PATH_MBOX_LIST && dest_ptr != 0 && dest_size > 0 {
                let list = build_mbox_list(&system.services.cecd.boxes);
                let n = dest_size.min(list.len());
                system.memory.write_bytes(dest_ptr, &list[..n]);
            }
            reply(system, &[]);
        }
        // Start, Stop, StartSystem: titles wait for the state-changed event
        0x000B | 0x000C | 0x000D => {
            system.services.cecd.state = if command == 0x000C { IDLE } else { WORKING };
            let changed = events(system)[1];
            system.kernel.signal_event(changed);
            reply(system, &[]);
        }
        // GetCecdState
        0x000E => {
            let state = system.services.cecd.state;
            reply(system, &[state]);
        }
        // GetCecInfoEventHandle and GetChangeStateEventHandle
        0x000F | 0x0010 => {
            let object = events(system)[command as usize - 0x000F];
            let handle = system.kernel.handles.create(&mut system.kernel.objects, object, "cecd:u event");
            buffer.set(&mut system.memory, 0, Header::new(command, 1, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, Descriptor::handles(1));
            buffer.set(&mut system.memory, 3, handle);
        }
        // OpenAndWrite(buf_size, title_id, file_type, open_flag, pid_desc, pid, buf_desc, buf_ptr)
        0x0011 => {
            let buf_size = (buffer.get(&mut system.memory, 1) as usize).min(MAX_CEC_TRANSFER);
            let title_id = buffer.get(&mut system.memory, 2);
            let file_type = buffer.get(&mut system.memory, 3);
            let buf_ptr = buffer.get(&mut system.memory, 8);
            if file_type == PATH_MBOX_LIST {
                let list = build_mbox_list(&system.services.cecd.boxes);
                system.services.cecd.files.insert((0, PATH_MBOX_LIST), list);
            } else {
                let mut data = vec![0u8; buf_size];
                if buf_ptr != 0 && buf_size > 0 {
                    system.memory.read_bytes(buf_ptr, &mut data);
                }
                if file_type == PATH_MBOX_INFO && title_id != 0 {
                    system.services.cecd.boxes.insert(title_id);
                }
                system.services.cecd.files.insert((title_id, file_type), data);
            }
            reply(system, &[]);
        }
        // OpenAndRead(buf_size, title_id, file_type, open_flag, pid_desc, pid, buf_desc, buf_ptr)
        0x0012 => {
            let buf_size = (buffer.get(&mut system.memory, 1) as usize).min(MAX_CEC_TRANSFER);
            let title_id = buffer.get(&mut system.memory, 2);
            let file_type = buffer.get(&mut system.memory, 3);
            let buf_ptr = buffer.get(&mut system.memory, 8);
            if file_type == PATH_MBOX_LIST {
                let list = build_mbox_list(&system.services.cecd.boxes);
                let n = buf_size.min(list.len());
                if buf_ptr != 0 && n > 0 {
                    system.memory.write_bytes(buf_ptr, &list[..n]);
                }
                reply(system, &[n as u32]);
            } else if let Some(data) = system.services.cecd.files.get(&(title_id, file_type)) {
                if data.is_empty() {
                    reply(system, &[0]);
                } else {
                    let n = buf_size.min(data.len());
                    if buf_ptr != 0 && n > 0 {
                        system.memory.write_bytes(buf_ptr, &data[..n]);
                    }
                    reply(system, &[n as u32]);
                }
            } else {
                // Offline box with no data yet returns 0 bytes read.
                reply(system, &[0]);
            }
        }
        // GetEventLog / GetEventLogStart
        0x0013 | 0x0014 => reply(system, &[0]),
        _ => return false,
    }
    true
}

/// the events, made the first time a title asks for one.
fn events(system: &mut System) -> [ObjectId; 2] {
    if let Some(events) = system.services.cecd.events {
        return events;
    }
    let events = ["cecd:u:InfoEvent", "cecd:u:ChangeStateEvent"].map(|name| {
        let object = system.kernel.objects.insert(KObject::Event(crate::kernel::sync::Event::new(ResetType::OneShot, name)));
        // the service keeps them, a title closing its handles must not take
        // them away
        system.kernel.objects.add_ref(object);
        object
    });
    system.services.cecd.events = Some(events);
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::tests::system_with_thread;
    use crate::services::{handle_request, Target};

    /// a game like A Link Between Worlds opens the run's inbox at boot:
    /// offline, it reads empty and nothing lands in the unimplemented log.
    #[test]
    fn the_inbox_reads_empty_offline() {
        let (mut system, buffer) = system_with_thread();
        // OpenAndRead(read size, title id, subtype, ???)
        buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 0).0);
        buffer.set(&mut system.memory, 1, 0x0000_0060);
        buffer.set(&mut system.memory, 2, 0x000E_C300);
        buffer.set(&mut system.memory, 3, 2);
        buffer.set(&mut system.memory, 4, 0x0000_1012);

        handle_request(&mut system, Target::service("cecd:u".into(), 0));

        assert_eq!(buffer.header(&mut system.memory), Header::new(0x0012, 2, 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), 0);
        assert!(system.services.unimplemented.is_empty());
    }

    #[test]
    fn mbox_list_and_box_creation_round_trip() {
        let (mut system, buffer) = system_with_thread();
        let mbox_list_addr = 0x0800_0000u32;
        let mbox_info_addr = 0x0800_1000u32;
        let read_back_addr = 0x0800_2000u32;
        let page = system
            .memory
            .phys
            .allocate(crate::memory::MemoryRegion::Application, 0x4000)
            .unwrap();
        system.memory.map(
            mbox_list_addr,
            page.addr,
            0x4000,
            crate::memory::Permission::RW,
            crate::memory::MemoryState::Private,
        );

        // 1. Initial MBoxList read has magic 0x6868, version 0x00010000, num_boxes 0
        buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 4).0);
        buffer.set(&mut system.memory, 1, 396);
        buffer.set(&mut system.memory, 2, 0);
        buffer.set(&mut system.memory, 3, PATH_MBOX_LIST);
        buffer.set(&mut system.memory, 4, 0x0002);
        buffer.set(&mut system.memory, 8, mbox_list_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), 396);
        let mut initial = [0u8; 396];
        system.memory.read_bytes(mbox_list_addr, &mut initial);
        assert_eq!(u16::from_le_bytes([initial[0], initial[1]]), MBOX_LIST_MAGIC);
        assert_eq!(u32::from_le_bytes([initial[4], initial[5], initial[6], initial[7]]), MBOX_LIST_VERSION);
        assert_eq!(u32::from_le_bytes([initial[8], initial[9], initial[10], initial[11]]), 0);

        // 2. OpenRawFile on missing MBoxDir returns NOT_FOUND, with CREATE succeeds
        buffer.set(&mut system.memory, 0, Header::new(0x0001, 3, 2).0);
        buffer.set(&mut system.memory, 1, 0x0000_055D);
        buffer.set(&mut system.memory, 2, PATH_MBOX_DIR);
        buffer.set(&mut system.memory, 3, 0x0002);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), RESULT_NOT_FOUND);

        buffer.set(&mut system.memory, 0, Header::new(0x0001, 3, 2).0);
        buffer.set(&mut system.memory, 1, 0x0000_055D);
        buffer.set(&mut system.memory, 2, PATH_MBOX_DIR);
        buffer.set(&mut system.memory, 3, OPEN_FLAG_CREATE);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        // 3. Write 96-byte MBoxInfo via OpenAndWrite (0x0011) + MBoxList update
        let mut info = vec![0u8; 96];
        info[0..2].copy_from_slice(&0x6363u16.to_le_bytes());
        info[4..8].copy_from_slice(&0x0000_055Du32.to_le_bytes());
        info[95] = 0xAB;
        system.memory.write_bytes(mbox_info_addr, &info);

        buffer.set(&mut system.memory, 0, Header::new(0x0011, 4, 4).0);
        buffer.set(&mut system.memory, 1, 96);
        buffer.set(&mut system.memory, 2, 0x0000_055D);
        buffer.set(&mut system.memory, 3, PATH_MBOX_INFO);
        buffer.set(&mut system.memory, 4, 0x0014);
        buffer.set(&mut system.memory, 8, mbox_info_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        buffer.set(&mut system.memory, 0, Header::new(0x0011, 4, 4).0);
        buffer.set(&mut system.memory, 1, 396);
        buffer.set(&mut system.memory, 2, 0);
        buffer.set(&mut system.memory, 3, PATH_MBOX_LIST);
        buffer.set(&mut system.memory, 4, 0x0014);
        buffer.set(&mut system.memory, 8, mbox_list_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        // 4. OpenAndRead MBoxList now shows num_boxes == 1 with lowercase "0000055d"
        buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 4).0);
        buffer.set(&mut system.memory, 1, 396);
        buffer.set(&mut system.memory, 2, 0);
        buffer.set(&mut system.memory, 3, PATH_MBOX_LIST);
        buffer.set(&mut system.memory, 4, 0x0002);
        buffer.set(&mut system.memory, 8, read_back_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), 396);
        let mut updated = [0u8; 396];
        system.memory.read_bytes(read_back_addr, &mut updated);
        assert_eq!(u32::from_le_bytes([updated[8], updated[9], updated[10], updated[11]]), 1);
        assert_eq!(&updated[12..20], b"0000055d");

        // 5. OpenAndRead MBoxInfo returns the exact 96 bytes written
        buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 4).0);
        buffer.set(&mut system.memory, 1, 96);
        buffer.set(&mut system.memory, 2, 0x0000_055D);
        buffer.set(&mut system.memory, 3, PATH_MBOX_INFO);
        buffer.set(&mut system.memory, 4, 0x0002);
        buffer.set(&mut system.memory, 8, read_back_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), 96);
        let mut info_out = vec![0u8; 96];
        system.memory.read_bytes(read_back_addr, &mut info_out);
        assert_eq!(info_out, info);
    }
}
