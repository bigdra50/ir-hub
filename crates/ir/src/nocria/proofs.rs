//! N2 と N3 の証明。すべての Run を調べる
use super::*;

fn any_setpoint<const MIN: u8>() -> Setpoint<MIN> {
    let setpoint = Setpoint::from_half_celsius(kani::any());
    kani::assume(setpoint.is_some());
    setpoint.unwrap()
}

fn any_fan() -> Fan {
    match kani::any::<u8>() {
        0 => Fan::Auto,
        1 => Fan::Speed1,
        2 => Fan::Speed2,
        3 => Fan::Speed3,
        _ => Fan::Speed4,
    }
}

fn any_operation() -> Operation {
    match kani::any::<u8>() {
        0 => Operation::Cool(any_setpoint(), any_fan()),
        1 => Operation::Heat(any_setpoint(), any_fan()),
        2 => Operation::Fan(any_fan()),
        3 => {
            let offset = AutoOffset::from_half_celsius(kani::any());
            kani::assume(offset.is_some());
            Operation::Auto(offset.unwrap(), any_fan())
        }
        _ => Operation::Dry(if kani::any() { Dry::Mild } else { Dry::Normal }, any_setpoint()),
    }
}

fn any_run() -> Run {
    let clock = Clock::new(kani::any(), kani::any());
    kani::assume(clock.is_some());
    Run { operation: any_operation(), clock: clock.unwrap() }
}

#[kani::proof]
#[kani::unwind(34)]
fn n2_sum_of_the_frame() {
    let Frame::Run(bytes) = Command::Run(any_run()).frame() else { unreachable!() };
    assert!(bytes[7..].iter().fold(0u32, |sum, &byte| sum + u32::from(byte)) % 256 == 0);
}

#[kani::proof]
#[kani::unwind(34)]
fn n3_different_runs_have_different_frames() {
    let (a, b) = (any_run(), any_run());
    kani::assume(a != b);
    assert!(a.bytes() != b.bytes());
}
