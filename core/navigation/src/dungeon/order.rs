//! The orders RynthAi's .NET collections keep, so the patrol ports break ties as it does. A
//! `HashSet` or `Dictionary` walks its members in the order they were added, a member added after
//! a removal taking the slot the last removal freed. A `PriorityQueue` is a four-way heap whose
//! ties fall out of its sift order, and `List.Sort` is an introspective sort that is not stable.
//! A number written as text in a one-decimal or whole-number format rounds a tie away from zero.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::Hash;

/// Two doubles as `double.CompareTo` orders them, a not-a-number before every number.
#[must_use]
pub fn net_cmp(a: f64, b: f64) -> Ordering {
    if a < b {
        Ordering::Less
    } else if a > b {
        Ordering::Greater
    } else if a == b {
        Ordering::Equal
    } else if a.is_nan() {
        if b.is_nan() {
            Ordering::Equal
        } else {
            Ordering::Less
        }
    } else {
        Ordering::Greater
    }
}

/// A set walked as a .NET `HashSet<T>` walks it (`HashSet<T>`).
#[derive(Debug, Clone)]
pub struct NetSet<T> {
    slots: Vec<Option<T>>,
    // ORDER-OK: lookup only, the walk goes over `slots`.
    at: HashMap<T, usize>,
    free: Vec<usize>,
}

/// Two sets are the same when they walk the same items in the same order.
impl<T: PartialEq> PartialEq for NetSet<T> {
    fn eq(&self, other: &Self) -> bool {
        self.slots.iter().flatten().eq(other.slots.iter().flatten())
    }
}

impl<T> Default for NetSet<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            // ORDER-OK: lookup only.
            at: HashMap::new(),
            free: Vec::new(),
        }
    }
}

impl<T: Copy + Eq + Hash> NetSet<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `v`, false when it is in already (`Add`).
    pub fn insert(&mut self, v: T) -> bool {
        if self.at.contains_key(&v) {
            return false;
        }
        let slot = if let Some(s) = self.free.pop() {
            self.slots[s] = Some(v);
            s
        } else {
            self.slots.push(Some(v));
            self.slots.len() - 1
        };
        self.at.insert(v, slot);
        true
    }

    /// Takes `v` out, false when it was not in (`Remove`).
    pub fn remove(&mut self, v: &T) -> bool {
        let Some(slot) = self.at.remove(v) else {
            return false;
        };
        self.slots[slot] = None;
        self.free.push(slot);
        true
    }

    #[must_use]
    pub fn contains(&self, v: &T) -> bool {
        self.at.contains_key(v)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.at.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// The members in the set's own order.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.slots.iter().filter_map(|s| *s)
    }

    /// Whether every member of `other` is in this set (`IsSupersetOf`).
    pub fn is_superset_of(&self, other: impl IntoIterator<Item = T>) -> bool {
        other.into_iter().all(|v| self.contains(&v))
    }

    /// Whether any member of `other` is in this set (`Overlaps`).
    pub fn overlaps(&self, other: impl IntoIterator<Item = T>) -> bool {
        other.into_iter().any(|v| self.contains(&v))
    }
}

impl<T: Copy + Eq + Hash> FromIterator<T> for NetSet<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut s = Self::new();
        for v in iter {
            s.insert(v);
        }
        s
    }
}

/// A map walked in the order its keys were first added, as a .NET `Dictionary` walks one that
/// nothing was removed from (`Dictionary<K, V>`).
#[derive(Debug, Clone)]
pub struct NetMap<K, V> {
    keys: Vec<K>,
    // ORDER-OK: lookup only, the walk goes over `keys`.
    vals: HashMap<K, V>,
}

impl<K, V> Default for NetMap<K, V> {
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            // ORDER-OK: lookup only.
            vals: HashMap::new(),
        }
    }
}

impl<K: Copy + Eq + Hash, V> NetMap<K, V> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `k` to `v`, a new key going last.
    pub fn insert(&mut self, k: K, v: V) {
        if self.vals.insert(k, v).is_none() {
            self.keys.push(k);
        }
    }

    #[must_use]
    pub fn get(&self, k: &K) -> Option<&V> {
        self.vals.get(k)
    }

    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.vals.get_mut(k)
    }

    /// The value of `k`, made by `make` and added last when it is not there yet.
    pub fn get_or_insert_with(&mut self, k: K, make: impl FnOnce() -> V) -> &mut V {
        if !self.vals.contains_key(&k) {
            self.keys.push(k);
        }
        self.vals.entry(k).or_insert_with(make)
    }

    #[must_use]
    pub fn contains_key(&self, k: &K) -> bool {
        self.vals.contains_key(k)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The keys in the map's own order.
    pub fn keys(&self) -> impl Iterator<Item = K> + '_ {
        self.keys.iter().copied()
    }

    /// The entries in the map's own order.
    pub fn iter(&self) -> impl Iterator<Item = (K, &V)> + '_ {
        self.keys
            .iter()
            .filter_map(|k| self.vals.get(k).map(|v| (*k, v)))
    }
}

