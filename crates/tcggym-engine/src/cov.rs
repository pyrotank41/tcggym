//! Test-only coverage marks. In test builds `hit("name")` counts that a mechanic ran; in normal builds it
//! compiles to nothing. The milestone 6 coverage test requires every new mechanic to occur in random games.

#[cfg(test)]
thread_local! {
    pub(crate) static HITS: std::cell::RefCell<std::collections::BTreeMap<&'static str, usize>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

#[cfg(test)]
pub(crate) fn hit(name: &'static str) {
    HITS.with(|h| *h.borrow_mut().entry(name).or_insert(0) += 1);
}

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn hit(_name: &'static str) {}

#[cfg(test)]
pub(crate) fn take() -> std::collections::BTreeMap<&'static str, usize> {
    HITS.with(|h| std::mem::take(&mut *h.borrow_mut()))
}
