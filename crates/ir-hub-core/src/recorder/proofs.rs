//! R1〜R5 の証明。どの長さの変化の列の後でも valid が成り立つことを帰納法で示し、R1〜R4 は、valid などの状態からでも示す
use super::*;

/// 記録できる数。小さくても、ちょうど入る長さと、超える長さの両方を調べられる
const N: usize = 3;

/// どの変化の列の後でも成り立つ条件。len は N を超えた後に頭打ちになるので、そのときの偶奇は問わない
fn valid(recorder: &Recorder<N>) -> bool {
    let len = recorder.len;
    let parity = match recorder.state {
        State::Idle => len == 0,
        State::Mark { .. } => len % 2 == 0 || len > N,
        State::Space { .. } => len % 2 == 1 || len > N,
    };
    parity && recorder.durations_us.iter().take(len).all(|&us| us >= 1)
}

fn any_valid() -> Recorder<N> {
    let state = match kani::any::<u8>() {
        0 => State::Idle,
        1 => State::Mark { since_us: kani::any() },
        _ => State::Space { since_us: kani::any() },
    };
    let recorder = Recorder { state, durations_us: kani::any(), len: kani::any() };
    kani::assume(valid(&recorder));
    recorder
}

fn any_level() -> Level {
    if kani::any() {
        Level::Mark
    } else {
        Level::Space
    }
}

fn is_signal(recording: Option<Recording<'_>>) -> bool {
    !matches!(recording, Some(Recording::Complete(us)) if us.len() % 2 == 0 || us.contains(&0))
}

#[kani::proof]
#[kani::unwind(5)]
fn r5_every_recording_is_a_signal() {
    assert!(valid(&Recorder::new()));
    let mut recorder = any_valid();
    if kani::any() {
        assert!(is_signal(recorder.edge(Edge { at_us: kani::any(), level: any_level() })));
    } else {
        assert!(is_signal(recorder.idle(kani::any())));
    }
    assert!(valid(&recorder));
}

#[kani::proof]
#[kani::unwind(13)]
fn r1_r2_r4_records_the_next_signal() {
    let mut recorder = any_valid();
    let start: u64 = kani::any();
    // 時刻の和があふれない範囲
    kani::assume(start < u64::MAX / 2);
    // 前の信号は終わっている
    kani::assume(match recorder.state {
        State::Idle => true,
        State::Mark { .. } => false,
        State::Space { since_us } => since_us <= start && start - since_us >= SIGNAL_END_US,
    });

    let durations_us: [u32; N + 2] = kani::any();
    let len: usize = kani::any();
    kani::assume(len % 2 == 1 && len <= N + 2);
    let mut at_us = start;
    let _ = recorder.edge(Edge { at_us, level: Level::Mark });
    for (i, &us) in durations_us.iter().take(len).enumerate() {
        let is_mark = i % 2 == 0;
        kani::assume(us >= 1 && (is_mark || u64::from(us) < SIGNAL_END_US));
        at_us += u64::from(us);
        assert!(recorder.edge(Edge { at_us, level: if is_mark { Level::Space } else { Level::Mark } }).is_none());
    }

    let (early, late): (u64, u64) = (kani::any(), kani::any());
    kani::assume(early < SIGNAL_END_US && late < u64::MAX / 4);
    assert!(recorder.idle(at_us + early).is_none());
    let end_us = at_us + SIGNAL_END_US + late;
    let recording = if kani::any() { recorder.idle(end_us) } else { recorder.edge(Edge { at_us: end_us, level: Level::Mark }) };
    if len <= N {
        assert!(recording == Some(Recording::Complete(&durations_us[..len])));
    } else {
        assert!(recording == Some(Recording::Overflow));
    }
}

#[kani::proof]
#[kani::unwind(13)]
fn r3_ignores_edges_to_the_same_level() {
    let mut recorder = any_valid();
    let (state, durations_us, len) = (recorder.state, recorder.durations_us, recorder.len);
    let level = match state {
        State::Idle | State::Space { .. } => Level::Space,
        State::Mark { .. } => Level::Mark,
    };
    assert!(recorder.edge(Edge { at_us: kani::any(), level }).is_none());
    assert!(recorder.state == state && recorder.durations_us == durations_us && recorder.len == len);
}
