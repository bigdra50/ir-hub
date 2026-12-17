//! エンコードとデコード、推定、ビットとバイトの性質（src/lib.rs の E1〜V1）
use std::ops::RangeInclusive;

use ir::*;
use proptest::prelude::*;
use proptest::sample::Index;

fn within(us: u32, expected: u32, percent: u64) -> bool {
    u64::from(us.abs_diff(expected)) * 100 <= u64::from(expected) * percent
}

fn above(us: u32, expected: u32) -> bool {
    u64::from(us) * 100 > u64::from(expected) * (100 + TOLERANCE_PERCENT)
}

/// expected の ±percent % に入る整数の範囲
fn band(expected: u32, percent: u64) -> RangeInclusive<u32> {
    let e = u64::from(expected);
    let lo = (e * (100 - percent)).div_ceil(100);
    let hi = e * (100 + percent) / 100;
    lo as u32..=hi as u32
}

/// 範囲の中の値。両端を選びやすくして、許容幅の境界に当てる
fn edge_biased(range: RangeInclusive<u32>) -> BoxedStrategy<u32> {
    prop_oneof![Just(*range.start()), Just(*range.end()), range].boxed()
}

/// encode(m, p) の各位置に期待する長さと、合わないときの誤りの種類。ビットのスペースとギャップの位置は None
fn expectations(m: &Message, p: &Timing) -> Vec<(Option<u32>, DecodeErrorKind)> {
    let mut out = Vec::new();
    for (k, frame) in m.frames().iter().enumerate() {
        if k > 0 {
            out.push((None, DecodeErrorKind::Space));
        }
        out.push((Some(p.leader_mark_us), DecodeErrorKind::LeaderMark));
        out.push((Some(p.leader_space_us), DecodeErrorKind::LeaderSpace));
        for _ in frame {
            out.push((Some(p.bit_mark_us), DecodeErrorKind::BitMark));
            out.push((None, DecodeErrorKind::Space));
        }
        out.push((Some(p.bit_mark_us), DecodeErrorKind::BitMark));
    }
    out
}

/// パルス列の中の、ギャップの位置
fn gap_indices(m: &Message) -> Vec<usize> {
    let mut out = Vec::new();
    let mut next = 0;
    for frame in &m.frames()[..m.frames().len() - 1] {
        next += 3 + 2 * frame.len();
        out.push(next);
        next += 1;
    }
    out
}

fn arb_frames() -> impl Strategy<Value = Vec<Vec<bool>>> {
    prop::collection::vec(prop::collection::vec(any::<bool>(), 0..=48), 1..=4)
}

fn arb_message() -> impl Strategy<Value = Message> {
    arb_frames().prop_map(|f| Message::new(f).unwrap())
}

fn timing(leader_mark_us: u32, leader_space_us: u32, bit_mark_us: u32, zero_space_us: u32, one_space_us: u32, gap_us: Option<u32>) -> Timing {
    Timing::new(TimingSpec { leader_mark_us, leader_space_us, bit_mark_us, zero_space_us, one_space_us, gap_us }).unwrap()
}

/// T1〜T3 を満たす、ギャップのあるタイミング。0 と 1、1 とギャップは、許容幅が重ならない下限を選びやすくする
fn arb_timing() -> impl Strategy<Value = Timing> {
    (300u32..=20_000, 300u32..=10_000, 200u32..=1_000, 200u32..=1_000)
        .prop_flat_map(|(lm, ls, bm, zero)| (Just((lm, ls, bm, zero)), edge_biased(zero * 5 / 3 + 1..=zero * 6)))
        .prop_flat_map(|((lm, ls, bm, zero), one)| (Just((lm, ls, bm, zero, one)), edge_biased(one * 5 / 4 + 1..=one * 40)))
        .prop_map(|((lm, ls, bm, zero, one), gap)| timing(lm, ls, bm, zero, one, Some(gap)))
}

/// I1 の定義域のタイミング。比の下限（2、2.5、2.5）を選びやすくする
fn arb_inferable_timing() -> impl Strategy<Value = Timing> {
    (200u32..=1_000, 300u32..=10_000, 200u32..=1_000)
        .prop_flat_map(|(bm, ls, zero)| (Just((bm, ls, zero)), edge_biased(bm * 2..=bm * 20), edge_biased((zero * 5).div_ceil(2)..=zero * 6)))
        .prop_flat_map(|((bm, ls, zero), lm, one)| (Just((lm, ls, bm, zero, one)), edge_biased((one * 5).div_ceil(2)..=one * 30)))
        .prop_map(|((lm, ls, bm, zero, one), gap)| timing(lm, ls, bm, zero, one, Some(gap)))
}

