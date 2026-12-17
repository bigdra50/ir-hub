//! 型の不変条件（S1、T1〜T3、M1）と、性質の具体例
use ir::*;

/// 日本の家電に多い形（T = 425 µs、リーダー 8T と 4T、0 は 1T、1 は 3T）
const AEHA: TimingSpec = TimingSpec { leader_mark_us: 3400, leader_space_us: 1700, bit_mark_us: 425, zero_space_us: 425, one_space_us: 1275, gap_us: Some(10_000) };

fn aeha() -> Timing {
    Timing::new(AEHA).unwrap()
}

fn signal(us: &[u32]) -> Signal {
    Signal::new(us.to_vec()).unwrap()
}

fn message(frames: &[&[u8]]) -> Message {
    Message::new(frames.iter().map(|bytes| from_bytes(bytes, BitOrder::LsbFirst)).collect()).unwrap()
}

#[test]
fn s1_signal_invariants() {
    assert_eq!(Signal::new(vec![]), Err(SignalError::Empty));
    assert_eq!(Signal::new(vec![400, 400]), Err(SignalError::EndsWithSpace { len: 2 }));
    assert_eq!(Signal::new(vec![400, 0, 400]), Err(SignalError::ZeroDuration { index: 1 }));
    assert_eq!(Signal::new(vec![400]).unwrap().durations_us(), &[400]);
}

#[test]
fn t1_zero_values() {
    assert_eq!(Timing::new(TimingSpec { leader_mark_us: 0, ..AEHA }), Err(TimingError::Zero("leader_mark_us")));
    assert_eq!(Timing::new(TimingSpec { leader_space_us: 0, ..AEHA }), Err(TimingError::Zero("leader_space_us")));
    assert_eq!(Timing::new(TimingSpec { bit_mark_us: 0, ..AEHA }), Err(TimingError::Zero("bit_mark_us")));
    assert_eq!(Timing::new(TimingSpec { zero_space_us: 0, ..AEHA }), Err(TimingError::Zero("zero_space_us")));
    assert_eq!(Timing::new(TimingSpec { one_space_us: 0, ..AEHA }), Err(TimingError::Zero("one_space_us")));
    assert_eq!(Timing::new(TimingSpec { gap_us: Some(0), ..AEHA }), Err(TimingError::Zero("gap_us")));
}

/// 境界: 1.25 × 300 = 375 = 0.75 × 500 は重なり、501 は重ならない
#[test]
fn t2_zero_and_one_bands() {
    let spec = |one_space_us| TimingSpec { zero_space_us: 300, one_space_us, gap_us: None, ..AEHA };
    assert_eq!(Timing::new(spec(500)), Err(TimingError::ZeroOneOverlap));
    assert!(Timing::new(spec(501)).is_ok());
}

/// 境界: 1.25 × 1200 = 1500 はギャップにならず、1501 はなる
#[test]
fn t3_gap_above_one() {
    let spec = |gap| TimingSpec { zero_space_us: 400, one_space_us: 1200, gap_us: Some(gap), ..AEHA };
    assert_eq!(Timing::new(spec(1500)), Err(TimingError::GapTooShort));
    assert!(Timing::new(spec(1501)).is_ok());
}

#[test]
fn m1_message_needs_a_frame() {
    assert_eq!(Message::new(vec![]), None);
    assert_eq!(Message::new(vec![vec![]]).unwrap().frames(), &[Vec::<bool>::new()]);
}

/// 0xA5 を下位ビットから送る: 1 0 1 0 0 1 0 1
#[test]
fn encodes_one_byte() {
    let s = encode(&message(&[&[0xA5]]), &aeha()).unwrap();
    assert_eq!(s.durations_us(), &[3400, 1700, 425, 1275, 425, 425, 425, 1275, 425, 425, 425, 425, 425, 1275, 425, 425, 425, 1275, 425]);
    let decoded = decode(&s, &aeha()).unwrap();
    assert_eq!(to_bytes(&decoded.frames()[0], BitOrder::LsbFirst), Some(vec![0xA5]));
}

