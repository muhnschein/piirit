//! `common::Plan`, which every Qt test's steps run on. Step waits counted from end of one before,
//! not from start: an overrunning step can't pull next in right behind it. `until` stops at first
//! done; only last try told it is last.

#![allow(clippy::expect_used)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

mod common;

#[test]
fn a_step_that_runs_long_still_gives_the_next_its_whole_wait() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");

    let engine = common::engine();
    let engine_handle = engine.handle();
    let ended = Rc::new(RefCell::new(None::<Instant>));
    let gap = Rc::new(RefCell::new(None::<Duration>));
    let done_at = Rc::new(RefCell::new(Vec::new()));
    let never_done = Rc::new(RefCell::new(Vec::new()));

    let mut plan = common::Plan::default();

    // Overruns its own wait and next one's: from-start times would run next at once.
    let mark = Rc::clone(&ended);
    plan.after(0, move || {
        #[allow(clippy::disallowed_methods)] // The overrun under test.
        std::thread::sleep(Duration::from_millis(1500));
        *mark.borrow_mut() = Some(Instant::now());
    });

    let (mark, measured) = (ended, Rc::clone(&gap));
    plan.after(1, move || {
        *measured.borrow_mut() = mark.borrow().map(|at| at.elapsed());
    });

    // Done on third try: two more never asked.
    let (seen, mut asked) = (Rc::clone(&done_at), 0);
    plan.until(0, 5, move |last| {
        seen.borrow_mut().push(last);
        asked += 1;
        asked == 3
    });

    // Never done: every try, last one told so; then plan goes on.
    let seen = Rc::clone(&never_done);
    plan.until(0, 3, move |last| {
        seen.borrow_mut().push(last);
        false
    });

    plan.after(0, move || {
        engine_handle.quit();
    });

    plan.run();
    engine.exec();

    // Lower bound only: load makes gap longer, never shorter. Qt's coarse timers may fire up to 5%
    // early.
    let gap = gap
        .borrow()
        .expect("the step after the long one did not run");
    assert!(
        gap >= Duration::from_millis(900),
        "next step ran {gap:?} after the long one ended, not its whole second"
    );
    assert_eq!(
        *done_at.borrow(),
        [false, false, false],
        "a poll did not stop at its first done"
    );
    assert_eq!(
        *never_done.borrow(),
        [false, false, true],
        "a poll that never got done was not asked each try, last one told so"
    );
}
