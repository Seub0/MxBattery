//! Canaux HID++ réels : énumération et entrées/sorties asynchrones de Windows.

use crate::hidpp::{Report, LEN, REPORT_LONG};
use crate::monitor::{Bus, Input, Kind};
use crate::win::{unix_now, wide};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::System::IO::*;

/// Identifiant USB de Logitech, présent aussi dans les chemins Bluetooth.
const LOGITECH: u16 = 0x046D;
pub const LOGITECH_TEXT: &str = "046d";

/// Événement Windows, utilisable pour réveiller la surveillance depuis un autre fil.
pub struct Event(HANDLE);

unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new(manual: bool) -> Self {
        Event(unsafe { CreateEventW(null(), manual as i32, 0, null()) })
    }

    pub fn set(&self) {
        unsafe { SetEvent(self.0) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Zone mémoire confiée à Windows pendant une opération : elle ne doit ni bouger ni disparaître.
struct Transfer {
    ov: *mut OVERLAPPED,
    buf: *mut u8,
    len: usize,
    event: Event,
}

impl Transfer {
    fn new(len: usize) -> Self {
        let buf = Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8;
        Transfer { ov: Box::into_raw(Box::new(unsafe { std::mem::zeroed() })), buf, len, event: Event::new(true) }
    }

    fn prepare(&mut self) {
        unsafe {
            ResetEvent(self.event.0);
            *self.ov = std::mem::zeroed();
            (*self.ov).hEvent = self.event.0;
        }
    }

    fn finish(&mut self, file: HANDLE) -> Option<usize> {
        let mut n = 0;
        (unsafe { GetOverlappedResult(file, self.ov, &mut n, 0) } != 0).then_some(n as usize)
    }

    /// Annule l'opération et attend que Windows ait fini de toucher à la mémoire.
    fn cancel(&mut self, file: HANDLE) {
        unsafe {
            let mut n = 0;
            CancelIoEx(file, self.ov);
            GetOverlappedResult(file, self.ov, &mut n, 1);
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        unsafe {
            drop(Box::from_raw(self.ov));
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(self.buf, self.len)));
        }
    }
}

struct Channel {
    id: u32,
    path: String,
    kind: Kind,
    file: HANDLE,
    input: Transfer,
    output: Transfer,
    reading: bool,
}

impl Channel {
    fn open(id: u32, found: &Found) -> Option<Self> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let path = wide(&found.path);
        let access = GENERIC_READ | GENERIC_WRITE;
        let file = unsafe {
            CreateFileW(path.as_ptr(), access, share, null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED, null_mut())
        };
        if file == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut c = Channel {
            id,
            path: found.path.clone(),
            kind: found.kind,
            file,
            input: Transfer::new(found.input_len),
            output: Transfer::new(found.output_len),
            reading: false,
        };
        c.start_read().then_some(c)
    }

    /// Une lecture est toujours en attente, c'est ce qui rend les changements instantanés.
    fn start_read(&mut self) -> bool {
        self.input.prepare();
        let ok = unsafe { ReadFile(self.file, self.input.buf, self.input.len as u32, null_mut(), self.input.ov) };
        self.reading = ok != 0 || unsafe { GetLastError() } == ERROR_IO_PENDING;
        self.reading
    }

    fn write(&mut self, r: &Report) -> bool {
        self.output.prepare();
        unsafe {
            std::ptr::write_bytes(self.output.buf, 0, self.output.len);
            std::ptr::copy_nonoverlapping(r.as_ptr(), self.output.buf, LEN);
            let ok = WriteFile(self.file, self.output.buf, self.output.len as u32, null_mut(), self.output.ov);
            if ok == 0 && GetLastError() != ERROR_IO_PENDING {
                return false;
            }
            if WaitForSingleObject(self.output.event.0, 1000) != WAIT_OBJECT_0 {
                self.output.cancel(self.file);
                return false;
            }
        }
        self.output.finish(self.file).is_some()
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        if self.reading {
            self.input.cancel(self.file);
        }
        unsafe { CloseHandle(self.file) };
    }
}

