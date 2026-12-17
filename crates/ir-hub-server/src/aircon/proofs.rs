//! M1 の証明。範囲の外の値も含む、すべての Run を調べる
use super::*;

fn any_mode() -> Mode {
    let at: usize = kani::any();
    kani::assume(at < Mode::ALL.len());
    Mode::ALL[at]
}

fn any_run() -> Run {
    let temperature = if kani::any() { Some(Celsius(kani::any())) } else { None };
    let fan = match kani::any::<u8>() {
        0 => None,
        1 => Some(Fan::Auto),
        _ => Some(Fan::Speed(kani::any())),
    };
    Run { mode: any_mode(), temperature, fan }
}

#[kani::proof]
#[kani::unwind(8)]
fn m1_sends_exactly_what_it_accepts() {
    let run = any_run();
    assert!(nocria_operation(&run).is_some() == Model::FujitsuArRld1j.accepts(&run));
}
