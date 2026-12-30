//! Lingua Omnibus minimal runtime.
//!
//! Provides panic handler, GC (optional), target-specific assembly,
//! and quantum simulation stubs.
//! See SPEC-04 (Memory Model) and SPEC-05 (Effects & Concurrency).


/// Panic handler — aborts the program with an error message.
#[no_mangle]
pub extern "C" fn lo_panic(msg: *const u8, len: usize) {
    let message = unsafe {
        std::str::from_utf8_unchecked(std::slice::from_raw_parts(msg, len))
    };
    eprintln!("PANIC: {}", message);
    std::process::abort();
}

/// Minimal allocation tracker (GC stub).
pub struct AllocTracker {
    pub allocations: usize,
    pub total_bytes: usize,
}

impl AllocTracker {
    pub fn new() -> Self {
        AllocTracker { allocations: 0, total_bytes: 0 }
    }

    pub fn track(&mut self, size: usize) {
        self.allocations += 1;
        self.total_bytes += size;
    }
}

/// Stack overflow guard (MEM-033).
pub fn check_stack_depth(depth: usize) -> bool {
    depth < 1024 * 1024 // 1 MiB default stack limit
}

// ── GC: thin wrapper over the shared C implementation ──────────────
//
// The mark-and-sweep collector lives in stdlib/core/gc_kernels.c, the same
// file the generated-code backends embed. build.rs compiles it into this
// crate, so there is exactly one implementation (RFC-0006 Q4).

/// Pointer-map descriptor: `bits[i / 8] & (1 << (i % 8))` says whether word
/// `i` holds a pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GcMap {
    words: usize,
    bits: Vec<u8>,
}

impl GcMap {
    /// A map covering `words` words with no pointer words.
    pub fn leaf(words: usize) -> Self {
        Self {
            words,
            bits: vec![0; words.div_ceil(8)],
        }
    }

    /// A map where the given word offsets are pointers.
    pub fn from_offsets(words: usize, offsets: &[usize]) -> Self {
        let mut map = Self::leaf(words);
        for &offset in offsets {
            if offset < words {
                map.bits[offset / 8] |= 1 << (offset % 8);
            }
        }
        map
    }

    pub fn words(&self) -> usize {
        self.words
    }

    pub fn is_pointer_word(&self, word: usize) -> bool {
        word < self.words && (self.bits[word / 8] >> (word % 8)) & 1 == 1
    }
}

pub type GcMapId = u32;

/// Id 0 scans every word conservatively (FFI/unknown data).
pub const GC_MAP_CONSERVATIVE: GcMapId = 0;

extern "C" {
    #[link_name = "lo_alloc"]
    fn c_lo_alloc(size: usize, align: usize) -> *mut u8;
    #[link_name = "lo_alloc_typed"]
    fn c_lo_alloc_typed(size: usize, align: usize, map: u32) -> *mut u8;
    #[link_name = "lo_dealloc_any"]
    fn c_lo_dealloc_any(ptr: *mut u8);
    #[link_name = "lo_gc_collect"]
    fn c_lo_gc_collect();
    #[link_name = "lo_gc_register_main_thread"]
    fn c_lo_gc_register_main_thread();
    #[link_name = "lo_gc_len"]
    fn c_lo_gc_len() -> i64;
    #[link_name = "lo_gc_register_map"]
    fn c_lo_gc_register_map(bits: *const u8, words: u32) -> u32;
    #[link_name = "lo_gc_map_words"]
    fn c_lo_gc_map_words(id: u32) -> u32;
    #[link_name = "lo_gc_map_bit"]
    fn c_lo_gc_map_bit(id: u32, word: u32) -> i32;
    #[link_name = "lo_gc_root_begin"]
    fn c_lo_gc_root_begin();
    #[link_name = "lo_gc_root_add"]
    fn c_lo_gc_root_add(slot: *mut u8, size: usize);
    #[link_name = "lo_gc_root_add_typed"]
    fn c_lo_gc_root_add_typed(slot: *mut u8, map: u32);
    #[link_name = "lo_gc_root_end"]
    fn c_lo_gc_root_end();
    #[link_name = "lo_gc_root_slots"]
    fn c_lo_gc_root_slots() -> usize;
}

/// Register a descriptor and return its id. Descriptors are never removed.
pub fn register_gc_map(map: GcMap) -> GcMapId {
    unsafe { c_lo_gc_register_map(map.bits.as_ptr(), map.words as u32) }
}

pub fn gc_map_words(id: GcMapId) -> usize {
    unsafe { c_lo_gc_map_words(id) as usize }
}

pub fn gc_map_is_pointer(id: GcMapId, word: usize) -> bool {
    unsafe { c_lo_gc_map_bit(id, word as u32) != 0 }
}