pub struct HidBus {
    channels: Vec<Channel>,
    next_id: u32,
    wake: Arc<Event>,
}

impl HidBus {
    /// `wake` interrompt une attente en cours.
    pub fn new(wake: Arc<Event>) -> Self {
        HidBus { channels: Vec::new(), next_id: 1, wake }
    }
}

impl Bus for HidBus {
    fn sync(&mut self) {
        let found = find_channels();
        self.channels.retain(|c| found.iter().any(|f| f.path == c.path));
        for f in &found {
            // WaitForMultipleObjects accepte 64 objets au plus
            if self.channels.len() < 60 && !self.channels.iter().any(|c| c.path == f.path) {
                if let Some(c) = Channel::open(self.next_id, f) {
                    self.channels.push(c);
                    self.next_id += 1;
                }
            }
        }
    }

    fn channels(&self) -> Vec<(u32, Kind)> {
        self.channels.iter().map(|c| (c.id, c.kind)).collect()
    }

    fn path(&self, ch: u32) -> String {
        self.channels.iter().find(|c| c.id == ch).map(|c| c.path.clone()).unwrap_or_default()
    }

    fn write(&mut self, ch: u32, r: &Report) -> bool {
        self.channels.iter_mut().find(|c| c.id == ch).is_some_and(|c| c.write(r))
    }

    fn read(&mut self, timeout: Duration) -> Input {
        let deadline = Instant::now() + timeout;
        loop {
            let mut events = vec![self.wake.0];
            events.extend(self.channels.iter().map(|c| c.input.event.0));
            // Arrondi vers le haut, sinon la dernière milliseconde tournerait à vide
            let left = deadline.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000);
            let ms = left.min(INFINITE as u128 - 1) as u32;
            let hit = unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, ms) };
            if hit == WAIT_FAILED {
                std::thread::sleep(Duration::from_millis(100)); // ne devrait jamais arriver
                return Input::Idle;
            }
            let i = hit.wrapping_sub(WAIT_OBJECT_0) as usize;
            if i == 0 || i > self.channels.len() {
                return Input::Idle;
            }
            let c = &mut self.channels[i - 1];
            let n = c.input.finish(c.file);
            let data = unsafe { std::slice::from_raw_parts(c.input.buf, c.input.len) };
            let report = match n {
                Some(n) if n >= LEN && data[0] == REPORT_LONG => Some(<Report>::try_from(&data[..LEN]).unwrap()),
                _ => None,
            };
            c.reading = false;
            if n.is_none() || !c.start_read() {
                return Input::Lost(self.channels.remove(i - 1).id);
            }
            if let Some(r) = report {
                return Input::Report(c.id, r);
            }
        }
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn clock(&self) -> u64 {
        unix_now()
    }
}

struct Found {
    path: String,
    kind: Kind,
    input_len: usize,
    output_len: usize,
}

/// Cherche les canaux HID++ « trames longues » de tous les appareils Logitech présents.
fn find_channels() -> Vec<Found> {
    let mut list = Vec::new();
    unsafe {
        let mut guid = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(&guid, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return list;
        }
        for i in 0.. {
            let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            data.cbSize = size_of_val(&data) as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &guid, i, &mut data) == 0 {
                break;
            }
            let mut size = 0;
            SetupDiGetDeviceInterfaceDetailW(set, &data, null_mut(), 0, &mut size, null_mut());
            if (size as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
                continue;
            }
            let mut detail = vec![0u64; (size as usize).div_ceil(8)]; // u64 pour l'alignement
            let p = detail.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*p).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, p, size, null_mut(), null_mut()) == 0 {
                continue;
            }
            let start = std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
            let text = std::slice::from_raw_parts((p as *const u8).add(start) as *const u16, (size as usize - start) / 2);
            let path = crate::win::from_wide(text);
            if path.to_ascii_lowercase().contains(LOGITECH_TEXT) {
                list.extend(inspect(path));
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    list
}

