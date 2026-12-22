//! Lingua Omnibus minimal runtime.
//!
//! Provides panic handler, GC (optional), target-specific assembly,
//! and quantum simulation stubs.
//! See SPEC-04 (Memory Model) and SPEC-05 (Effects & Concurrency).

use std::alloc::{self, Layout};
use std::sync::{Mutex, OnceLock};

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

/// Global GC heap (mark-and-sweep). Lazily initialized on first use.
static GC_HEAP: OnceLock<Mutex<GcHeap>> = OnceLock::new();

fn gc_heap() -> &'static Mutex<GcHeap> {
    GC_HEAP.get_or_init(|| Mutex::new(GcHeap::new()))
}

/// Pointer-map descriptor for a heap object or a root slot (RFC-0006).
/// `bits[i / 8] & (1 << (i % 8))` says whether word `i` holds a pointer.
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

static GC_MAPS: OnceLock<Mutex<Vec<GcMap>>> = OnceLock::new();

fn gc_maps() -> &'static Mutex<Vec<GcMap>> {
    GC_MAPS.get_or_init(|| Mutex::new(vec![GcMap::leaf(0)]))
}

/// Register a descriptor and return its id. Descriptors are never removed.
pub fn register_gc_map(map: GcMap) -> GcMapId {
    let mut maps = gc_maps().lock().unwrap();
    maps.push(map);
    (maps.len() - 1) as GcMapId
}

fn gc_map(id: GcMapId) -> Option<GcMap> {
    gc_maps().lock().unwrap().get(id as usize).cloned()
}

#[derive(Clone, Copy)]
struct RootSlot {
    address: usize,
    map: GcMapId,
}

/// Registered root frames: each frame holds the addresses of stack slots and
/// the descriptor describing which words in them are pointers.
static GC_ROOTS: OnceLock<Mutex<Vec<Vec<RootSlot>>>> = OnceLock::new();

fn gc_roots() -> &'static Mutex<Vec<Vec<RootSlot>>> {
    GC_ROOTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn push_root_frame(slots: *const usize, maps: *const GcMapId, count: usize) {
    let mut frame = Vec::with_capacity(count);
    if count > 0 && !slots.is_null() {
        let addresses = unsafe { std::slice::from_raw_parts(slots, count) };
        let map_ids = if maps.is_null() {
            None
        } else {
            Some(unsafe { std::slice::from_raw_parts(maps, count) })
        };
        for (index, &address) in addresses.iter().enumerate() {
            frame.push(RootSlot {
                address,
                map: map_ids.map(|ids| ids[index]).unwrap_or(GC_MAP_CONSERVATIVE),
            });
        }
    }
    gc_roots().lock().unwrap().push(frame);
}

/// Register `count` stack slots as conservative GC roots. Each element of
/// `slots` is the address of a pointer-sized variable (a `void**` from C).
/// Must be paired with `lo_gc_root_pop`.
#[no_mangle]
pub extern "C" fn lo_gc_root_push(slots: *const usize, count: usize) {
    push_root_frame(slots, std::ptr::null(), count);
}

/// Register `count` stack slots with one descriptor id per slot.
#[no_mangle]
pub extern "C" fn lo_gc_root_push_typed(
    slots: *const usize,
    maps: *const GcMapId,
    count: usize,
) {
    push_root_frame(slots, maps, count);
}

/// Drop the most recently registered root frame.
#[no_mangle]
pub extern "C" fn lo_gc_root_pop() {
    let mut roots = gc_roots().lock().unwrap();
    if roots.pop().is_none() {
        eprintln!("PANIC: lo_gc_root_pop without a matching lo_gc_root_push");
        std::process::abort();
    }
}

/// Number of root slots currently registered (diagnostics/tests).
#[no_mangle]
pub extern "C" fn lo_gc_root_count() -> usize {
    gc_roots().lock().unwrap().iter().map(Vec::len).sum()
}

/// Heap allocation with a conservative descriptor (FFI/unknown data).
#[no_mangle]
pub unsafe fn lo_alloc(size: usize, align: usize) -> *mut u8 {
    lo_alloc_typed(size, align, GC_MAP_CONSERVATIVE)
}

