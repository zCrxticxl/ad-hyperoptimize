//! Windows performance counters (PDH) by their English path, so they work on
//! every display language (PdhAddEnglishCounterW).

/// % of nominal CPU frequency (> 100 = boost).
pub const CPU_PERFORMANCE: &str = "\\Processor Information(_Total)\\% Processor Performance";
/// % of maximum frequency the CPU is currently allowed (< 100 = limited by
/// power, temperature or firmware).
pub const CPU_PERFORMANCE_LIMIT: &str = "\\Processor Information(_Total)\\% Performance Limit";
/// Share of CPU time spent in deferred procedure calls (driver work).
pub const CPU_DPC_TIME: &str = "\\Processor(_Total)\\% DPC Time";
/// Reads from disk to resolve hard page faults.
pub const HARD_FAULTS: &str = "\\Memory\\Page Reads/sec";

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    type HQuery = *mut c_void;
    type HCounter = *mut c_void;

    #[repr(C)]
    struct FmtValue {
        c_status: u32,
        _pad: u32,
        double_value: f64,
    }

    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;

    #[link(name = "pdh")]
    extern "system" {
        fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut HQuery) -> i32;
        fn PdhAddEnglishCounterW(q: HQuery, path: *const u16, user: usize, c: *mut HCounter)
            -> i32;
        fn PdhCollectQueryData(q: HQuery) -> i32;
        fn PdhGetFormattedCounterValue(
            c: HCounter,
            fmt: u32,
            ctype: *mut u32,
            val: *mut FmtValue,
        ) -> i32;
        fn PdhGetFormattedCounterArrayW(
            c: HCounter,
            fmt: u32,
            size: *mut u32,
            count: *mut u32,
            items: *mut FmtItem,
        ) -> i32;
        fn PdhCloseQuery(q: HQuery) -> i32;
    }

    /// PDH_FMT_COUNTERVALUE_ITEM_W
    #[repr(C)]
    struct FmtItem {
        name: *const u16,
        value: FmtValue,
    }
    const PDH_MORE_DATA: i32 = 0x8000_07D2u32 as i32;

    /// All instances of each wildcard counter, measured over `interval`. A
    /// counter this PC does not have yields an empty list.
    pub fn sample_instances(
        paths: &[&str],
        interval: std::time::Duration,
    ) -> Vec<Vec<(String, f64)>> {
        // SAFETY: the query owns its counters and is closed on every path.
        unsafe {
            let mut q: HQuery = std::ptr::null_mut();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                return paths.iter().map(|_| vec![]).collect();
            }
            let counters: Vec<Option<HCounter>> = paths
                .iter()
                .map(|p| {
                    let mut c: HCounter = std::ptr::null_mut();
                    (PdhAddEnglishCounterW(q, wide(p).as_ptr(), 0, &mut c) == 0).then_some(c)
                })
                .collect();
            PdhCollectQueryData(q);
            std::thread::sleep(interval);
            PdhCollectQueryData(q);
            let out = counters
                .iter()
                .map(|c| c.map(|c| instances(c)).unwrap_or_default())
                .collect();
            PdhCloseQuery(q);
            out
        }
    }

    /// SAFETY: `c` must belong to an open query.
    unsafe fn instances(c: HCounter) -> Vec<(String, f64)> {
        let (mut size, mut count) = (0u32, 0u32);
        let status = PdhGetFormattedCounterArrayW(
            c,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            std::ptr::null_mut(),
        );
        if status != PDH_MORE_DATA || size == 0 {
            return vec![];
        }
        // u64 storage keeps the items aligned; names follow in the same buffer.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr().cast::<FmtItem>();
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0 {
            return vec![];
        }
        std::slice::from_raw_parts(items, count as usize)
            .iter()
            // 0 = valid, 1 = new data
            .filter(|i| i.value.c_status <= 1 && !i.name.is_null())
            .map(|i| {
                let len = (0..).take_while(|&n| *i.name.add(n) != 0).count();
                let name = std::slice::from_raw_parts(i.name, len);
                (String::from_utf16_lossy(name), i.value.double_value)
            })
            .collect()
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub struct PerfCounter {
        query: HQuery,
        counter: HCounter,
    }
    // Raw handles are only used from the thread that owns the counter.
    unsafe impl Send for PerfCounter {}

    impl PerfCounter {
        pub fn new(path: &str) -> Option<Self> {
            unsafe {
                let mut q: HQuery = std::ptr::null_mut();
                if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                    return None;
                }
                let path = wide(path);
                let mut c: HCounter = std::ptr::null_mut();
                if PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) != 0 {
                    PdhCloseQuery(q);
                    return None;
                }
                PdhCollectQueryData(q); // prime; rates need two samples
                Some(Self {
                    query: q,
                    counter: c,
                })
            }
        }

        /// Current value; call at most once per sampling interval.
        pub fn read(&self) -> Option<f64> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let mut val = FmtValue {
                    c_status: 0,
                    _pad: 0,
                    double_value: 0.0,
                };
                let mut ctype = 0u32;
                if PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE, &mut ctype, &mut val)
                    != 0
                {
                    return None;
                }
                Some(val.double_value)
            }
        }
    }

    impl Drop for PerfCounter {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

#[cfg(windows)]
pub use imp::{sample_instances, PerfCounter};

/// Non-Windows builds (tests): counters are unavailable.
#[cfg(not(windows))]
pub struct PerfCounter;

#[cfg(not(windows))]
impl PerfCounter {
    pub fn new(_path: &str) -> Option<Self> {
        None
    }
    pub fn read(&self) -> Option<f64> {
        None
    }
}
