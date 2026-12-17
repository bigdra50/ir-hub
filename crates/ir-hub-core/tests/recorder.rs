//! 記録の例。R1〜R5 は src/recorder/proofs.rs で証明する
use ir_hub_core::*;

const N: usize = 41;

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

#[test]
fn completes_after_the_end_gap() {
    let mut r = Recorder::<N>::new();
    let (edges, last) = edges(7, &[3285, 1597, 437]);
    assert_eq!(feed(&mut r, &edges), []);
    assert_eq!(r.idle(last + SIGNAL_END_US - 1).map(owned), None);
    assert_eq!(r.idle(last + SIGNAL_END_US).map(owned), Some(Ok(vec![3285, 1597, 437])));
    assert_eq!(r.idle(last + 2 * SIGNAL_END_US).map(owned), None);
}

/// 境界: ちょうど N 個は記録でき、N + 2 個は Overflow。次の信号が始まると、idle を挟まなくても結果が出る
#[test]
fn capacity() {
    for (len, expected) in [(N, Ok(vec![400; N])), (N + 2, Err(()))] {
        let mut r = Recorder::<N>::new();
        let (first, end) = edges(0, &vec![400; len]);
        let (next, last) = edges(end + SIGNAL_END_US, &[500]);
        assert_eq!(feed(&mut r, &first), []);
        assert_eq!(feed(&mut r, &next), [expected]);
        assert_eq!(r.idle(last + SIGNAL_END_US).map(owned), Some(Ok(vec![500])));
    }
}

#[test]
fn ignores_edges_to_the_same_level() {
    let mut r = Recorder::<N>::new();
    let edges = [(0, Level::Mark), (100, Level::Mark), (400, Level::Space), (500, Level::Space)].map(|(at_us, level)| Edge { at_us, level });
    feed(&mut r, &edges);
    assert_eq!(r.idle(400 + SIGNAL_END_US).map(owned), Some(Ok(vec![400])));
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
