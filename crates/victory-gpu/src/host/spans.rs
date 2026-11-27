//! Diagnostics: how long the card itself works on our submissions, by its own
//! timestamps (`VICTORY_CARD_SPANS=1`). The clock of the frame line
//! (`card_clock_line`) counts from the call that sends a submission to the
//! moment a thread of ours wakes behind its last signal: the time the system
//! takes to hand a submission to the card and to report it done is in it, 40
//! times a frame. Here two lists made once, of nothing but a timestamp, stand
//! around each submission.

use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Host;

/// Query/list pairs kept in the ring; reuse is guarded by their actual fence.
const SPANS: usize = 512;

/// The stamps of one queue's submissions.
pub(super) struct Spans {
    _allocator: ID3D12CommandAllocator,
    _heap: ID3D12QueryHeap,
    _back: ID3D12Resource,
    /// The mapped results, two a submission.
    data: usize,
    lists: Vec<ID3D12CommandList>,
    ticks_per_ms: f64,
    next: usize,
    /// Last submission fence using each query/list/readback pair; 0 is unused.
    last_fence: [u64; SPANS],
    sums: Sums,
}

// SAFETY: free-threaded objects and a mapping only read behind a lock.
unsafe impl Send for Spans {}

/// What the stamps read so far add up to.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Sums {
    /// Submissions, ticks the card worked on them, ticks between them.
    count: u64,
    busy: u64,
    between: u64,
    /// Ticks of the longest one, and the last one's end.
    longest: u64,
    last: u64,
    /// Sampling attempts skipped instead of waiting for a slot or lost device.
    skipped: u64,
}

/// Whether a slot has an earlier result that must be read before reuse.
#[derive(Debug, PartialEq, Eq)]
enum SlotRead {
    Unused,
    Completed,
}

/// Reserves a slot without waiting. The existing queue signal for `target`
/// must follow the lists using it. A failed reservation leaves its old fence
/// intact, so a later attempt cannot mistake pending results for an unused slot.
fn reserve_slot(last_fence: &mut u64, completed: u64, target: u64) -> Option<SlotRead> {
    if completed == u64::MAX || target == 0 || target == u64::MAX || (*last_fence != 0 && completed < *last_fence) {
        return None;
    }
    let read = if *last_fence == 0 { SlotRead::Unused } else { SlotRead::Completed };
    *last_fence = target;
    Some(read)
}

impl Sums {
    /// A submission that ran from `start` to `end` (card ticks), after those
    /// before it. The start's stamp may be of before the last one's end: the
    /// part before that end is the last one's.
    fn add(&mut self, start: u64, end: u64) {
        if start == 0 || end < start {
            return;
        }
        let start = start.max(self.last);
        let took = end.saturating_sub(start);
        if self.last != 0 {
            self.between += start - self.last;
        }
        self.count += 1;
        self.busy += took;
        self.longest = self.longest.max(took);
        self.last = end.max(self.last);
    }
}

/// `VICTORY_CARD_SPANS`: 0 (off), 1 (around submissions), 2 (between lists:
/// the card's time by kind of list, without `VICTORY_GPU_TIMING`'s waits).
fn mode() -> u8 {
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("VICTORY_CARD_SPANS").as_deref() {
        Ok("1") => 1,
        Ok("2") => 2,
        _ => 0,
    })
}

fn on() -> bool {
    mode() != 0
}

static SPANS_MADE: Mutex<Option<Option<Spans>>> = Mutex::new(None);

/// Stamps between lists before the first are read and used again (some
/// ten frames of them).
const EACH: usize = 4096;

/// The kinds of list stamped between, for the line.
const KINDS: [&str; 6] = ["preludes", "title lists", "our steps", "compares", "others", "syncs of copies"];

/// The kind of the list that brings copies in the card's memory up to date
/// (`card_before`'s own sending).
pub(super) const SYNC: u8 = 5;

/// The kinds of the other lists of a submission.
pub(super) const PRELUDE: u8 = 0;
pub(super) const TITLE: u8 = 1;
pub(super) const COMPARE: u8 = 3;
pub(super) const OTHER: u8 = 4;

/// What the stamps between lists add up to.
struct Tally {
    /// By stamp: the kind of the list that ran between the stamp before it
    /// and this one (none: the first of a sending).
    kinds: Vec<Option<u8>>,
    /// What the stamp read before held.
    last: u64,
    /// By kind: lists, ticks.
    sums: [(u64, u64); 6],
}