/// .NET's `PriorityQueue<T, double>`: a four-way min-heap, so that equal priorities come out in the
/// order its sifting leaves them (`PriorityQueue`).
#[derive(Debug, Clone)]
pub struct NetHeap<T> {
    nodes: Vec<(T, f64)>,
}

impl<T> Default for NetHeap<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

impl<T: Copy> NetHeap<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Adds `e` at `priority` (`Enqueue`).
    pub fn enqueue(&mut self, e: T, priority: f64) {
        let node = (e, priority);
        let mut i = self.nodes.len();
        self.nodes.push(node);
        while i > 0 {
            let parent = (i - 1) >> 2;
            if net_cmp(priority, self.nodes[parent].1) == Ordering::Less {
                self.nodes[i] = self.nodes[parent];
                i = parent;
            } else {
                break;
            }
        }
        self.nodes[i] = node;
    }

    /// The element of least priority, with it, taken out (`TryDequeue`).
    pub fn dequeue(&mut self) -> Option<(T, f64)> {
        let root = *self.nodes.first()?;
        let last = self.nodes.pop()?;
        if !self.nodes.is_empty() {
            self.move_down(last, 0);
        }
        Some(root)
    }

    fn move_down(&mut self, node: (T, f64), mut i: usize) {
        let size = self.nodes.len();
        loop {
            let first = (i << 2) + 1;
            if first >= size {
                break;
            }
            let mut min = first;
            for c in first + 1..(first + 4).min(size) {
                if net_cmp(self.nodes[c].1, self.nodes[min].1) == Ordering::Less {
                    min = c;
                }
            }
            if net_cmp(node.1, self.nodes[min].1) != Ordering::Greater {
                break;
            }
            self.nodes[i] = self.nodes[min];
            i = min;
        }
        self.nodes[i] = node;
    }
}

/// Sorts `v` as .NET's `List.Sort` with a comparison does, its introspective sort, which is not
/// stable: three elements are put in order by three swaps, up to 16 by an insertion sort, more by
/// partitions round a median of three, and a heap sort past the depth limit (`List.Sort`).
pub fn net_sort_by<T: Copy>(v: &mut [T], cmp: &impl Fn(&T, &T) -> Ordering) {
    if v.len() > 1 {
        let depth = 2 * (usize::BITS - v.len().leading_zeros());
        intro_sort(v, depth, cmp);
    }
}

fn swap_if_greater<T: Copy>(v: &mut [T], cmp: &impl Fn(&T, &T) -> Ordering, i: usize, j: usize) {
    if cmp(&v[i], &v[j]) == Ordering::Greater {
        v.swap(i, j);
    }
}

fn intro_sort<T: Copy>(v: &mut [T], mut depth: u32, cmp: &impl Fn(&T, &T) -> Ordering) {
    let mut size = v.len();
    while size > 1 {
        if size <= 16 {
            match size {
                2 => swap_if_greater(v, cmp, 0, 1),
                3 => {
                    swap_if_greater(v, cmp, 0, 1);
                    swap_if_greater(v, cmp, 0, 2);
                    swap_if_greater(v, cmp, 1, 2);
                }
                _ => insertion_sort(&mut v[..size], cmp),
            }
            return;
        }
        if depth == 0 {
            heap_sort(&mut v[..size], cmp);
            return;
        }
        depth -= 1;
        let p = pick_pivot_and_partition(&mut v[..size], cmp);
        intro_sort(&mut v[p + 1..size], depth, cmp);
        size = p;
    }
}

fn pick_pivot_and_partition<T: Copy>(v: &mut [T], cmp: &impl Fn(&T, &T) -> Ordering) -> usize {
    let hi = v.len() - 1;
    let middle = hi >> 1;
    swap_if_greater(v, cmp, 0, middle);
    swap_if_greater(v, cmp, 0, hi);
    swap_if_greater(v, cmp, middle, hi);
    let pivot = v[middle];
    v.swap(middle, hi - 1);
    let (mut left, mut right) = (0, hi - 1);
    while left < right {
        left += 1;
        while cmp(&v[left], &pivot) == Ordering::Less {
            left += 1;
        }
        right -= 1;
        while cmp(&pivot, &v[right]) == Ordering::Less {
            right -= 1;
        }
        if left >= right {
            break;
        }
        v.swap(left, right);
    }
    if left != hi - 1 {
        v.swap(left, hi - 1);
    }
    left
}

fn heap_sort<T: Copy>(v: &mut [T], cmp: &impl Fn(&T, &T) -> Ordering) {
    let n = v.len();
    for i in (1..=n >> 1).rev() {
        down_heap(v, i, n, cmp);
    }
    for i in (2..=n).rev() {
        v.swap(0, i - 1);
        down_heap(v, 1, i - 1, cmp);
    }
}

