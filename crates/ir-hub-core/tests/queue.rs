//! 行の列の性質 Q1〜Q3
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use ir_hub_core::*;
use proptest::prelude::*;

const N: usize = 64;

#[derive(Clone, Debug)]
enum Step {
    Push(Vec<u32>),
    Read(usize),
    Clear,
}

fn any_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => prop::collection::vec(any::<u32>(), 1..8).prop_map(Step::Push),
        4 => (1..40usize).prop_map(Step::Read),
        1 => Just(Step::Clear),
    ]
}

proptest! {
    /// 入りきる行だけが、途中で切れずに並ぶ
    #[test]
    fn q1_q2_q3_model(steps in prop::collection::vec(any_step(), 0..60)) {
        let queue = LineQueue::<NoopRawMutex, N>::new();
        let mut expected = Vec::<u8>::new();
        for step in steps {
            match step {
                Step::Push(us) => {
                    let text = format!("{}\n", Line::Ir(&us));
                    let fits = expected.len() + text.len() <= N;
                    prop_assert_eq!(queue.push(&Line::Ir(&us)), if fits { Ok(()) } else { Err(Full) });
                    if fits {
                        expected.extend(text.bytes());
                    }
                }
                Step::Read(len) => {
                    let mut buf = vec![0; len];
                    let read = queue.try_read(&mut buf);
                    prop_assert!(read <= expected.len() && (read > 0 || expected.is_empty()));
                    prop_assert_eq!(&buf[..read], &expected.drain(..read).collect::<Vec<_>>()[..]);
                }
                Step::Clear => {
                    queue.clear();
                    expected.clear();
                }
            }
        }
    }
}

#[test]
fn exact_fit() {
    let queue = LineQueue::<NoopRawMutex, 12>::new();
    assert_eq!(queue.push(&Line::IrOverflow), Ok(()));
    assert_eq!(queue.push(&Line::IrLost(1)), Err(Full));
    let mut buf = [0; 12];
    assert_eq!(queue.try_read(&mut buf), 12);
    assert_eq!(&buf, b"ir-overflow\n");
}