/// Heap allocation with an explicit pointer map (RFC-0006).
#[no_mangle]
pub unsafe fn lo_alloc_typed(size: usize, align: usize, map: GcMapId) -> *mut u8 {
    let layout = Layout::from_size_align(size, align).unwrap_or_else(|_| {
        eprintln!("PANIC: invalid allocation layout");
        std::process::abort();
    });
    let ptr = alloc::alloc(layout);
    if ptr.is_null() {
        eprintln!("PANIC: out of memory");
        std::process::abort();
    }
    let mut heap = gc_heap().lock().unwrap();
    heap.objects.push(ptr);
    heap.sizes.push(size);
    heap.aligns.push(align);
    heap.marked.push(false);
    heap.maps.push(map);
    ptr
}

/// Heap deallocation. Untracks the pointer, then frees it.
#[no_mangle]
pub unsafe fn lo_dealloc(ptr: *mut u8, size: usize, align: usize) {
    let layout = Layout::from_size_align(size, align).unwrap_or_else(|_| {
        eprintln!("PANIC: invalid deallocation layout");
        std::process::abort();
    });
    {
        let mut heap = gc_heap().lock().unwrap();
        if let Some(pos) = heap.objects.iter().position(|&p| p == ptr) {
            heap.objects.remove(pos);
            heap.sizes.remove(pos);
            heap.aligns.remove(pos);
            heap.marked.remove(pos);
            heap.maps.remove(pos);
        }
    }
    alloc::dealloc(ptr, layout);
}

/// Run one mark-and-sweep GC cycle: mark every object reachable from the
/// registered roots (conservatively tracing pointer words), free the rest,
/// then clear marks for the next cycle.
///
/// Collection is stop-the-world: callers must ensure other threads are not
/// running or have parked with their roots registered.
#[no_mangle]
pub extern "C" fn lo_gc_collect() {
    let mut heap = gc_heap().lock().unwrap();
    {
        let roots = gc_roots().lock().unwrap();
        mark_reachable(&mut heap, &roots[..]);
    }
    heap.sweep();
}

/// Mark phase: seed the worklist from the registered roots using each slot's
/// descriptor (conservative for id 0), then follow only the pointer words of
/// each marked object's descriptor (RFC-0006). Objects without a descriptor
/// fall back to the conservative word scan.
fn mark_reachable(heap: &mut GcHeap, roots: &[Vec<RootSlot>]) {
    let word = std::mem::size_of::<usize>();
    let mut worklist: Vec<usize> = Vec::new();
    for frame in roots {
        for slot in frame {
            let base = slot.address;
            if slot.map == GC_MAP_CONSERVATIVE || gc_map(slot.map).is_none() {
                // SAFETY: the code that registered the slot guarantees it is a
                // live, pointer-sized variable for as long as the frame exists.
                let value = unsafe { *(base as *const usize) };
                if value != 0 {
                    worklist.push(value);
                }
            } else if let Some(map) = gc_map(slot.map) {
                for index in 0..map.words() {
                    if !map.is_pointer_word(index) {
                        continue;
                    }
                    // SAFETY: the descriptor says this word is a live pointer.
                    let value = unsafe { *((base + index * word) as *const usize) };
                    if value != 0 {
                        worklist.push(value);
                    }
                }
            }
        }
    }
    while let Some(address) = worklist.pop() {
        let Some(index) = heap.object_index(address) else {
            continue;
        };
        if heap.marked[index] {
            continue;
        }
        heap.marked[index] = true;
        let base = heap.objects[index] as usize;
        let size = heap.sizes[index];
        let map_id = heap.maps[index];
        match gc_map(map_id) {
            Some(map) if map_id != GC_MAP_CONSERVATIVE => {
                let limit = map.words().min(size / word);
                for pointer_word in 0..limit {
                    if !map.is_pointer_word(pointer_word) {
                        continue;
                    }
                    // SAFETY: descriptor-marked word inside the allocation.
                    let value = unsafe { *((base + pointer_word * word) as *const usize) };
                    if value != 0 {
                        worklist.push(value);
                    }
                }
            }
            _ => {
                let mut offset = 0;
                while offset + word <= size {
                    // SAFETY: offset is within the allocation, word-aligned.
                    let value = unsafe { *((base + offset) as *const usize) };
                    if value != 0 {
                        worklist.push(value);
                    }
                    offset += word;
                }
            }
        }
    }
}