fn inspect(path: String) -> Option<Found> {
    unsafe {
        let name = wide(&path);
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let h = CreateFileW(name.as_ptr(), 0, share, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let mut attributes: HIDD_ATTRIBUTES = std::mem::zeroed();
        attributes.Size = size_of_val(&attributes) as u32;
        let mut parsed: PHIDP_PREPARSED_DATA = 0;
        let ok = HidD_GetAttributes(h, &mut attributes)
            && attributes.VendorID == LOGITECH
            && HidD_GetPreparsedData(h, &mut parsed);
        if ok {
            HidP_GetCaps(parsed, &mut caps);
            HidD_FreePreparsedData(parsed);
        }
        CloseHandle(h);
        // 0xFF00/0x0002 : récepteur. 0xFF43/0xXX02 : appareil direct, l'octet haut dit seulement
        // quels autres formats de trame il connaît (0x0202 en Bluetooth).
        let kind = match (caps.UsagePage, caps.Usage) {
            (0xFF00, 0x0002) => Kind::Receiver,
            (0xFF43, usage) if usage & 0xFF == 0x02 => Kind::Direct,
            _ => return None,
        };
        let (input_len, output_len) = (caps.InputReportByteLength as usize, caps.OutputReportByteLength as usize);
        (ok && input_len >= LEN && output_len >= LEN).then_some(Found { path, kind, input_len, output_len })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hidpp;
    use crate::monitor::{Control, Monitor, Snapshot};
    use crate::sim::{Sim, SimBattery, SimDevice};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use windows_sys::Win32::System::Pipes::*;

    enum Order {
        Battery(SimBattery),
        Unplug,
    }

    /// Récepteur joué par un tube nommé : mêmes appels Windows qu'un vrai canal HID, trames de
    /// `len` octets, et un appareil simulé au bout.
    fn pipe_receiver(name: &str, len: usize) -> (Found, mpsc::Sender<Order>) {
        let path = format!(r"\\.\pipe\mxbattery-{name}-{}", std::process::id());
        let (orders, inbox) = mpsc::channel();
        let pipe = unsafe {
            let mode = PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT;
            CreateNamedPipeW(wide(&path).as_ptr(), PIPE_ACCESS_DUPLEX, mode, 1, 4096, 4096, 0, null())
        } as usize;
        assert_ne!(pipe as HANDLE, INVALID_HANDLE_VALUE);
        std::thread::spawn(move || unsafe {
            let pipe = pipe as HANDLE;
            ConnectNamedPipe(pipe, null_mut());
            let mut sim = Sim::new();
            let ch = sim.plug(Kind::Receiver);
            sim.pair(ch, 2, SimDevice::new("MX Master 3S", 1, SimBattery::Unified { percent: 55, status: 0 }));
            sim.sync();
            loop {
                match inbox.try_recv() {
                    Ok(Order::Battery(b)) => sim.battery(ch, 2, b),
                    Ok(Order::Unplug) | Err(mpsc::TryRecvError::Disconnected) => break,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                let mut waiting = 0;
                PeekNamedPipe(pipe, null_mut(), 0, null_mut(), &mut waiting, null_mut());
                if waiting > 0 {
                    let (mut buf, mut n) = (vec![0u8; len], 0);
                    ReadFile(pipe, buf.as_mut_ptr(), len as u32, &mut n, null_mut());
                    assert_eq!(n as usize, len, "trame de la taille annoncée");
                    sim.write(ch, buf[..LEN].try_into().unwrap());
                }
                while let Input::Report(_, r) = sim.read(Duration::from_millis(20)) {
                    let mut buf = vec![0u8; len];
                    buf[..LEN].copy_from_slice(&r);
                    WriteFile(pipe, buf.as_ptr(), len as u32, null_mut(), null_mut());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            DisconnectNamedPipe(pipe);
            CloseHandle(pipe);
        });
        (Found { path, kind: Kind::Receiver, input_len: len, output_len: len }, orders)
    }

    fn attach(bus: &mut HidBus, found: &Found) {
        let c = Channel::open(bus.next_id, found).expect("canal ouvert");
        bus.next_id += 1;
        bus.channels.push(c);
    }

    #[test]
    fn real_io_from_scan_to_unplug() {
        for len in [LEN, 64] {
            let (found, orders) = pipe_receiver(&format!("io{len}"), len);
            let wake = Arc::new(Event::new(false));
            let (for_bus, control) = (wake.clone(), Arc::new(Control::default()));
            let (tx, rx) = mpsc::channel::<Snapshot>();
            let for_thread = control.clone();
            let thread = std::thread::spawn(move || {
                let mut bus = PipeBus(HidBus::new(for_bus));
                attach(&mut bus.0, &found);
                Monitor::new(bus, for_thread, Box::new(move |s| drop(tx.send(s.clone())))).run();
            });
            let next = || rx.recv_timeout(Duration::from_secs(5)).expect("pas de nouvelle");

            let first = next();
            assert_eq!(first.devices[0].name.as_deref(), Some("MX Master 3S"));
            assert_eq!((first.devices[0].reading.percent, first.scans), (Some(55), 0));
            assert_eq!(next().scans, 1); // fin de l'attente des places vides

            // Changement signalé par la souris : reçu sans rien demander
            let t = Instant::now();
            orders.send(Order::Battery(SimBattery::Unified { percent: 54, status: 1 })).unwrap();
            let s = next();
            assert!(s.devices[0].reading.charging && s.devices[0].reading.percent == Some(54));
            assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());

            // « Actualiser » interrompt l'attente
            let t = Instant::now();
            control.refresh.store(true, Ordering::Release);
            wake.set();
            next();
            assert!(t.elapsed() < Duration::from_millis(1000), "{:?}", t.elapsed());
            next();

            orders.send(Order::Unplug).unwrap();
            assert!(!next().devices[0].online);

            control.quit.store(true, Ordering::Release);
            wake.set();
            thread.join().unwrap();
        }
    }

    #[test]
    fn closing_with_a_read_in_progress() {
        let (found, orders) = pipe_receiver("close", LEN);
        let mut bus = HidBus::new(Arc::new(Event::new(false)));
        attach(&mut bus, &found);
        let t = Instant::now();
        assert!(matches!(bus.read(Duration::from_millis(50)), Input::Idle));
        assert!(t.elapsed() >= Duration::from_millis(49));
        assert!(bus.write(1, &hidpp::request(2, 0, 0, 1, &[0x10, 0x04])));
        assert!(matches!(bus.read(Duration::from_secs(2)), Input::Report(1, r) if r[1] == 2));
        drop(bus); // la lecture en attente est annulée proprement
        drop(orders);
    }

    #[test]
    fn looking_for_devices_does_not_fail() {
        find_channels();
    }

    /// Le vrai bus, sans la recherche des appareils du PC.
    struct PipeBus(HidBus);

    impl Bus for PipeBus {
        fn sync(&mut self) {}
        fn channels(&self) -> Vec<(u32, Kind)> {
            self.0.channels()
        }
        fn path(&self, ch: u32) -> String {
            self.0.path(ch)
        }
        fn write(&mut self, ch: u32, r: &Report) -> bool {
            self.0.write(ch, r)
        }
        fn read(&mut self, timeout: Duration) -> Input {
            self.0.read(timeout)
        }
        fn now(&self) -> Instant {
            self.0.now()
        }
        fn clock(&self) -> u64 {
            self.0.clock()
        }
    }
}
