//! High resolution wheel input.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    static WHEEL_REST: Cell<(i32, i32)> = const { Cell::new((NONE, 0)) }; // see wheel_steps
}

/// Whole notches (up is positive) a wheel message completes. A touchpad or a free-spinning wheel sends many messages of less
/// than a notch each: `rest` keeps what is left over, until the wheel turns back or starts on the other target
/// (the Task View button, an app's button, or NONE: the volume).
fn wheel_steps(rest: &mut (i32, i32), target: i32, delta: i32) -> i32 {
    if rest.0 != target || rest.1.signum() * delta < 0 {
        *rest = (target, 0);
    }
    let sum = rest.1 + delta;
    rest.1 = sum % WHEEL_DELTA as i32;
    sum / WHEEL_DELTA as i32
}

/// `wheel_steps` of a WM_MOUSEWHEEL, for the bars on the other monitors too.
pub(super) fn wheel_notches(target: i32, wp: WPARAM) -> i32 {
    let mut rest = WHEEL_REST.get();
    let steps = wheel_steps(&mut rest, target, (wp >> 16) as i16 as i32);
    WHEEL_REST.set(rest);
    steps
}