/// Mark a tracked object (by index) as reachable for the next GC cycle.
#[no_mangle]
pub extern "C" fn lo_gc_mark(idx: usize) {
    let mut heap = gc_heap().lock().unwrap();
    heap.mark(idx);
}

/// Number of objects currently tracked by the GC heap.
#[no_mangle]
pub extern "C" fn lo_gc_len() -> usize {
    let heap = gc_heap().lock().unwrap();
    heap.objects.len()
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

/// GC: mark-and-sweep (optional, MEM-050).
pub struct GcHeap {
    pub objects: Vec<*mut u8>,
    pub sizes: Vec<usize>,
    pub aligns: Vec<usize>,
    pub marked: Vec<bool>,
    pub maps: Vec<GcMapId>,
}

// SAFETY: the heap is only ever accessed while holding the GC_HEAP mutex,
// so its raw pointers are never touched concurrently. The pointed-to memory
// is owned and freed by the runtime itself.
unsafe impl Send for GcHeap {}

impl GcHeap {
    pub fn new() -> Self {
        GcHeap {
            objects: Vec::new(),
            sizes: Vec::new(),
            aligns: Vec::new(),
            marked: Vec::new(),
            maps: Vec::new(),
        }
    }

    /// Raw allocation tracked by this heap with a conservative descriptor.
    pub fn alloc(&mut self, size: usize, align: usize) -> *mut u8 {
        self.alloc_typed(size, align, GC_MAP_CONSERVATIVE)
    }

    /// Raw allocation tracked by this heap with an explicit descriptor.
    pub fn alloc_typed(&mut self, size: usize, align: usize, map: GcMapId) -> *mut u8 {
        let layout = Layout::from_size_align(size, align).unwrap_or_else(|_| {
            eprintln!("PANIC: invalid allocation layout");
            std::process::abort();
        });
        let ptr = unsafe { alloc::alloc(layout) };
        if ptr.is_null() {
            eprintln!("PANIC: out of memory");
            std::process::abort();
        }
        self.objects.push(ptr);
        self.sizes.push(size);
        self.aligns.push(align);
        self.marked.push(false);
        self.maps.push(map);
        ptr
    }

    pub fn mark(&mut self, idx: usize) {
        if idx < self.marked.len() {
            self.marked[idx] = true;
        }
    }

    /// Index of the tracked object containing `address` (base or interior).
    fn object_index(&self, address: usize) -> Option<usize> {
        self.objects.iter().enumerate().find_map(|(index, &object)| {
            let base = object as usize;
            (address >= base && address < base + self.sizes[index]).then_some(index)
        })
    }

    /// Free every unmarked object and clear marks. Frees memory directly:
    /// callers hold the global heap lock, so re-entering `lo_dealloc` would
    /// deadlock.
    pub fn sweep(&mut self) {
        let mut i = 0;
        while i < self.objects.len() {
            if !self.marked[i] {
                let layout = Layout::from_size_align(self.sizes[i], self.aligns[i])
                    .expect("tracked allocation has a valid layout");
                unsafe { alloc::dealloc(self.objects[i], layout) };
                self.objects.remove(i);
                self.sizes.remove(i);
                self.aligns.remove(i);
                self.marked.remove(i);
                self.maps.remove(i);
            } else {
                self.marked[i] = false;
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn gc_collect_frees_unmarked() {
        let _guard = gc_test_guard();
        unsafe {
            let p1 = lo_alloc(16, 8);
            let _p2 = lo_alloc(32, 8);
            assert_eq!(lo_gc_len(), 2);
            lo_gc_mark(0); // keep p1
            lo_gc_collect(); // frees p2
            assert_eq!(lo_gc_len(), 1);
            lo_dealloc(p1, 16, 8);
            assert_eq!(lo_gc_len(), 0);
        }
    }

    #[test]
    fn gc_collect_preserves_marked() {
        let _guard = gc_test_guard();
        unsafe {
            let p1 = lo_alloc(16, 8);
            let p2 = lo_alloc(32, 8);
            lo_gc_mark(0);
            lo_gc_mark(1);
            lo_gc_collect();
            assert_eq!(lo_gc_len(), 2);
            lo_dealloc(p1, 16, 8);
            lo_dealloc(p2, 32, 8);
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
        let id = register_gc_map(map.clone());
        assert_ne!(id, GC_MAP_CONSERVATIVE);
        assert_eq!(gc_map(id), Some(map));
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