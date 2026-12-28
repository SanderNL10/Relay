//! Multi-Spot: decides which saved spot is clicked next.

use relay_plugin_sdk::{relay_plugin, MultiSpotService};

unsafe extern "C" fn plan(orders: *const u32, len: usize, out: *mut usize) {
    if len == 0 {
        return;
    }
    let orders = std::slice::from_raw_parts(orders, len);
    let out = std::slice::from_raw_parts_mut(out, len);
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = i;
    }
    // Stable, so spots that share a number keep the order they were placed in.
    out.sort_by_key(|&i| orders[i]);
}

unsafe extern "C" fn next(len: usize, cursor: *mut usize) -> usize {
    let at = *cursor % len.max(1);
    *cursor = (at + 1) % len.max(1);
    at
}

relay_plugin! {
    id: "multi_spot",
    name: "Multi-Spot",
    description: "Click multiple saved screen spots in sequence.",
    service: MultiSpotService = MultiSpotService { plan, next },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_by_order_and_cycles() {
        let orders = [3u32, 1, 2, 1];
        let mut out = [0usize; 4];
        unsafe { plan(orders.as_ptr(), 4, out.as_mut_ptr()) };
        assert_eq!(out, [1, 3, 2, 0]);

        let mut cursor = 0;
        let seq: Vec<usize> = (0..5).map(|_| unsafe { next(4, &mut cursor) }).collect();
        assert_eq!(seq, [0, 1, 2, 3, 0]);
        assert_eq!(unsafe { next(0, &mut cursor) }, 0);
    }
}