#[test]
fn encodes_frames_with_gap() {
    let m = message(&[&[], &[]]);
    assert_eq!(encode(&m, &aeha()).unwrap().durations_us(), &[3400, 1700, 425, 10_000, 3400, 1700, 425]);
    let no_gap = Timing::new(TimingSpec { gap_us: None, ..AEHA }).unwrap();
    assert_eq!(encode(&m, &no_gap), Err(GapUnknown));
    assert!(encode(&message(&[&[0x01]]), &no_gap).is_ok());
}

/// ギャップの無いタイミングでも、1 のスペースの許容幅を超えるスペースはフレームの区切りとして読む
#[test]
fn decodes_frames_without_gap_in_timing() {
    let no_gap = Timing::new(TimingSpec { gap_us: None, ..AEHA }).unwrap();
    let s = signal(&[3400, 1700, 425, 1275, 425, 8000, 3400, 1700, 425, 425, 425]);
    assert_eq!(decode(&s, &no_gap).unwrap().frames(), &[vec![true], vec![false]]);
}

#[test]
fn decode_errors_point_at_the_first_mismatch() {
    let err = |us: &[u32]| decode(&signal(us), &aeha()).unwrap_err();
    assert_eq!(err(&[2000, 1700, 425]), DecodeError { index: 0, kind: DecodeErrorKind::LeaderMark });
    assert_eq!(err(&[3400]), DecodeError { index: 0, kind: DecodeErrorKind::EndsAfterLeaderMark });
    assert_eq!(err(&[3400, 1700, 425, 10_000, 3400]), DecodeError { index: 4, kind: DecodeErrorKind::EndsAfterLeaderMark });
    assert_eq!(err(&[3400, 900, 425]), DecodeError { index: 1, kind: DecodeErrorKind::LeaderSpace });
    assert_eq!(err(&[3400, 1700, 900]), DecodeError { index: 2, kind: DecodeErrorKind::BitMark });
    // 800 は 0（≤ 531）と 1（≥ 957）の許容幅の間
    assert_eq!(err(&[3400, 1700, 425, 800, 425]), DecodeError { index: 3, kind: DecodeErrorKind::Space });
    // 200 は 0 の許容幅（≥ 319）より短い
    assert_eq!(err(&[3400, 1700, 425, 200, 425]), DecodeError { index: 3, kind: DecodeErrorKind::Space });
    // ギャップの後はリーダーを期待する
    assert_eq!(err(&[3400, 1700, 425, 10_000, 425, 425, 425]), DecodeError { index: 4, kind: DecodeErrorKind::LeaderMark });
}

/// 受光器の偏り（マークが 60 µs 長く、スペースが 60 µs 短い）は、推定したタイミングに含まれる
#[test]
fn infers_timing_from_a_distorted_recording() {
    let m = message(&[&[0x23, 0xCB, 0x26], &[0x01, 0x00, 0x20]]);
    let distorted: Vec<u32> = encode(&m, &aeha()).unwrap().durations_us().iter().enumerate().map(|(i, &us)| if i % 2 == 0 { us + 60 } else { us - 60 }).collect();
    let r = signal(&distorted);
    let p = infer_timing(&r).unwrap();
    assert_eq!(*p, TimingSpec { leader_mark_us: 3460, leader_space_us: 1640, bit_mark_us: 485, zero_space_us: 365, one_space_us: 1215, gap_us: Some(9940) });
    assert_eq!(decode(&r, &p), Ok(m));
}