impl Tally {
    /// Stamp `i` held `held` (read in the order they were sent); it is used
    /// again behind a list of `kind`.
    fn read(&mut self, i: usize, held: u64, kind: Option<u8>) {
        if let Some(k) = self.kinds[i]
            && self.last != 0
            && held >= self.last
        {
            let sum = &mut self.sums[usize::from(k)];
            sum.0 += 1;
            sum.1 += held - self.last;
        }
        self.last = held;
        self.kinds[i] = kind;
    }
}

/// The stamps that go between lists.
struct Each {
    _kept: (ID3D12CommandAllocator, ID3D12QueryHeap, ID3D12Resource),
    data: usize,
    lists: Vec<ID3D12CommandList>,
    ticks_per_ms: f64,
    next: usize,
    tally: Tally,
}

// SAFETY: free-threaded objects and a mapping only read behind a lock.
unsafe impl Send for Each {}

static EACH_MADE: Mutex<Option<Option<Each>>> = Mutex::new(None);

impl Host {
    /// The lists that go in front of and behind a submission about to be
    /// sent to the drawing queue, if stamps are asked for. The caller holds
    /// the submission lock and has reserved `target` on this host's fence;
    /// its signal follows the returned lists in the existing submission.
    pub(super) fn span_lists(&self, target: u64) -> Option<[ID3D12CommandList; 2]> {
        if mode() != 1 {
            return None;
        }
        let mut made = SPANS_MADE.lock().unwrap_or_else(|e| e.into_inner());
        let spans = made
            .get_or_insert_with(|| {
                self.make_spans()
                    .inspect_err(|e| tracing::warn!(error = %e, "no stamps around submissions"))
                    .ok()
            })
            .as_mut()?;
        let i = spans.next;
        // SAFETY: a plain query of the fence that follows this ring's lists.
        let completed = unsafe { self.fence.GetCompletedValue() };
        let Some(read) = reserve_slot(&mut spans.last_fence[i], completed, target) else {
            spans.sums.skipped += 1;
            return None;
        };
        if read == SlotRead::Completed {
            // SAFETY: both results are inside the mapping, and the recorded
            // submission fence proves their resolves and earlier list use
            // completed. No new use can be enqueued until this call returns
            // under the submission lock. An unused slot is never read, and
            // the CPU never writes the readback buffer.
            let (start, end) = unsafe {
                let at = (spans.data as *const u64).add(2 * i);
                (at.read_volatile(), at.add(1).read_volatile())
            };
            spans.sums.add(start, end);
        }
        spans.next = (i + 1) % SPANS;
        Some([spans.lists[2 * i].clone(), spans.lists[2 * i + 1].clone()])
    }

    /// `lists`, about to go to the drawing queue in one call, with a stamp
    /// ahead of the first and behind each, if `VICTORY_CARD_SPANS=2`.
    /// `kind(j)` is the kind of `lists[j]`.
    pub(super) fn stamp_each(
        &self,
        lists: &[Option<ID3D12CommandList>],
        kind: impl Fn(usize) -> u8,
    ) -> Option<Vec<Option<ID3D12CommandList>>> {
        if mode() != 2 {
            return None;
        }
        let mut made = EACH_MADE.lock().unwrap_or_else(|e| e.into_inner());
        let each = made
            .get_or_insert_with(|| {
                self.stamp_set(EACH)
                    .map(|(kept, data, lists, ticks_per_ms)| Each {
                        _kept: kept,
                        data,
                        lists,
                        ticks_per_ms,
                        next: 0,
                        tally: Tally { kinds: vec![None; EACH], last: 0, sums: [(0, 0); 6] },
                    })
                    .inspect_err(|e| tracing::warn!(error = %e, "no stamps between lists"))
                    .ok()
            })
            .as_mut()?;
        let mut take = |kind: Option<u8>| {
            let i = each.next;
            each.next = (i + 1) % EACH;
            // What it held, of some ten frames ago: long done.
            // SAFETY: inside the mapping; written by the card at whole words.
            let held = unsafe {
                let at = (each.data as *mut u64).add(i);
                let held = at.read_volatile();
                at.write_volatile(0);
                held
            };
            each.tally.read(i, held, kind);
            Some(each.lists[i].clone())
        };
        let mut out = Vec::with_capacity(2 * lists.len() + 1);
        out.push(take(None));
        for (j, list) in lists.iter().enumerate() {
            out.push(list.clone());
            out.push(take(Some(kind(j))));
        }
        Some(out)
    }

