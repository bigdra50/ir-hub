//! 記録の性質 R1〜R5
use ir_hub_core::*;
use proptest::prelude::*;

const N: usize = 41;

/// 1〜max 個（奇数）の長さ。スペースは END 未満
fn durations(max: usize) -> impl Strategy<Value = Vec<u32>> {
    let mark = 1..200_000u32;
    (mark.clone(), prop::collection::vec((1..SIGNAL_END_US as u32, mark), 0..max.div_ceil(2)))
        .prop_map(|(first, rest)| std::iter::once(first).chain(rest.into_iter().flat_map(|(space, mark)| [space, mark])).collect())
}

/// start から始まる信号の変化と、最後の変化の時刻
fn edges(start: u64, durations_us: &[u32]) -> (Vec<Edge>, u64) {
    let mut at_us = start;
    let mut out = vec![Edge { at_us, level: Level::Mark }];
    for (i, &us) in durations_us.iter().enumerate() {
        at_us += u64::from(us);
        out.push(Edge { at_us, level: if i % 2 == 0 { Level::Space } else { Level::Mark } });
    }
    (out, at_us)
}

fn feed(recorder: &mut Recorder<N>, edges: &[Edge]) -> Vec<Result<Vec<u32>, ()>> {
    edges.iter().filter_map(|&edge| recorder.edge(edge).map(owned)).collect()
}

/// Overflow は Err
fn owned(recording: Recording<'_>) -> Result<Vec<u32>, ()> {
    match recording {
        Recording::Complete(us) => Ok(us.to_vec()),
        Recording::Overflow => Err(()),
    }
}

proptest! {
    #[test]
    fn r1_completes_after_the_end_gap(d in durations(N), start in 0..u64::MAX / 2, early in 0..SIGNAL_END_US, late in 0..1_000_000u64) {
        let mut r = Recorder::<N>::new();
        let (edges, last) = edges(start, &d);
        prop_assert_eq!(feed(&mut r, &edges), vec![]);
        prop_assert_eq!(r.idle(last + early).map(owned), None);
        prop_assert_eq!(r.idle(last + SIGNAL_END_US + late).map(owned), Some(Ok(d)));
        prop_assert_eq!(r.idle(last + 2 * SIGNAL_END_US + late).map(owned), None);
    }

    #[test]
    fn r2_next_signal_ends_the_previous_one(first in durations(N), second in durations(N), rest in SIGNAL_END_US..10_000_000) {
        let mut r = Recorder::<N>::new();
        let (a, end) = edges(7, &first);
        let (b, last) = edges(end + rest, &second);
        prop_assert_eq!(feed(&mut r, &a), vec![]);
        prop_assert_eq!(feed(&mut r, &b), vec![Ok(first)]);
        prop_assert_eq!(r.idle(last + SIGNAL_END_US).map(owned), Some(Ok(second)));
    }

    #[test]
    fn r3_ignores_edges_to_the_same_level(d in durations(N), at in any::<prop::sample::Index>(), part in 0.0..1.0f64) {
        let (mut edges, last) = edges(0, &d);
        let i = at.index(edges.len());
        let span = edges.get(i + 1).map_or(SIGNAL_END_US, |next| next.at_us - edges[i].at_us);
        edges.insert(i + 1, Edge { at_us: edges[i].at_us + (span as f64 * part) as u64, level: edges[i].level });
        let mut r = Recorder::<N>::new();
        prop_assert_eq!(feed(&mut r, &edges), vec![]);
        prop_assert_eq!(r.idle(last + SIGNAL_END_US).map(owned), Some(Ok(d)));
    }

    #[test]
    fn r4_overflow_does_not_affect_the_next_signal(long in durations(5 * N).prop_filter("容量を超える", |d| d.len() > N), next in durations(N)) {
        let mut r = Recorder::<N>::new();
        let (a, end) = edges(0, &long);
        let (b, last) = edges(end + SIGNAL_END_US, &next);
        prop_assert_eq!(feed(&mut r, &a), vec![]);
        prop_assert_eq!(feed(&mut r, &b), vec![Err(())]);
        prop_assert_eq!(r.idle(last + SIGNAL_END_US).map(owned), Some(Ok(next)));
    }

    /// 時刻が進まない変化や、同じレベルへの変化を含む任意の列
    #[test]
    fn r5_every_recording_is_a_signal(steps in prop::collection::vec((prop_oneof![Just(0u64), 1..2_000u64, SIGNAL_END_US..200_000], any::<bool>(), any::<bool>()), 0..300)) {
        let mut r = Recorder::<N>::new();
        let mut now = 0;
        for (step, mark, idle) in steps {
            now += step;
            let recording = if idle { r.idle(now) } else { r.edge(Edge { at_us: now, level: if mark { Level::Mark } else { Level::Space } }) };
            if let Some(Recording::Complete(us)) = recording {
                prop_assert!(ir::Signal::new(us.to_vec()).is_ok(), "{:?}", us);
            }
        }
    }
}

/// 境界: ちょうど N 個は記録でき、N + 2 個は Overflow
#[test]
fn capacity() {
    for (len, expected) in [(N, Some(Ok(vec![400; N]))), (N + 2, Some(Err(())))] {
        let mut r = Recorder::<N>::new();
        let (edges, last) = edges(0, &vec![400; len]);
        feed(&mut r, &edges);
        assert_eq!(r.idle(last + SIGNAL_END_US).map(owned), expected);
    }
}

#[test]
fn durations_saturate() {
    let mut r = Recorder::<N>::new();
    let end = u64::from(u32::MAX) + 5;
    feed(&mut r, &[Edge { at_us: 0, level: Level::Mark }, Edge { at_us: end, level: Level::Space }]);
    assert_eq!(r.idle(end + SIGNAL_END_US).map(owned), Some(Ok(vec![u32::MAX])));
}

/// 電源を入れた直後の、マークの無いスペースへの変化
#[test]
fn starts_with_a_mark() {
    let mut r = Recorder::<N>::new();
    feed(&mut r, &[Edge { at_us: 10, level: Level::Space }]);
    assert_eq!(r.idle(10 + SIGNAL_END_US).map(owned), None);
}