pub unsafe fn lo_alloc(size: usize, align: usize) -> *mut u8 {
    c_lo_alloc(size, align)
}

pub unsafe fn lo_alloc_typed(size: usize, align: usize, map: GcMapId) -> *mut u8 {
    c_lo_alloc_typed(size, align, map)
}

pub unsafe fn lo_dealloc(ptr: *mut u8, _size: usize, _align: usize) {
    c_lo_dealloc_any(ptr)
}

pub fn lo_gc_collect() {
    unsafe { c_lo_gc_collect() }
}

/// Register the main thread with the GC so that `lo_gc_collect` correctly
/// accounts for it when computing how many threads must park at a safepoint.
/// Call this once at program startup (before spawning any threads or
/// triggering a collection).
pub fn lo_gc_register_main_thread() {
    unsafe { c_lo_gc_register_main_thread() }
}

pub fn lo_gc_len() -> usize {
    unsafe { c_lo_gc_len() as usize }
}

/// Register `count` stack slots as conservative GC roots.
#[no_mangle]
pub extern "C" fn lo_gc_root_push(slots: *const usize, count: usize) {
    unsafe {
        c_lo_gc_root_begin();
        for index in 0..count {
            c_lo_gc_root_add(*slots.add(index) as *mut u8, std::mem::size_of::<usize>());
        }
    }
}

/// Register `count` stack slots with one descriptor id per slot.
#[no_mangle]
pub extern "C" fn lo_gc_root_push_typed(
    slots: *const usize,
    maps: *const GcMapId,
    count: usize,
) {
    unsafe {
        c_lo_gc_root_begin();
        for index in 0..count {
            let map = if maps.is_null() {
                GC_MAP_CONSERVATIVE
            } else {
                *maps.add(index)
            };
            c_lo_gc_root_add_typed(*slots.add(index) as *mut u8, map);
        }
    }
}

#[no_mangle]
pub extern "C" fn lo_gc_root_pop() {
    unsafe { c_lo_gc_root_end() }
}

#[no_mangle]
pub extern "C" fn lo_gc_root_count() -> usize {
    unsafe { c_lo_gc_root_slots() }
}

// ─────────────────────────────────────────────────────────────
// Hybrid Quantum Runtime
// ─────────────────────────────────────────────────────────────

/// Quantum state vector simulator (hybrid classical-quantum).
/// Simulates up to 20 qubits (2^20 = 1M complex amplitudes).
pub struct QuantumState {
    pub num_qubits: usize,
    pub amplitudes: Vec<(f64, f64)>, // (real, imag) pairs
}

impl QuantumState {
    pub fn new(num_qubits: usize) -> Self {
        let size = 1 << num_qubits;
        let mut amplitudes = vec![(0.0, 0.0); size];
        amplitudes[0] = (1.0, 0.0); // |0...0⟩
        QuantumState { num_qubits, amplitudes }
    }

    /// Apply Hadamard gate to qubit.
    pub fn h(&mut self, qubit: usize) {
        let n = self.num_qubits;
        let size = 1 << n;
        let mut new_amps = self.amplitudes.clone();
        for i in 0..size {
            if (i >> qubit) & 1 == 0 {
                let j = i | (1 << qubit);
                let (a_re, a_im) = self.amplitudes[i];
                let (b_re, b_im) = self.amplitudes[j];
                let inv_sqrt2 = 1.0 / 2.0_f64.sqrt();
                new_amps[i] = ((a_re + b_re) * inv_sqrt2, (a_im + b_im) * inv_sqrt2);
                new_amps[j] = ((a_re - b_re) * inv_sqrt2, (a_im - b_im) * inv_sqrt2);
            }
        }
        self.amplitudes = new_amps;
    }

    /// Apply Pauli-X gate to qubit.
    pub fn x(&mut self, qubit: usize) {
        let size = 1 << self.num_qubits;
        for i in 0..size {
            if (i >> qubit) & 1 == 0 {
                let j = i | (1 << qubit);
                self.amplitudes.swap(i, j);
            }
        }
    }

    /// Apply Pauli-Y gate to qubit.
    pub fn y(&mut self, qubit: usize) {
        let size = 1 << self.num_qubits;
        let mut new_amps = self.amplitudes.clone();
        for i in 0..size {
            if (i >> qubit) & 1 == 0 {
                let j = i | (1 << qubit);
                let (a_re, a_im) = self.amplitudes[i];
                let (b_re, b_im) = self.amplitudes[j];
                // Y = [[0, -i], [i, 0]]
                new_amps[i] = (b_im, -b_re);
                new_amps[j] = (-a_im, a_re);
            }
        }
        self.amplitudes = new_amps;
    }

