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
const PATH_INBOX_INFO: u32 = 3;
const PATH_OUTBOX_INFO: u32 = 4;
const PATH_OUTBOX_INDEX: u32 = 5;
const PATH_ROOT_DIR: u32 = 10;
const PATH_MBOX_DIR: u32 = 11;
const PATH_INBOX_DIR: u32 = 12;
const PATH_OUTBOX_DIR: u32 = 13;

/// CEC binary header magics and fixed header sizes.
const BOX_INFO_MAGIC: u16 = 0x6262;
const OUTBOX_INDEX_MAGIC: u16 = 0x6767;
const MESSAGE_HEADER_MAGIC: u16 = 0x6060;
const BOX_INFO_HEADER_SIZE: usize = 32;
const MESSAGE_HEADER_SIZE: usize = 112;
const OUTBOX_INDEX_MAX_ENTRIES: usize = 99;

/// ReadData (`0x000A`) system info types.
const SYSTEM_INFO_EULA_VERSION: u32 = 1;
const SYSTEM_INFO_EULA_AGREED: u32 = 2;
const SYSTEM_INFO_PARENT_CONTROL: u32 = 3;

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
    #[serde(default)]
    outbox_index: BTreeMap<u32, Vec<[u8; 8]>>,
    #[serde(default)]
    next_msg_id: u64,
}

impl Default for CecdState {
    fn default() -> Self {
        CecdState {
            state: IDLE,
            events: None,
            boxes: BTreeSet::new(),
            files: BTreeMap::new(),
            open_file: None,
            outbox_index: BTreeMap::new(),
            next_msg_id: 0,
        }
    }
}

/// Stamps `BoxInfo.magic` (`0x6262` when unset) and `BoxInfo.file_size` (`+4..+8`)
/// so `nn::cec::ReadBoxInfo`'s exact-size check passes.
fn normalize_box_info(data: &mut Vec<u8>) {
    if data.len() >= BOX_INFO_HEADER_SIZE {
        if data[0..2] == [0, 0] {
            data[0..2].copy_from_slice(&BOX_INFO_MAGIC.to_le_bytes());
        }
        let len = data.len() as u32;
        data[4..8].copy_from_slice(&len.to_le_bytes());
        if data.len() == BOX_INFO_HEADER_SIZE {
            data[20..24].copy_from_slice(&0u32.to_le_bytes());
        }
    }
}

