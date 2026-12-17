//! 送信の性質 L1、L2、L4 と例。L3、G1、G2 は src/sender/proofs.rs で証明する
use ir_hub_core::*;
use proptest::prelude::*;

const N: usize = 41;

/// 1〜max 個（奇数）の、送れる長さ
fn durations(max: usize) -> impl Strategy<Value = Vec<u16>> {
    (0..max.div_ceil(2)).prop_flat_map(|pairs| prop::collection::vec(1..=MAX_SEND_US, 2 * pairs + 1))
}

fn line(durations_us: &[u16]) -> String {
    let body: String = durations_us.iter().map(|us| format!(" {us}")).collect();
    format!("send{body}\n")
}

/// 行ごとの結果
fn read(reader: &mut SendReader<N>, text: &str) -> Vec<Result<Vec<u16>, InvalidSend>> {
    text.bytes().filter_map(|byte| reader.push(byte).map(|r| r.map(<[u16]>::to_vec))).collect()
}

proptest! {
    #[test]
    fn l1_reads_the_durations(a in durations(N), b in durations(N), crlf in any::<bool>()) {
        let text = line(&a) + &line(&b);
        let text = if crlf { text.replace('\n', "\r\n") } else { text };
        prop_assert_eq!(read(&mut SendReader::new(), &text), vec![Ok(a), Ok(b)]);
    }

    /// 形の近い文字列を、単純な実装（行の分割と str::parse）と比べる
    #[test]
    fn l2_accepts_only_signals(text in r"(send|sen|ir|)( |  )?(0?[0-9]{1,5}( |  |x| \+)?){0,7}") {
        let expected = text.strip_prefix("send ").and_then(|body| {
            let us = body.split(' ').map(|word| {
                let us: u16 = word.parse().ok()?;
                (us.to_string() == word && (1..=MAX_SEND_US).contains(&us)).then_some(us)
            }).collect::<Option<Vec<u16>>>()?;
            (us.len() % 2 == 1).then_some(us)
        }).ok_or(InvalidSend);
        prop_assert_eq!(read(&mut SendReader::new(), &format!("{text}\n")), vec![expected]);
    }

    #[test]
    fn l4_rejects_signals_over_the_capacity(long in durations(5 * N).prop_filter("容量を超える", |d| d.len() > N), next in durations(N)) {
        prop_assert_eq!(read(&mut SendReader::new(), &(line(&long) + &line(&next))), vec![Err(InvalidSend), Ok(next)]);
    }
}

#[test]
fn examples() {
    let read = |text: &str| read(&mut SendReader::new(), text);
    assert_eq!(read("send 3285 1597 437\n"), vec![Ok(vec![3285, 1597, 437])]);
    assert_eq!(read(&format!("send {MAX_SEND_US}\n")), vec![Ok(vec![MAX_SEND_US])]);
    for text in ["\n", "send\n", "send \n", "send 0\n", "send 3285 1597\n", "send 3285  1597 437\n", "send 3285 1597 437 \n", "send 65535\n", "send 99999999999999999999\n", "stop\n"] {
        assert_eq!(read(text), vec![Err(InvalidSend)], "{text}");
    }
    assert_eq!(read("stop\nsend 437\n"), vec![Err(InvalidSend), Ok(vec![437])]);
    let long = [Segment { level: Level::Mark, us: 400 }, Segment { level: Level::Space, us: 32_767 }, Segment { level: Level::Space, us: 7_233 }, Segment { level: Level::Mark, us: 400 }];
    assert_eq!(segments(&[400, 40_000, 400]).collect::<Vec<_>>(), long);
}

/// 記録した信号のスペースは、そのまま送れる
#[test]
fn recorded_spaces_fit() {
    assert!(SIGNAL_END_US <= u64::from(MAX_SEND_US));
}
