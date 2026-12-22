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

/// Registered root frames: each frame holds the addresses of stack slots that
/// may contain heap pointers. Codegen pushes one frame per live scope.
static GC_ROOTS: OnceLock<Mutex<Vec<Vec<usize>>>> = OnceLock::new();

fn gc_roots() -> &'static Mutex<Vec<Vec<usize>>> {
    GC_ROOTS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Register `count` stack slots as GC roots. Each element of `slots` is the
/// address of a pointer-sized variable (a `void**` from C). Must be paired
/// with `lo_gc_root_pop`.
#[no_mangle]
pub extern "C" fn lo_gc_root_push(slots: *const usize, count: usize) {
    let frame = if count == 0 || slots.is_null() {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(slots, count) }.to_vec()
    };
    gc_roots().lock().unwrap().push(frame);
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

/// Heap allocation (Box<T> backend). Every allocation is tracked by the GC
/// heap so `lo_gc_collect` can sweep unreachable objects.
#[no_mangle]
pub unsafe fn lo_alloc(size: usize, align: usize) -> *mut u8 {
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

/// Conservative mark phase: seed the worklist with every pointer-sized value
/// found in a registered root slot, then scan each newly marked object's words
/// for further pointers. Interior pointers mark their containing object.
fn mark_reachable(heap: &mut GcHeap, roots: &[Vec<usize>]) {
    let mut worklist: Vec<usize> = Vec::new();
    for frame in roots {
        for &slot in frame {
            // SAFETY: the code that registered the slot guarantees it is a
            // live, pointer-sized variable for as long as the frame exists.
            let value = unsafe { *(slot as *const usize) };
            if value != 0 {
                worklist.push(value);
            }
        }
    }
    let word = std::mem::size_of::<usize>();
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
}

// SAFETY: the heap is only ever accessed while holding the GC_HEAP mutex,
// so its raw pointers are never touched concurrently. The pointed-to memory
// is owned and freed by the runtime itself.
unsafe impl Send for GcHeap {}

impl GcHeap {
    pub fn new() -> Self {
        GcHeap { objects: Vec::new(), sizes: Vec::new(), aligns: Vec::new(), marked: Vec::new() }
    }

    /// Raw allocation tracked by this heap. Equivalent to a tracked
    /// `lo_alloc` on the global heap; kept for direct use of a local heap.
    pub fn alloc(&mut self, size: usize, align: usize) -> *mut u8 {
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
}