/// Builds the `OutboxIndex` (`OBIndex`?) blob with `magic = 0x6767`, count, and 8-byte message IDs.
fn build_outbox_index(entries: &[[u8; 8]]) -> Vec<u8> {
    let mut out = vec![0u8; 8 + entries.len() * 8];
    out[0..2].copy_from_slice(&OUTBOX_INDEX_MAGIC.to_le_bytes());
    out[4..8].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    for (idx, msg_id) in entries.iter().enumerate() {
        let start = 8 + idx * 8;
        out[start..start + 8].copy_from_slice(msg_id);
    }
    out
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
                PATH_OUTBOX_INDEX => {
                    let key = (title_id, PATH_OUTBOX_INDEX);
                    if !system.services.cecd.files.contains_key(&key) {
                        if let Some(entries) = system.services.cecd.outbox_index.get(&title_id) {
                            let idx = build_outbox_index(entries);
                            system.services.cecd.files.insert(key, idx);
                        } else if (open_flag & OPEN_FLAG_WRITE_OR_CREATE) != 0 {
                            let idx = build_outbox_index(&[]);
                            system.services.cecd.files.insert(key, idx);
                        }
                    }
                    if let Some(existing) = system.services.cecd.files.get(&key) {
                        let len = existing.len() as u32;
                        system.services.cecd.open_file = Some((key.0, key.1, 0));
                        reply(system, &[len]);
                    } else {
                        system.services.cecd.open_file = None;
                        reply(system, &[0]);
                    }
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
                    if ft == PATH_INBOX_INFO || ft == PATH_OUTBOX_INFO {
                        normalize_box_info(entry);
                    }
                    system.services.cecd.open_file = Some((kt, ft, end));
                    if ft == PATH_MBOX_INFO && kt != 0 {
                        system.services.cecd.boxes.insert(kt);
                    }
                }
            }
            reply(system, &[]);
        }
        // WriteMessage (`0x0006`) / WriteMessageWithHMAC (`0x0007`)
        0x0006 | 0x0007 => {
            let title_id = buffer.get(&mut system.memory, 1);
            let is_outbox = (buffer.get(&mut system.memory, 2) & 0xFF) != 0;
            let msg_id_size = (buffer.get(&mut system.memory, 3) as usize).min(8);
            let msg_buf_size = (buffer.get(&mut system.memory, 4) as usize).min(MAX_CEC_TRANSFER);
            let msg_buf_ptr = buffer.get(&mut system.memory, 6);
            let msg_id_ptr = if command == 0x0007 {
                buffer.get(&mut system.memory, 10)
            } else {
                buffer.get(&mut system.memory, 8)
            };

            let mut msg_id = [0u8; 8];
            if msg_id_ptr != 0 && msg_id_size > 0 {
                system.memory.read_bytes(msg_id_ptr, &mut msg_id[..msg_id_size]);
            }
            if msg_id == [0u8; 8] {
                system.services.cecd.next_msg_id = system.services.cecd.next_msg_id.wrapping_add(1);
                if system.services.cecd.next_msg_id == 0 {
                    system.services.cecd.next_msg_id = 1;
                }
                msg_id = system.services.cecd.next_msg_id.to_le_bytes();
                if msg_id_ptr != 0 && msg_id_size > 0 {
                    system.memory.write_bytes(msg_id_ptr, &msg_id[..msg_id_size]);
                }
            }

            if msg_buf_ptr != 0 && msg_buf_size >= MESSAGE_HEADER_SIZE {
                let mut hdr = vec![0u8; MESSAGE_HEADER_SIZE];
                system.memory.read_bytes(msg_buf_ptr, &mut hdr);
                if hdr[0..2] == [0, 0] {
                    hdr[0..2].copy_from_slice(&MESSAGE_HEADER_MAGIC.to_le_bytes());
                }
                hdr[16..20].copy_from_slice(&title_id.to_le_bytes());
                if hdr[32..40] == [0u8; 8] {
                    hdr[32..40].copy_from_slice(&msg_id);
                }
                let box_ft = if is_outbox { PATH_OUTBOX_INFO } else { PATH_INBOX_INFO };
                if let Some(box_info) = system.services.cecd.files.get_mut(&(title_id, box_ft)) {
                    if box_info.len() >= BOX_INFO_HEADER_SIZE {
                        let slot_count = (box_info.len() - BOX_INFO_HEADER_SIZE) / MESSAGE_HEADER_SIZE;
                        let existing_slot = (0..slot_count).find(|&i| {
                            let s = BOX_INFO_HEADER_SIZE + i * MESSAGE_HEADER_SIZE;
                            box_info[s + 32..s + 40] == msg_id
                        });
                        if let Some(slot) = existing_slot {
                            let s = BOX_INFO_HEADER_SIZE + slot * MESSAGE_HEADER_SIZE;
                            box_info[s..s + MESSAGE_HEADER_SIZE].copy_from_slice(&hdr);
                        } else {
                            box_info.extend_from_slice(&hdr);
                            let box_size = u32::from_le_bytes([
                                box_info[12],
                                box_info[13],
                                box_info[14],
                                box_info[15],
                            ])
                            .saturating_add(msg_buf_size as u32);
                            box_info[12..16].copy_from_slice(&box_size.to_le_bytes());
                            let msg_num = u32::from_le_bytes([
                                box_info[20],
                                box_info[21],
                                box_info[22],
                                box_info[23],
                            ])
                            .saturating_add(1);
                            box_info[20..24].copy_from_slice(&msg_num.to_le_bytes());
                        }
                        normalize_box_info(box_info);
                    }
                }
            }
            reply(system, &[]);
        }
        // Delete(title_id, path_type, ...)
        0x0008 => {
            let title_id = buffer.get(&mut system.memory, 1);
            let path_type = buffer.get(&mut system.memory, 2);
            match path_type {
                PATH_MBOX_DIR => {
                    system.services.cecd.boxes.remove(&title_id);
                    system.services.cecd.outbox_index.remove(&title_id);
                    system.services.cecd.files.retain(|(kt, _), _| *kt != title_id);
                }
                PATH_INBOX_DIR => {
                    system.services.cecd.files.remove(&(title_id, PATH_INBOX_INFO));
                }
                PATH_OUTBOX_DIR => {
                    system.services.cecd.files.remove(&(title_id, PATH_OUTBOX_INFO));
                    system.services.cecd.files.remove(&(title_id, PATH_OUTBOX_INDEX));
                    system.services.cecd.outbox_index.remove(&title_id);
                }
                ft if ft >= PATH_MBOX_INFO => {
                    system.services.cecd.files.remove(&(title_id, ft));
                }
                _ => {}
            }
            reply(system, &[]);
        }
        // SetData(title_id, buf_size, option, desc, buf_ptr)
        0x0009 => {
            let title_id = buffer.get(&mut system.memory, 1);
            let buf_size = (buffer.get(&mut system.memory, 2) as usize).min(MAX_CEC_TRANSFER);
            let option = buffer.get(&mut system.memory, 3);
            let buf_ptr = buffer.get(&mut system.memory, 5);
            if option == 0 || option == 5 {
                system.services.cecd.outbox_index.insert(title_id, Vec::new());
                system
                    .services
                    .cecd
                    .files
                    .insert((title_id, PATH_OUTBOX_INDEX), build_outbox_index(&[]));
            } else if option == 2 && buf_size >= 8 && buf_ptr != 0 {
                let mut msg_id = [0u8; 8];
                system.memory.read_bytes(buf_ptr, &mut msg_id);
                let entries = system.services.cecd.outbox_index.entry(title_id).or_default();
                if !entries.contains(&msg_id) && entries.len() < OUTBOX_INDEX_MAX_ENTRIES {
                    entries.push(msg_id);
                }
                let built = build_outbox_index(entries);
                system.services.cecd.files.insert((title_id, PATH_OUTBOX_INDEX), built);
            }
            reply(system, &[]);
        }
        // ReadData(dest_size, info_type, param_size, desc_param, param_ptr, desc_dest, dest_ptr)
        0x000A => {
            let dest_size = (buffer.get(&mut system.memory, 1) as usize).min(MAX_CEC_TRANSFER);
            let info_type = buffer.get(&mut system.memory, 2);
            let dest_ptr = buffer.get(&mut system.memory, 7);
            if dest_ptr != 0 && dest_size > 0 {
                match info_type {
                    SYSTEM_INFO_EULA_VERSION => {
                        let ver = [0xFFu8, 0xFFu8];
                        let n = dest_size.min(ver.len());
                        system.memory.write_bytes(dest_ptr, &ver[..n]);
                    }
                    SYSTEM_INFO_EULA_AGREED => {
                        let agreed = [0x01u8];
                        system.memory.write_bytes(dest_ptr, &agreed[..1]);
                    }
                    SYSTEM_INFO_PARENT_CONTROL => {
                        let zeros = vec![0u8; dest_size];
                        system.memory.write_bytes(dest_ptr, &zeros);
                    }
                    _ => {}
                }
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
                if file_type == PATH_INBOX_INFO || file_type == PATH_OUTBOX_INFO {
                    normalize_box_info(&mut data);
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

    #[test]
    fn box_info_outbox_index_and_write_message_round_trip() {
        let (mut system, buffer) = system_with_thread();
        let write_addr = 0x0800_0000u32;
        let read_addr = 0x0800_1000u32;
        let msg_addr = 0x0800_2000u32;
        let msg_id_addr = 0x0800_3000u32;
        let page = system
            .memory
            .phys
            .allocate(crate::memory::MemoryRegion::Application, 0x4000)
            .unwrap();
        system.memory.map(
            write_addr,
            page.addr,
            0x4000,
            crate::memory::Permission::RW,
            crate::memory::MemoryState::Private,
        );

        let title_id = 0x0000_055Du32;
        // 1. OpenAndWrite(file_type = 3/4) with file_size == 0 -> OpenAndRead returns 32 with magic=0x6262 and file_size=32
        for ft in [PATH_INBOX_INFO, PATH_OUTBOX_INFO] {
            let mut box_hdr = vec![0u8; BOX_INFO_HEADER_SIZE];
            box_hdr[0..2].copy_from_slice(&BOX_INFO_MAGIC.to_le_bytes());
            // leave file_size (4..8) == 0 like CreateBox does
            system.memory.write_bytes(write_addr, &box_hdr);

            buffer.set(&mut system.memory, 0, Header::new(0x0011, 4, 4).0);
            buffer.set(&mut system.memory, 1, BOX_INFO_HEADER_SIZE as u32);
            buffer.set(&mut system.memory, 2, title_id);
            buffer.set(&mut system.memory, 3, ft);
            buffer.set(&mut system.memory, 4, 0x0014);
            buffer.set(&mut system.memory, 8, write_addr);
            handle_request(&mut system, Target::service("cecd:u".into(), 0));
            assert_eq!(buffer.get(&mut system.memory, 1), 0);

            buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 4).0);
            buffer.set(&mut system.memory, 1, BOX_INFO_HEADER_SIZE as u32);
            buffer.set(&mut system.memory, 2, title_id);
            buffer.set(&mut system.memory, 3, ft);
            buffer.set(&mut system.memory, 4, 0x0002);
            buffer.set(&mut system.memory, 8, read_addr);
            handle_request(&mut system, Target::service("cecd:u".into(), 0));
            assert_eq!(buffer.get(&mut system.memory, 1), 0);
            assert_eq!(buffer.get(&mut system.memory, 2), 32);

            let mut read_hdr = vec![0u8; 32];
            system.memory.read_bytes(read_addr, &mut read_hdr);
            assert_eq!(u16::from_le_bytes([read_hdr[0], read_hdr[1]]), BOX_INFO_MAGIC);
            assert_eq!(u32::from_le_bytes([read_hdr[4], read_hdr[5], read_hdr[6], read_hdr[7]]), 32);
        }

        // 2. SetData(option = 0) -> OpenRawFile(PATH_OUTBOX_INDEX) returns 8 bytes (magic=0x6767, count=0)
        buffer.set(&mut system.memory, 0, Header::new(0x0009, 3, 2).0);
        buffer.set(&mut system.memory, 1, title_id);
        buffer.set(&mut system.memory, 2, 0);
        buffer.set(&mut system.memory, 3, 0);
        buffer.set(&mut system.memory, 5, 0);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        buffer.set(&mut system.memory, 0, Header::new(0x0001, 3, 2).0);
        buffer.set(&mut system.memory, 1, title_id);
        buffer.set(&mut system.memory, 2, PATH_OUTBOX_INDEX);
        buffer.set(&mut system.memory, 3, 0x0002);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), 8);

        buffer.set(&mut system.memory, 0, Header::new(0x0002, 1, 2).0);
        buffer.set(&mut system.memory, 1, 8);
        buffer.set(&mut system.memory, 3, read_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 2), 8);
        let mut idx_empty = [0u8; 8];
        system.memory.read_bytes(read_addr, &mut idx_empty);
        assert_eq!(u16::from_le_bytes([idx_empty[0], idx_empty[1]]), OUTBOX_INDEX_MAGIC);
        assert_eq!(u32::from_le_bytes([idx_empty[4], idx_empty[5], idx_empty[6], idx_empty[7]]), 0);

        // 3. WriteMessageWithHMAC (0x0007) with zero msg_id generates non-zero ID & appends 112-byte header
        let mut msg = vec![0u8; 256];
        msg[0..2].copy_from_slice(&MESSAGE_HEADER_MAGIC.to_le_bytes());
        msg[4..8].copy_from_slice(&256u32.to_le_bytes());
        system.memory.write_bytes(msg_addr, &msg);
        system.memory.write_bytes(msg_id_addr, &[0u8; 8]);

        buffer.set(&mut system.memory, 0, Header::new(0x0007, 4, 6).0);
        buffer.set(&mut system.memory, 1, title_id);
        buffer.set(&mut system.memory, 2, 1); // is_outbox = true
        buffer.set(&mut system.memory, 3, 8);
        buffer.set(&mut system.memory, 4, 256);
        buffer.set(&mut system.memory, 6, msg_addr);
        buffer.set(&mut system.memory, 10, msg_id_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        let mut gen_id = [0u8; 8];
        system.memory.read_bytes(msg_id_addr, &mut gen_id);
        assert_ne!(gen_id, [0u8; 8]);

        buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 4).0);
        buffer.set(&mut system.memory, 1, 144);
        buffer.set(&mut system.memory, 2, title_id);
        buffer.set(&mut system.memory, 3, PATH_OUTBOX_INFO);
        buffer.set(&mut system.memory, 4, 0x0002);
        buffer.set(&mut system.memory, 8, read_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 2), 144);
        let mut ob_info = vec![0u8; 144];
        system.memory.read_bytes(read_addr, &mut ob_info);
        assert_eq!(u32::from_le_bytes([ob_info[4], ob_info[5], ob_info[6], ob_info[7]]), 144);
        assert_eq!(u32::from_le_bytes([ob_info[20], ob_info[21], ob_info[22], ob_info[23]]), 1);
        assert_eq!(u16::from_le_bytes([ob_info[32], ob_info[33]]), MESSAGE_HEADER_MAGIC);
        assert_eq!(u32::from_le_bytes([ob_info[48], ob_info[49], ob_info[50], ob_info[51]]), title_id);

        // 4. SetData(option = 2, msg_id) appends to OutboxIndex -> 16 bytes with matching msg_id
        buffer.set(&mut system.memory, 0, Header::new(0x0009, 3, 2).0);
        buffer.set(&mut system.memory, 1, title_id);
        buffer.set(&mut system.memory, 2, 8);
        buffer.set(&mut system.memory, 3, 2);
        buffer.set(&mut system.memory, 5, msg_id_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        buffer.set(&mut system.memory, 0, Header::new(0x0001, 3, 2).0);
        buffer.set(&mut system.memory, 1, title_id);
        buffer.set(&mut system.memory, 2, PATH_OUTBOX_INDEX);
        buffer.set(&mut system.memory, 3, 0x0002);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 2), 16);

        buffer.set(&mut system.memory, 0, Header::new(0x0002, 1, 2).0);
        buffer.set(&mut system.memory, 1, 16);
        buffer.set(&mut system.memory, 3, read_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        let mut idx_one = [0u8; 16];
        system.memory.read_bytes(read_addr, &mut idx_one);
        assert_eq!(u16::from_le_bytes([idx_one[0], idx_one[1]]), OUTBOX_INDEX_MAGIC);
        assert_eq!(u32::from_le_bytes([idx_one[4], idx_one[5], idx_one[6], idx_one[7]]), 1);
        assert_eq!(&idx_one[8..16], &gen_id);

        // 5. ReadData(info_type = 1, dest_size = 2) writes EULA version 0xFFFF
        system.memory.write_bytes(read_addr, &[0u8; 2]);
        buffer.set(&mut system.memory, 0, Header::new(0x000A, 3, 4).0);
        buffer.set(&mut system.memory, 1, 2);
        buffer.set(&mut system.memory, 2, SYSTEM_INFO_EULA_VERSION);
        buffer.set(&mut system.memory, 7, read_addr);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        let mut eula = [0u8; 2];
        system.memory.read_bytes(read_addr, &mut eula);
        assert_eq!(eula, [0xFF, 0xFF]);
    }
}