    /// Apply Pauli-Z gate to qubit.
    pub fn z(&mut self, qubit: usize) {
        let size = 1 << self.num_qubits;
        for i in 0..size {
            if (i >> qubit) & 1 == 1 {
                let (re, im) = self.amplitudes[i];
                self.amplitudes[i] = (-re, -im);
            }
        }
    }

    /// Apply CNOT gate (control, target).
    pub fn cnot(&mut self, control: usize, target: usize) {
        let size = 1 << self.num_qubits;
        let mut new_amps = self.amplitudes.clone();
        for i in 0..size {
            if (i >> control) & 1 == 1 {
                let j = i ^ (1 << target);
                new_amps[j] = self.amplitudes[i];
            }
        }
        // Need to handle the case where control=0 (identity)
        for i in 0..size {
            if (i >> control) & 1 == 0 {
                new_amps[i] = self.amplitudes[i];
            }
        }
        self.amplitudes = new_amps;
    }

    /// Measure a qubit, collapsing the state. Returns 0 or 1.
    pub fn measure(&mut self, qubit: usize) -> i32 {
        let size = 1 << self.num_qubits;
        // Calculate probability of measuring 0
        let mut prob_0 = 0.0;
        for i in 0..size {
            if (i >> qubit) & 1 == 0 {
                let (re, im) = self.amplitudes[i];
                prob_0 += re * re + im * im;
            }
        }
        // Probabilistic measurement: sample a uniform random number in [0, 1).
        // (Previous implementation used a fixed 0.5 threshold, which made
        //  measurement deterministic and biased for non-trivial states.)
        let r: f64 = {
            use std::time::{SystemTime, UNIX_EPOCH};
            static mut SEED: u64 = 0x9e3779b97f4a7c15;
            let t = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0);
            unsafe {
                SEED = SEED.wrapping_mul(6364136223846793005).wrapping_add(t | 1);
                (SEED >> 11) as f64 / (1u64 << 53) as f64
            }
        };
        let result = if r < prob_0 { 0 } else { 1 };

        // Collapse state
        let norm = if result == 0 {
            1.0 / prob_0.sqrt()
        } else {
            1.0 / (1.0 - prob_0).sqrt()
        };
        for i in 0..size {
            if (i >> qubit) & 1 == result as usize {
                let (re, im) = self.amplitudes[i];
                self.amplitudes[i] = (re * norm, im * norm);
            } else {
                self.amplitudes[i] = (0.0, 0.0);
            }
        }
        result
    }

    /// Get probability of measuring |0⟩ for a qubit.
    pub fn prob_zero(&self, qubit: usize) -> f64 {
        let size = 1 << self.num_qubits;
        let mut prob = 0.0;
        for i in 0..size {
            if (i >> qubit) & 1 == 0 {
                let (re, im) = self.amplitudes[i];
                prob += re * re + im * im;
            }
        }
        prob
    }
}

/// Quantum simulation stub — allocates a qubit in |0⟩ state.
#[no_mangle]
pub extern "C" fn lo_qubit_alloc() -> usize {
    0 // Returns handle 0
}

