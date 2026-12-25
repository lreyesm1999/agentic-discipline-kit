//! Where a file operation can be made to fail or to kill the process, for tests only.
//!
//! Everything that arms a fault is compiled only into this crate's own unit-test binary
//! (`cfg(test)`). There is no feature, variable or setting for it: in a build used as a
//! dependency, debug or release, [`point`] is an empty function.

#[cfg(not(test))]
pub(crate) fn point() -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub(crate) use armed::{Fault, STOPPED, arm, disarm, point};

#[cfg(test)]
mod armed {
    use std::cell::RefCell;
    use std::io;

    pub(crate) enum Fault {
        /// Fail the operation with this number, once.
        Fail(usize),
        /// Fail that operation and all that follow, as if the disk were gone.
        FailFrom(usize),
        /// Say so and wait there, for another process to kill this one.
        Stop(usize),
        /// Interfere just before that operation.
        Meddle(usize, Box<dyn Fn()>),
    }

    /// What a stopped process prints.
    pub(crate) const STOPPED: &str = "stopped at the step";

    thread_local! {
        static ARMED: RefCell<(usize, Option<Fault>)> = const { RefCell::new((0, None)) };
    }

    /// Set a fault for this thread and count operations from zero.
    pub(crate) fn arm(fault: Fault) {
        ARMED.with(|armed| *armed.borrow_mut() = (0, Some(fault)));
    }

    /// Remove the fault. Returns how many operations there were since it was set.
    pub(crate) fn disarm() -> usize {
        ARMED.with(|armed| armed.replace((0, None)).0)
    }

    pub(crate) fn point() -> io::Result<()> {
        ARMED.with(|armed| {
            let (count, fault) = &mut *armed.borrow_mut();
            let now = *count;
            *count += 1;
            let failed = Err(io::Error::other("injected"));
            match fault {
                Some(Fault::Fail(at)) if now == *at => failed,
                Some(Fault::FailFrom(at)) if now >= *at => failed,
                Some(Fault::Stop(at)) if now == *at => {
                    println!("{STOPPED}");
                    loop {
                        std::thread::park();
                    }
                }
                Some(Fault::Meddle(at, act)) if now == *at => {
                    act();
                    Ok(())
                }
                _ => Ok(()),
            }
        })
    }
}
