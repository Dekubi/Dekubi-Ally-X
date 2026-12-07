//! Upload copy lane: a COPY queue of its own that takes bytes from upload
//! memory (`crate::staging`) into buffers in the card's memory, ahead of a
//! host submission ([`Host::copy_send`]), and puts the host queue behind them
//! ([`Host::behind_copies`]). Separate from the relay's readback copy queue
//! and from `upq`, so an upload never waits on a readback's CPU wait.
//!
//! Ported from larp-amd `crates/larp-gpu/src/host.rs` `copy_send` /
//! `behind_copies` (GPL-3.0-or-later), heapfeed Stage 1; its caller
//! (`heapfeed::send`) lands in Stage 4.
use super::*;

/// A copy of `len` bytes from `offset` of upload buffer `from` to offset
/// `at` of buffer `to` in the card's memory.
pub(crate) struct CopyUp {
    pub(crate) to: ID3D12Resource,
    pub(crate) from: ID3D12Resource,
    pub(crate) offset: u64,
    pub(crate) at: u64,
    pub(crate) len: u64,
}

struct Lane {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    /// The last value signalled on `fence`, and the last the host queue was
    /// told to wait for.
    sent: u64,
    waited: u64,
    /// Copies went out since the last signal.
    unsignalled: bool,
    /// Lists by the submission they went ahead of: used again once it has finished.
    lists: Vec<(u64, ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
}

// SAFETY: D3D12 queues, fences, allocators and lists are used only under `LANE`.
unsafe impl Send for Lane {}

/// `None`: not made yet; `Some(None)`: the card gave no copy queue.
static LANE: Mutex<Option<Option<Lane>>> = Mutex::new(None);

fn make_lane(device: &ID3D12Device) -> Option<Lane> {
    // SAFETY: plain object creation on our device.
    let made = unsafe {
        (|| -> windows::core::Result<Lane> {
            Ok(Lane {
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_COPY,
                    ..Default::default()
                })?,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                sent: 0,
                waited: 0,
                unsignalled: false,
                lists: Vec::new(),
            })
        })()
    };
    made.inspect_err(|e| tracing::warn!(error = %e, "upload copy lane unavailable"))
        .ok()
}

/// `items` (destination, at, len) in order, as runs: a copy that shares a
/// byte of its destination with one already in the run begins the next run,
/// which the queue runs after it (each run is an `ExecuteCommandLists` of its
/// own). Empty copies are left out.
fn runs_of(items: &[(usize, u64, u64)]) -> Vec<Vec<usize>> {
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for (i, &(to, at, len)) in items.iter().enumerate() {
        if len == 0 {
            continue;
        }
        // shortcut: O(n^2) within a run, fine for tens of copies; port larp's
        // `copy_runs_core` (covered-copy drop, sorted spans) if heapfeed sends hundreds.
        let meets = current.iter().any(|&j| {
            let (t, a, l) = items[j];
            t == to && a < at.saturating_add(len) && at < a.saturating_add(l)
        });
        if meets {
            runs.push(std::mem::take(&mut current));
        }
        current.push(i);
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

impl Host {
    /// Ahead of submission `number`: `copies` go to the copy queue in the
    /// order given. What they read and write is the caller's to keep until
    /// `number` has finished.
    pub(crate) fn copy_send(&self, number: u64, copies: &[CopyUp]) {
        let items: Vec<_> = copies
            .iter()
            .map(|c| (c.to.as_raw() as usize, c.at, c.len))
            .collect();
        let runs = runs_of(&items);
        if runs.is_empty() {
            return;
        }
        let mut guard = LANE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(lane) = guard
            .get_or_insert_with(|| make_lane(&self.device))
            .as_mut()
        else {
            fail(format_args!(
                "copies asked of a copy queue the card did not give"
            ));
        };
        let finished = submissions().1;
        for run in runs {
            let reused = lane.lists.iter().position(|(n, ..)| *n <= finished);
            // SAFETY: a reused list's submission has finished; the buffers live
            // until `number` finishes (the caller's).
            let sent = unsafe {
                (|| -> windows::core::Result<_> {
                    let (allocator, list) = match reused {
                        Some(i) => {
                            let (_, allocator, list) = lane.lists.swap_remove(i);
                            allocator.Reset()?;
                            list.Reset(&allocator, None)?;
                            (allocator, list)
                        }
                        None => {
                            let allocator: ID3D12CommandAllocator = self
                                .device
                                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY)?;
                            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(
                                0,
                                D3D12_COMMAND_LIST_TYPE_COPY,
                                &allocator,
                                None,
                            )?;
                            (allocator, list)
                        }
                    };
                    for &i in &run {
                        let c = &copies[i];
                        list.CopyBufferRegion(&c.to, c.at, &c.from, c.offset, c.len);
                    }
                    list.Close()?;
                    lane.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
                    Ok((allocator, list))
                })()
            };
            match sent {
                Ok((allocator, list)) => lane.lists.push((number, allocator, list)),
                Err(e) => fail(format_args!(
                    "copies could not be sent on the copy queue ({e})"
                )),
            }
            lane.unsignalled = true;
        }
    }

    /// The host queue runs nothing sent to it from here on before the copy
    /// queue has run everything sent to it so far ([`Host::copy_send`]).
    pub(crate) fn behind_copies(&self) {
        let mut guard = LANE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(Some(lane)) = guard.as_mut() else {
            return;
        };
        if lane.unsignalled {
            lane.sent += 1;
            // SAFETY: our queue and its fence.
            if let Err(e) = unsafe { lane.queue.Signal(&lane.fence, lane.sent) } {
                fail(format_args!(
                    "the copy queue's fence could not be signalled ({e})"
                ));
            }
            lane.unsignalled = false;
        }
        if lane.sent <= lane.waited {
            return;
        }
        lane.waited = lane.sent;
        // SAFETY: a plain query; then our host queue waits on a value whose
        // signal is on the copy queue.
        unsafe {
            if lane.fence.GetCompletedValue() >= lane.sent {
                return;
            }
            if let Err(e) = self.queue().Wait(&lane.fence, lane.sent) {
                fail(format_args!(
                    "the host queue could not be told to wait for the copy queue ({e})"
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::runs_of;

    #[test]
    fn overlapping_copies_to_one_buffer_split_runs() {
        // disjoint, other buffer, touching (no shared byte): one run
        assert_eq!(
            runs_of(&[(1, 0, 16), (2, 0, 16), (1, 16, 16)]),
            vec![vec![0, 1, 2]]
        );
        // a shared byte begins the next run; empty copies are left out
        assert_eq!(
            runs_of(&[(1, 0, 16), (1, 8, 0), (1, 15, 4), (1, 64, 4)]),
            vec![vec![0], vec![2, 3]]
        );
        assert!(runs_of(&[(1, 0, 0)]).is_empty());
    }
}
