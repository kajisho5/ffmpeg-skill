//! A value of the whole run, held by one at a time. A thread that asks for what it holds itself would wait
//! for ever: here it stops with both places named.

use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::{Mutex, MutexGuard};
use std::thread::ThreadId;

type Holder = Mutex<Option<(ThreadId, &'static Location<'static>)>>;

pub struct Shared<T> {
    value: Mutex<T>,
    holder: Holder,
}

pub struct Held<'a, T> {
    value: MutexGuard<'a, T>,
    holder: &'a Holder,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<T> Shared<T> {
    pub const fn new(value: T) -> Self {
        Shared {
            value: Mutex::new(value),
            holder: Mutex::new(None),
        }
    }

    #[track_caller]
    pub fn hold(&self) -> Held<'_, T> {
        let (me, here) = (std::thread::current().id(), Location::caller());
        let holder = *lock(&self.holder);
        if let Some((_, there)) = holder.filter(|(who, _)| *who == me) {
            panic!("{here} asks for what {there} still holds");
        }
        let value = lock(&self.value);
        *lock(&self.holder) = Some((me, here));
        Held {
            value,
            holder: &self.holder,
        }
    }
}

impl<T> Drop for Held<'_, T> {
    fn drop(&mut self) {
        *lock(self.holder) = None;
    }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Held<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_asks_twice_is_told_and_nobody_waits_for_ever() {
        let shared = Shared::new(1);
        *shared.hold() += 1;
        let twice = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let first = shared.hold();
            *shared.hold() += *first;
        }));
        assert!(twice.is_err());
        // and it is free again
        std::thread::scope(|s| {
            s.spawn(|| *shared.hold() += 1);
        });
        assert_eq!(*shared.hold(), 3);
    }
}