fn down_heap<T: Copy>(v: &mut [T], mut i: usize, n: usize, cmp: &impl Fn(&T, &T) -> Ordering) {
    let d = v[i - 1];
    while i <= n >> 1 {
        let mut child = 2 * i;
        if child < n && cmp(&v[child - 1], &v[child]) == Ordering::Less {
            child += 1;
        }
        if cmp(&d, &v[child - 1]) != Ordering::Less {
            break;
        }
        v[i - 1] = v[child - 1];
        i = child;
    }
    v[i - 1] = d;
}

fn insertion_sort<T: Copy>(v: &mut [T], cmp: &impl Fn(&T, &T) -> Ordering) {
    for i in 0..v.len() - 1 {
        let t = v[i + 1];
        let mut j = i + 1;
        while j > 0 && cmp(&t, &v[j - 1]) == Ordering::Less {
            v[j] = v[j - 1];
            j -= 1;
        }
        v[j] = t;
    }
}

/// `Math.IEEERemainder`: `x - y * n`, `n` the whole number nearest `x / y`, a tie to the even one.
#[must_use]
pub fn ieee_remainder(x: f64, y: f64) -> f64 {
    let regular = x % y;
    if regular.is_nan() {
        return f64::NAN;
    }
    if regular == 0.0 && x.is_sign_negative() {
        return -0.0;
    }
    let sign = if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    };
    let alternative = regular - y.abs() * sign;
    if alternative.abs() == regular.abs() {
        let division = x / y;
        let rounded = division.round_ties_even();
        return if rounded.abs() > division.abs() {
            alternative
        } else {
            regular
        };
    }
    if alternative.abs() < regular.abs() {
        alternative
    } else {
        regular
    }
}

/// `v` written with `d` decimals as .NET's `F` format writes it: the exact value rounded, a tie
/// away from zero.
#[must_use]
pub fn fixed(v: f64, d: usize) -> String {
    let p = i32::try_from(d).unwrap_or(0);
    let scaled = v * 2f64.powi(p + 1);
    let tie = v.is_finite() && scaled.fract() == 0.0 && (scaled % 2.0).abs() == 1.0;
    if !tie {
        return format!("{v:.d$}");
    }
    // The exact value ends in a 5 at decimal d + 1: one more in the last place kept.
    let up = (v.abs() * 10f64.powi(p)).floor() + 1.0;
    let digits = format!("{up:.0}");
    let digits = format!("{digits:0>w$}", w = d + 1);
    let (whole, frac) = digits.split_at(digits.len() - d);
    let sign = if v < 0.0 { "-" } else { "" };
    if d == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_walks_in_insertion_order_and_reuses_the_last_freed_slot() {
        let mut s: NetSet<u32> = [5, 3, 9, 1].into_iter().collect();
        assert!(s.remove(&3));
        assert!(s.remove(&9));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![5, 1]);
        s.insert(7);
        s.insert(8);
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![5, 8, 7, 1]);
    }

    #[test]
    fn the_heap_gives_the_least_first() {
        let mut h = NetHeap::new();
        for (i, p) in [5.0, 1.0, 3.0, 1.0, 4.0, 2.0, 0.5].iter().enumerate() {
            h.enqueue(i, *p);
        }
        let mut out = Vec::new();
        while let Some((_, p)) = h.dequeue() {
            out.push(p);
        }
        assert_eq!(out, vec![0.5, 1.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn three_equal_keys_are_not_kept_in_order() {
        // [B1, B2, A]: the swaps of three put B2 before B1, as .NET's sort does.
        let mut v = [(1, 'a'), (1, 'b'), (0, 'c')];
        net_sort_by(&mut v, &|x: &(i32, char), y: &(i32, char)| x.0.cmp(&y.0));
        assert_eq!(v, [(0, 'c'), (1, 'b'), (1, 'a')]);
        let mut long: Vec<i32> = (0..40).map(|i| (i * 17) % 23).collect();
        net_sort_by(&mut long, &|x: &i32, y: &i32| x.cmp(y));
        assert!(long.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn numbers_are_written_as_dotnet_writes_them() {
        assert_eq!(fixed(0.25, 1), "0.3");
        assert_eq!(fixed(0.15, 1), "0.1");
        assert_eq!(fixed(12.5, 0), "13");
        assert_eq!(fixed(-2.5, 0), "-3");
        assert_eq!(fixed(4.04, 1), "4.0");
        assert!(
            (ieee_remainder(3.0 * std::f64::consts::PI, 2.0 * std::f64::consts::PI)).abs() > 3.0
        );
        assert!((ieee_remainder(1.0, 2.0 * std::f64::consts::PI) - 1.0).abs() < 1e-12);
        assert!(
            (ieee_remainder(6.0, 2.0 * std::f64::consts::PI) - (6.0 - 2.0 * std::f64::consts::PI))
                .abs()
                < 1e-12
        );
    }
}