    fn make_spans(&self) -> windows::core::Result<Spans> {
        let ((allocator, heap, back), data, lists, ticks_per_ms) = self.stamp_set(2 * SPANS)?;
        Ok(Spans {
            _allocator: allocator,
            _heap: heap,
            _back: back,
            data,
            lists,
            ticks_per_ms,
            next: 0,
            last_fence: [0; SPANS],
            sums: Sums::default(),
        })
    }

    /// `count` lists, each a timestamp of its own written to its place in a
    /// mapped (zeroed) buffer; and the card's ticks a millisecond.
    #[allow(clippy::type_complexity)]
    fn stamp_set(
        &self,
        count: usize,
    ) -> windows::core::Result<((ID3D12CommandAllocator, ID3D12QueryHeap, ID3D12Resource), usize, Vec<ID3D12CommandList>, f64)>
    {
        let device = &self.device;
        // SAFETY: plain object creation; lists of one allocator recorded one
        // after the other.
        unsafe {
            let mut heap: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: count as u32,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
            let heap = heap.ok_or_else(windows::core::Error::empty)?;
            let back = self.read_back_buffer(8 * count as u64).ok_or_else(windows::core::Error::empty)?;
            let mut data = std::ptr::null_mut();
            back.Map(0, None, Some(&mut data))?;
            std::ptr::write_bytes(data.cast::<u8>(), 0, 8 * count);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let mut lists = Vec::with_capacity(count);
            for i in 0..count as u32 {
                let list: ID3D12GraphicsCommandList =
                    device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i);
                list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i, 1, &back, u64::from(i) * 8);
                list.Close()?;
                lists.push(list.cast()?);
            }
            let ticks_per_ms = self.queue.GetTimestampFrequency()? as f64 / 1000.0;
            Ok(((allocator, heap, back), data as usize, lists, ticks_per_ms))
        }
    }
}

/// The GPU timestamps the title was given since the last frame-rate line:
/// how many, how often a later one was 1 ms or more after the one before
/// (written with another submission), and where the first few lie.
static STAMPED: Mutex<(u64, u64, u64, Vec<usize>)> = Mutex::new((0, 0, 0, Vec::new()));

/// The title's GPU timestamp at `at` was given the value `now` (ticks of 10
/// ns).
pub(crate) fn stamped(at: usize, now: u64) {
    if !on() {
        return;
    }
    let mut s = STAMPED.lock().unwrap_or_else(|e| e.into_inner());
    s.0 += 1;
    s.1 += u64::from(now.saturating_sub(s.2) > 100_000);
    s.2 = now;
    if s.3.len() < 64 && !s.3.contains(&at) {
        s.3.push(at);
        tracing::info!(address = format_args!("{at:#x}"), now, "a GPU timestamp of the title");
    }
}

/// The viewports' sizes seen (each said once): whether the title draws its
/// scene at sizes of its choice.
pub(crate) fn viewport(width: u32, height: u32) {
    if !on() || width < 1024 || height < 576 {
        return;
    }
    static SEEN: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() < 200 && !seen.contains(&(width, height)) {
        seen.push((width, height));
        tracing::info!(width, height, "a viewport of the title");
    }
}

/// For the frame-rate line: what the stamps read since the last one say, per
/// frame (they are of some [`SPANS`] submissions ago). This divides completed
/// older samples by the current meter's frame count: a steady-scene average,
/// not completed per-frame durations. Brackets include title lists, preludes,
/// comparisons and present copies. Upload/rehash and fetch lists outside the
/// brackets can run between samples, so that interval is not all GPU idle time.
pub(super) fn line(frames: f64) {
    {
        let mut s = STAMPED.lock().unwrap_or_else(|e| e.into_inner());
        if s.0 > 0 {
            tracing::info!(
                "GPU timestamps the title asked for per frame: {:.1}, in {:.1} groups written at one time",
                s.0 as f64 / frames,
                s.1 as f64 / frames
            );
        }
        (s.0, s.1) = (0, 0);
    }
    if let Some(Some(each)) = EACH_MADE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let sums = std::mem::take(&mut each.tally.sums);
        let ms = |ticks: u64| ticks as f64 / each.ticks_per_ms / frames;
        let parts: Vec<String> = KINDS
            .iter()
            .zip(sums)
            .filter(|(_, (n, _))| *n > 0)
            .map(|(name, (n, ticks))| format!("{name} {:.1} ms in {:.1} lists", ms(ticks), n as f64 / frames))
            .collect();
        let all: u64 = sums.iter().map(|s| s.1).sum();
        tracing::info!("the card's own stamps between lists per frame: {:.1} ms in all; {}", ms(all), parts.join(", "));
    }
    let mut made = SPANS_MADE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(spans)) = made.as_mut() else {
        return;
    };
    let last = spans.sums.last;
    let s = std::mem::replace(&mut spans.sums, Sums { last, ..Sums::default() });
    let ms = |ticks: u64| ticks as f64 / spans.ticks_per_ms / frames;
    tracing::info!(
        "the card's own stamps per frame: {:.1} submissions, working inside their brackets {:.1} ms, \
         between brackets {:.1} ms (includes unmeasured helpers and idle), the longest {:.1} ms, {:.1} samples skipped",
        s.count as f64 / frames,
        ms(s.busy),
        ms(s.between),
        s.longest as f64 / spans.ticks_per_ms,
        s.skipped as f64 / frames
    );
}