/// Quantum simulation stub — measures a qubit, returns 0 or 1.
#[no_mangle]
pub extern "C" fn lo_qubit_measure(qubit: usize) -> i32 {
    0 // Stub: always returns 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The GC heap is global; serialize tests that observe its length.
    static GC_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn gc_test_guard() -> std::sync::MutexGuard<'static, ()> {
        GC_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    #[test]
    fn alloc_dealloc_roundtrip() {
        let _guard = gc_test_guard();
        unsafe {
            let ptr = lo_alloc(16, 8);
            assert!(!ptr.is_null());
            assert_eq!(lo_gc_len(), 1);
            lo_dealloc(ptr, 16, 8);
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_collect_frees_unrooted() {
        let _guard = gc_test_guard();
        unsafe {
            let p1 = lo_alloc(16, 8);
            let p2 = lo_alloc(32, 8);
            let mut a = p1;
            let mut b = p2;
            let slots = [
                (&mut a as *mut *mut u8) as usize,
                (&mut b as *mut *mut u8) as usize,
            ];
            lo_gc_root_push(slots.as_ptr(), 2);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 2);
            lo_gc_root_pop();
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_collect_empty_is_noop() {
        let _guard = gc_test_guard();
        lo_gc_collect();
        assert_eq!(lo_gc_len(), 0);
    }

    #[test]
    fn gc_traces_from_registered_roots() {
        let _guard = gc_test_guard();
        unsafe {
            let a = lo_alloc(16, 8);
            let b = lo_alloc(16, 8);
            // a references b
            *(a as *mut usize) = b as usize;

            let mut root = a;
            let slot = (&mut root as *mut *mut u8) as usize;
            let slots = [slot];
            lo_gc_root_push(slots.as_ptr(), 1);
            assert_eq!(lo_gc_root_count(), 1);

            lo_gc_collect();
            assert_eq!(lo_gc_len(), 2, "root a must keep its referent b alive");

            lo_gc_root_pop();
            assert_eq!(lo_gc_root_count(), 0);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_reads_the_slot_at_collection_time() {
        let _guard = gc_test_guard();
        unsafe {
            let a = lo_alloc(16, 8);
            let b = lo_alloc(16, 8);
            let mut root = a;
            let slot = (&mut root as *mut *mut u8) as usize;
            let slots = [slot];
            lo_gc_root_push(slots.as_ptr(), 1);

            root = b; // the slot, not its old value, is the root
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 1, "only b is reachable now");

            lo_gc_root_pop();
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_marks_interior_pointers() {
        let _guard = gc_test_guard();
        unsafe {
            let object = lo_alloc(32, 8);
            let mut root = object.add(8);
            let slot = (&mut root as *mut *mut u8) as usize;
            let slots = [slot];
            lo_gc_root_push(slots.as_ptr(), 1);

            lo_gc_collect();
            assert_eq!(lo_gc_len(), 1, "an interior pointer keeps the object");

            lo_gc_root_pop();
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_ignores_unknown_root_values() {
        let _guard = gc_test_guard();
        let mut root = 0xdead_beef as *mut u8;
        let slot = (&mut root as *mut *mut u8) as usize;
        let slots = [slot];
        lo_gc_root_push(slots.as_ptr(), 1);
        lo_gc_collect();
        assert_eq!(lo_gc_len(), 0);
        lo_gc_root_pop();
    }

    #[test]
    fn gc_maps_register_and_describe_words() {
        let _guard = gc_test_guard();
        let map = GcMap::from_offsets(3, &[1]);
        assert!(map.is_pointer_word(1));
        assert!(!map.is_pointer_word(0));
        assert!(!map.is_pointer_word(3));
        let id = register_gc_map(map);
        assert_ne!(id, GC_MAP_CONSERVATIVE);
        assert_eq!(gc_map_words(id), 3);
        assert!(gc_map_is_pointer(id, 1));
        assert!(!gc_map_is_pointer(id, 0));
    }

    #[test]
    fn gc_precise_root_ignores_integer_lookalike() {
        let _guard = gc_test_guard();
        unsafe {
            let object = lo_alloc(16, 8);
            let mut slot = object as usize;
            let map = register_gc_map(GcMap::leaf(1));
            let slots = [&mut slot as *mut usize as usize];
            let maps = [map];
            lo_gc_root_push_typed(slots.as_ptr(), maps.as_ptr(), 1);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0, "a precise leaf map must not retain the object");
            lo_gc_root_pop();
        }
    }

    #[test]
    fn gc_conservative_root_retains_integer_lookalike() {
        let _guard = gc_test_guard();
        unsafe {
            let object = lo_alloc(16, 8);
            let mut slot = object as usize;
            let slots = [&mut slot as *mut usize as usize];
            lo_gc_root_push(slots.as_ptr(), 1);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 1, "the conservative scan keeps the lookalike");
            lo_gc_root_pop();
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_precise_object_map_traces_only_pointer_words() {
        let _guard = gc_test_guard();
        unsafe {
            let object_map = register_gc_map(GcMap::from_offsets(2, &[0]));
            let a = lo_alloc_typed(16, 8, object_map);
            let b = lo_alloc(16, 8);
            let c = lo_alloc(16, 8);
            *(a as *mut usize) = b as usize; // pointer word
            *((a as *mut usize).add(1)) = c as usize; // data word

            let mut root = a;
            let root_map = register_gc_map(GcMap::from_offsets(1, &[0]));
            let slots = [&mut root as *mut *mut u8 as usize];
            let maps = [root_map];
            lo_gc_root_push_typed(slots.as_ptr(), maps.as_ptr(), 1);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 2, "a and its pointer field b survive; c does not");
            lo_gc_root_pop();
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_collects_cycles() {
        let _guard = gc_test_guard();
        unsafe {
            let map = register_gc_map(GcMap::from_offsets(1, &[0]));
            let a = lo_alloc_typed(16, 8, map);
            let b = lo_alloc_typed(16, 8, map);
            *(a as *mut usize) = b as usize;
            *(b as *mut usize) = a as usize;

            let mut root = a;
            let slots = [&mut root as *mut *mut u8 as usize];
            let maps = [map];
            lo_gc_root_push_typed(slots.as_ptr(), maps.as_ptr(), 1);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 2, "the cycle is reachable from the root");
            lo_gc_root_pop();
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 0, "an unreachable cycle is collected");
        }
    }
}