/// I1 の定義域の端。比はどれも下限（2、2.5、2.5）で、各要素は ±10 % のどちらかの端にある。
/// ビットのマーク 8 個のうち短いものが 5 個なら全マークの中央値は 900、4 個なら 1100 になる
#[test]
fn infers_timing_at_the_edge_of_the_domain() {
    let p = TimingSpec { leader_mark_us: 2000, leader_space_us: 1000, bit_mark_us: 1000, zero_space_us: 400, one_space_us: 1000, gap_us: Some(2500) };
    let m = Message::new(vec![vec![false, true, false], vec![true, false, true]]).unwrap();
    let close = |got: u32, want: u32| got.abs_diff(want) * 10 <= want;
    for second_frame_first_bit_mark in [900, 1100] {
        let r = signal(&[1800, 900, 900, 360, 900, 1100, 900, 440, 900, 2250, 1800, 1100, second_frame_first_bit_mark, 900, 1100, 360, 1100, 1100, 1100]);
        let inferred = infer_timing(&r).unwrap();
        assert!(close(inferred.leader_mark_us, p.leader_mark_us) && close(inferred.leader_space_us, p.leader_space_us) && close(inferred.bit_mark_us, p.bit_mark_us));
        assert!(close(inferred.zero_space_us, p.zero_space_us) && close(inferred.one_space_us, p.one_space_us));
        assert_eq!(inferred.gap_us, Some(2250));
        assert_eq!(decode(&r, &inferred), Ok(m.clone()));
    }
}

#[test]
fn infers_no_gap_from_a_single_frame() {
    let m = message(&[&[0x23, 0xCB]]);
    let no_gap = Timing::new(TimingSpec { gap_us: None, ..AEHA }).unwrap();
    assert_eq!(infer_timing(&encode(&m, &no_gap).unwrap()), Ok(no_gap));
}

#[test]
fn infer_errors() {
    // どのマークも同じ長さで、リーダーが無い
    assert_eq!(infer_timing(&signal(&[425, 425, 425, 1275, 425])), Err(InferError::NoLeader));
    assert_eq!(infer_timing(&signal(&[425, 425, 425, 1275, 425, 10_000, 3400])), Err(InferError::NoLeader));
    assert_eq!(infer_timing(&signal(&[3400, 1700, 425, 425, 425])), Err(InferError::TooFewBits));
    // ビットがすべて 0 なので、0 と 1 のスペースを分けられない
    let zeros = encode(&message(&[&[0x00]]), &aeha()).unwrap();
    assert_eq!(infer_timing(&zeros), Err(InferError::Inconsistent(TimingError::ZeroOneOverlap)));
}

#[test]
fn bit_order_examples() {
    let bits = [true, false, true, false, false, true, false, true];
    assert_eq!(to_bytes(&bits, BitOrder::LsbFirst), Some(vec![0xA5]));
    assert_eq!(to_bytes(&bits, BitOrder::MsbFirst), Some(vec![0xA5]));
    let low = [true, false, false, false, false, false, false, false];
    assert_eq!(to_bytes(&low, BitOrder::LsbFirst), Some(vec![0x01]));
    assert_eq!(to_bytes(&low, BitOrder::MsbFirst), Some(vec![0x80]));
    assert_eq!(to_bytes(&low[..7], BitOrder::LsbFirst), None);
    assert_eq!(to_bytes(&[], BitOrder::LsbFirst), Some(vec![]));
}

/// 設定温度だけを変えた 3 つの記録なら、温度の入るバイトとチェックサムだけが変わる
#[test]
fn varying_positions_example() {
    let rows: [&[u8]; 3] = [&[0x23, 0xCB, 0x18, 0x06], &[0x23, 0xCB, 0x19, 0x07], &[0x23, 0xCB, 0x1A, 0x08]];
    assert_eq!(varying_positions(&rows), Some(vec![2, 3]));
    assert_eq!(varying_positions::<u8>(&[]), Some(vec![]));
    assert_eq!(varying_positions(&[&[1u8, 2][..]]), Some(vec![]));
    assert_eq!(varying_positions(&[&[1u8, 2][..], &[1u8][..]]), None);
}
