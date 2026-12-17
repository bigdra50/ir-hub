//! L3、G1、G2 の証明と、SendReader がどのバイト列でも、送れる信号だけを返すことの証明
use super::*;

const N: usize = 3;

/// どのバイト列の後でも成り立つ条件
fn valid(reader: &SendReader<N>) -> bool {
    let state = match reader.state {
        State::Prefix { matched } => matched < PREFIX.len() && reader.len == 0,
        State::Integer { value } => (1..=MAX_SEND_US).contains(&value),
        State::Separator | State::CarriageReturn | State::Invalid => true,
    };
    state && reader.len <= N && reader.durations_us.iter().take(reader.len).all(|us| (1..=MAX_SEND_US).contains(us))
}

fn any_valid() -> SendReader<N> {
    let state = match kani::any::<u8>() {
        0 => State::Prefix { matched: kani::any() },
        1 => State::Separator,
        2 => State::Integer { value: kani::any() },
        3 => State::CarriageReturn,
        _ => State::Invalid,
    };
    let reader = SendReader { state, durations_us: kani::any(), len: kani::any() };
    kani::assume(valid(&reader));
    reader
}

#[kani::proof]
#[kani::unwind(5)]
fn l3_every_line_is_a_signal_or_an_error() {
    assert!(valid(&SendReader::new()));
    let mut reader = any_valid();
    let byte: u8 = kani::any();
    let line = reader.push(byte);
    assert!(line.is_some() == (byte == b'\n'));
    if let Some(Ok(us)) = line {
        assert!(us.len() % 2 == 1 && us.len() <= N && us.iter().all(|us| (1..=MAX_SEND_US).contains(us)));
    }
    assert!(valid(&reader));
    // valid と合わせると、行の終わりの後は、どの行の後でも最初と同じ状態になる
    assert!(byte != b'\n' || matches!(reader.state, State::Prefix { matched: 0 }));
}

#[kani::proof]
#[kani::unwind(5)]
fn g1_g2_segments_join_into_the_durations() {
    let durations_us: [u16; 2] = kani::any();
    kani::assume(durations_us.iter().all(|us| (1..=MAX_SEND_US).contains(us)));
    let mut sums = [0u16; 2];
    let mut count = 0;
    for Segment { level, us } in segments(&durations_us) {
        assert!((1..=MAX_SEGMENT_US).contains(&us));
        let at = usize::from(level == Level::Space);
        // マークの区間は、スペースの区間より先に並ぶ
        assert!(at == 1 || sums[1] == 0);
        sums[at] += us;
        count += 1;
    }
    assert!(sums == durations_us && count <= 4);
}