#[cfg(test)]
mod tests {
    use super::{SlotRead, Sums, Tally, reserve_slot};

    #[test]
    fn unused_timestamp_slot_is_reserved_without_reading_a_result() {
        let mut last = 0;
        assert_eq!(reserve_slot(&mut last, 0, 10), Some(SlotRead::Unused));
        assert_eq!(last, 10);
    }

    #[test]
    fn pending_timestamp_slot_keeps_its_fence_until_completion() {
        let mut last = 10;
        for completed in [0, 8, 9] {
            assert_eq!(reserve_slot(&mut last, completed, 11), None);
            assert_eq!(last, 10);
        }
        // Exactly the old fence suffices; the new execution is pending again.
        assert_eq!(reserve_slot(&mut last, 10, 11), Some(SlotRead::Completed));
        assert_eq!(last, 11);
        assert_eq!(reserve_slot(&mut last, 10, 12), None);
        assert_eq!(last, 11);
        assert_eq!(reserve_slot(&mut last, 15, 16), Some(SlotRead::Completed));
        assert_eq!(last, 16);
    }

    #[test]
    fn device_loss_never_authorizes_timestamp_slot_access() {
        for mut last in [0, 10, u64::MAX] {
            let before = last;
            assert_eq!(reserve_slot(&mut last, u64::MAX, 11), None);
            assert_eq!(last, before);
        }
    }

    #[test]
    fn timestamp_slot_requires_a_real_reserved_target() {
        for mut last in [0, 10] {
            for target in [0, u64::MAX] {
                let before = last;
                assert_eq!(reserve_slot(&mut last, 10, target), None);
                assert_eq!(last, before);
            }
        }
    }

    #[test]
    fn stamps_between_lists_go_to_the_list_before_them() {
        let mut t = Tally { kinds: vec![None; 4], last: 0, sums: [(0, 0); 6] };
        // First round: nothing written before, the kinds are noted.
        for (i, k) in [None, Some(0), Some(1), None].into_iter().enumerate() {
            t.read(i, 0, k);
        }
        assert_eq!(t.sums, [(0, 0); 6]);
        // The card wrote 100 (first of a sending), 130 (prelude), 180
        // (title), 500 (first of the next sending: no kind, not counted).
        for (i, held) in [100, 130, 180, 500].into_iter().enumerate() {
            t.read(i, held, None);
        }
        assert_eq!(t.sums[0], (1, 30));
        assert_eq!(t.sums[1], (1, 50));
        assert_eq!(t.sums.iter().map(|s| s.0).sum::<u64>(), 2);
        // Never written: not counted, and the next one is not either.
        t.kinds[0] = Some(3);
        t.kinds[1] = Some(3);
        t.last = 0;
        t.read(0, 0, None);
        t.read(1, 900, None);
        assert_eq!(t.sums[3], (0, 0));
    }

    #[test]
    fn submissions_add_up_without_counting_anything_twice() {
        let mut s = Sums::default();
        s.add(100, 150);
        s.add(140, 200); // began before the last one ended
        s.add(260, 270);
        assert_eq!((s.count, s.busy, s.between, s.longest, s.last), (3, 110, 60, 50, 270));
        // Never written, or nonsense: nothing.
        s.add(0, 0);
        s.add(300, 290);
        assert_eq!(s.count, 3);
        // Whole inside the last one.
        s.add(265, 268);
        assert_eq!((s.count, s.busy, s.between), (4, 110, 60));
    }
}