/// encode(m, p) の各要素を ±percent % の中で動かしたパルス列。
/// wide_gap のとき、ギャップの位置は above(·, one_space) を満たす値にする（R2 の前提）
fn arb_jittered(m: Message, p: Timing, percent: u64, wide_gap: bool) -> impl Strategy<Value = (Message, Timing, Signal)> {
    let s = encode(&m, &p).unwrap();
    let gaps = gap_indices(&m);
    let above_one = p.one_space_us * 5 / 4 + 1..=p.one_space_us * 100;
    let each: Vec<BoxedStrategy<u32>> =
        s.durations_us().iter().enumerate().map(|(i, &us)| edge_biased(if wide_gap && gaps.contains(&i) { above_one.clone() } else { band(us, percent) })).collect();
    each.prop_map(move |r| (m.clone(), p, Signal::new(r).unwrap()))
}

proptest! {
    #[test]
    fn e1_length(m in arb_message(), p in arb_timing()) {
        let bits: usize = m.frames().iter().map(Vec::len).sum();
        prop_assert_eq!(encode(&m, &p).unwrap().durations_us().len(), 4 * m.frames().len() - 1 + 2 * bits);
    }

    #[test]
    fn e2_error_only_without_gap(m in arb_message(), p in arb_timing()) {
        let no_gap = Timing::new(TimingSpec { gap_us: None, ..*p }).unwrap();
        prop_assert!(encode(&m, &p).is_ok());
        prop_assert_eq!(encode(&m, &no_gap).is_err(), m.frames().len() >= 2);
    }

    #[test]
    fn r1_round_trip(m in arb_message(), p in arb_timing()) {
        prop_assert_eq!(decode(&encode(&m, &p).unwrap(), &p), Ok(m));
    }

    #[test]
    fn r2_within_tolerance((m, p, r) in (arb_message(), arb_timing()).prop_flat_map(|(m, p)| arb_jittered(m, p, TOLERANCE_PERCENT, true))) {
        prop_assert_eq!(decode(&r, &p), Ok(m));
    }

    /// 許容幅の中のパルス列から、いくつかの要素を幅の外まで動かす。デコードできたなら、その結果について R2 の前提が成り立つ
    #[test]
    fn r3_decoded_implies_within_tolerance(
        (_, p, r) in (arb_message(), arb_timing()).prop_flat_map(|(m, p)| arb_jittered(m, p, TOLERANCE_PERCENT, true)),
        moves in prop::collection::vec((any::<Index>(), 40u64..=250), 0..=3),
    ) {
        let mut moved = r.durations_us().to_vec();
        for (at, percent) in moves {
            let i = at.index(moved.len());
            moved[i] = ((u64::from(moved[i]) * percent / 100).max(1)) as u32;
        }
        let moved = Signal::new(moved).unwrap();
        match decode(&moved, &p) {
            Ok(m2) => {
                let s2 = encode(&m2, &p).unwrap();
                prop_assert_eq!(s2.durations_us().len(), moved.durations_us().len());
                let gaps = gap_indices(&m2);
                for (i, (&got, &want)) in moved.durations_us().iter().zip(s2.durations_us()).enumerate() {
                    if gaps.contains(&i) {
                        prop_assert!(above(got, p.one_space_us), "{i} 番目 {got} はギャップでない");
                    } else {
                        prop_assert!(within(got, want, TOLERANCE_PERCENT), "{i} 番目 {got} は {want} の許容幅の外");
                    }
                }
            }
            Err(e) => prop_assert!(e.index < moved.durations_us().len()),
        }
    }

    /// 許容幅の中のパルス列の 1 か所を、その位置で一致しない値に換える
    #[test]
    fn d1_error_points_at_the_replaced_element(
        (m, p, r) in (arb_message(), arb_timing()).prop_flat_map(|(m, p)| arb_jittered(m, p, TOLERANCE_PERCENT, true)),
        at in any::<Index>(),
        short in 1u64..=74,
        long in 126u64..=400,
        use_long in any::<bool>(),
        pick in any::<Index>(),
    ) {
        let i = at.index(r.durations_us().len());
        let (expected, kind) = expectations(&m, &p)[i];
        // 0 と 1 の許容幅の間に入る整数の範囲。空のこともある
        let (lo, hi) = (p.zero_space_us * 5 / 4 + 1, (p.one_space_us * 3 - 1) / 4);
        let bad = match expected {
            Some(e) => (u64::from(e) * if use_long { long } else { short } / 100) as u32,
            None if use_long && lo <= hi => lo + pick.index((hi - lo + 1) as usize) as u32,
            None => (u64::from(p.zero_space_us) * short / 100) as u32,
        };
        let mut replaced = r.durations_us().to_vec();
        replaced[i] = bad;
        prop_assert_eq!(decode(&Signal::new(replaced).unwrap(), &p), Err(DecodeError { index: i, kind }));
    }

    #[test]
    fn i1_infer_within_domain(
        (m, p, r) in (
            arb_frames().prop_filter("0 と 1 の両方を含む", |f| f.iter().flatten().any(|&b| b) && f.iter().flatten().any(|&b| !b)),
            arb_inferable_timing(),
        )
            .prop_flat_map(|(f, p)| arb_jittered(Message::new(f).unwrap(), p, INFER_JITTER_PERCENT, false)),
    ) {
        let inferred = infer_timing(&r).unwrap();
        for (got, want) in [
            (inferred.leader_mark_us, p.leader_mark_us),
            (inferred.leader_space_us, p.leader_space_us),
            (inferred.bit_mark_us, p.bit_mark_us),
            (inferred.zero_space_us, p.zero_space_us),
            (inferred.one_space_us, p.one_space_us),
        ] {
            prop_assert!(within(got, want, INFER_JITTER_PERCENT), "{got} は {want} の ±{INFER_JITTER_PERCENT} % の外");
        }
        prop_assert_eq!(inferred.gap_us.is_some(), m.frames().len() >= 2);
        if let Some(gap) = inferred.gap_us {
            prop_assert!(within(gap, p.gap_us.unwrap(), INFER_JITTER_PERCENT));
        }
        prop_assert_eq!(decode(&r, &inferred), Ok(m));
    }

    #[test]
    fn b1_bits_round_trip(bits in prop::collection::vec(any::<bool>(), 0..=80), lsb in any::<bool>()) {
        let order = if lsb { BitOrder::LsbFirst } else { BitOrder::MsbFirst };
        match to_bytes(&bits, order) {
            Some(bytes) => {
                prop_assert_eq!(bits.len() % 8, 0);
                prop_assert_eq!(from_bytes(&bytes, order), bits);
            }
            None => prop_assert_ne!(bits.len() % 8, 0),
        }
    }

    #[test]
    fn b2_bytes_round_trip(bytes in prop::collection::vec(any::<u8>(), 0..=16), lsb in any::<bool>()) {
        let order = if lsb { BitOrder::LsbFirst } else { BitOrder::MsbFirst };
        prop_assert_eq!(to_bytes(&from_bytes(&bytes, order), order), Some(bytes));
    }

    #[test]
    fn b3_orders_are_bit_reversed(bytes in prop::collection::vec(any::<u8>(), 0..=16)) {
        let bits = from_bytes(&bytes, BitOrder::LsbFirst);
        let reversed: Vec<u8> = bytes.iter().map(|b| b.reverse_bits()).collect();
        prop_assert_eq!(to_bytes(&bits, BitOrder::MsbFirst), Some(reversed));
    }

    #[test]
    fn v1_varying_positions(rows in (0usize..=6).prop_flat_map(|len| prop::collection::vec(prop::collection::vec(0u8..=2, len), 0..=5))) {
        let refs: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let varying = varying_positions(&refs).unwrap();
        let len = rows.first().map_or(0, Vec::len);
        for i in 0..len {
            let differs = rows.iter().any(|a| rows.iter().any(|b| a[i] != b[i]));
            prop_assert_eq!(varying.contains(&i), differs);
        }
        prop_assert!(varying.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(varying.iter().all(|&i| i < len));
    }

    #[test]
    fn v1_none_when_lengths_differ(a in prop::collection::vec(any::<u8>(), 0..=6), extra in prop::collection::vec(any::<u8>(), 1..=3)) {
        let longer: Vec<u8> = a.iter().copied().chain(extra).collect();
        prop_assert_eq!(varying_positions(&[a.as_slice(), longer.as_slice()]), None);
    }
}
