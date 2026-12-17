//! 富士通 nocria の信号の性質 N1〜N7。例は、リモコン AR-RLD1J の信号を記録したもの
use ir::nocria::*;
use proptest::prelude::*;

fn temperature(half_celsius: u8) -> Temperature {
    Temperature::from_half_celsius(half_celsius).unwrap()
}

fn dry_temperature(half_celsius: u8) -> DryTemperature {
    DryTemperature::from_half_celsius(half_celsius).unwrap()
}

fn offset(half_celsius: i8) -> AutoOffset {
    AutoOffset::from_half_celsius(half_celsius).unwrap()
}

fn clock(hour: u8, minute: u8) -> Clock {
    Clock::new(hour, minute).unwrap()
}

fn bytes(hex: &str) -> Vec<u8> {
    hex.split(' ').map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
}

fn any_run() -> impl Strategy<Value = Run> {
    let temperature = (Temperature::MIN_HALF_CELSIUS..=Temperature::MAX_HALF_CELSIUS).prop_map(temperature);
    let dry_temperature = (DryTemperature::MIN_HALF_CELSIUS..=DryTemperature::MAX_HALF_CELSIUS).prop_map(dry_temperature);
    let offset = (AutoOffset::MIN_HALF_CELSIUS..=AutoOffset::MAX_HALF_CELSIUS).prop_map(offset);
    let fan = prop::sample::select(vec![Fan::Auto, Fan::Speed1, Fan::Speed2, Fan::Speed3, Fan::Speed4]);
    let operation = (0..6u8, temperature, dry_temperature, offset, fan).prop_map(|(kind, t, d, o, fan)| match kind {
        0 => Operation::Cool(t, fan),
        1 => Operation::Heat(t, fan),
        2 => Operation::Fan(fan),
        3 => Operation::Auto(o, fan),
        4 => Operation::Dry(Dry::Normal, d),
        _ => Operation::Dry(Dry::Mild, d),
    });
    let clock = (0..24u8, 0..60u8).prop_map(|(h, m)| clock(h, m));
    (operation, clock).prop_map(|(operation, clock)| Run { operation, clock })
}

/// N1 冷房、暖房、除湿、自動、送風のボタンを押したときの信号と、停止の信号
#[test]
fn n1_same_bytes_as_the_remote() {
    let run = |operation, clock| Command::Run(Run { operation, clock }).frame().as_bytes().to_vec();
    let recorded = [
        (run(Operation::Heat(temperature(42), Fan::Speed1), clock(23, 6)), "14 63 10 10 10 FE 1A 42 69 04 01 00 00 00 FE 12 06 00 02 17 06 40 10 24 00 00 00 00 FF 0F 0F 80 0A"),
        (run(Operation::Cool(temperature(52), Fan::Speed1), clock(23, 16)), "14 63 10 10 10 FE 1A 42 91 01 01 00 00 00 FE 12 06 00 01 17 10 40 10 24 00 00 00 00 FF 0F 0F 80 DC"),
        (run(Operation::Dry(Dry::Normal, dry_temperature(52)), clock(23, 16)), "14 63 10 10 10 FE 1A 42 91 05 00 00 00 00 FE 12 06 00 03 17 10 40 10 24 00 00 00 00 FF 0F 0F 80 D7"),
        (run(Operation::Dry(Dry::Mild, dry_temperature(52)), clock(23, 16)), "14 63 10 10 10 FE 1A 42 91 05 00 00 00 00 FE 12 06 00 03 17 10 60 10 24 00 00 00 00 FF 0F 0F 80 B7"),
        (run(Operation::Auto(offset(1), Fan::Speed1), clock(23, 17)), "14 63 10 10 10 FE 1A 42 F9 00 01 00 00 00 05 12 06 00 04 17 11 40 10 24 00 00 00 00 FF 0F 0F 80 6A"),
        (run(Operation::Fan(Fan::Speed1), clock(23, 17)), "14 63 10 10 10 FE 1A 42 FD 03 01 00 00 00 FE 12 06 00 05 17 11 40 10 24 00 00 00 00 FF 0F 0F 80 69"),
        (run(Operation::Heat(temperature(43), Fan::Speed1), clock(23, 17)), "14 63 10 10 10 FE 1A 42 6D 04 01 00 00 00 FE 12 06 00 02 17 11 40 10 24 00 00 00 00 FF 0F 0F 80 FB"),
        (run(Operation::Heat(temperature(43), Fan::Speed4), clock(23, 19)), "14 63 10 10 10 FE 1A 42 6D 04 08 00 00 00 FE 12 06 00 02 17 13 40 10 24 00 00 00 00 FF 0F 0F 80 F2"),
        (Command::Stop.frame().as_bytes().to_vec(), "14 63 10 10 10 02 FD"),
    ];
    for (built, expected) in recorded {
        assert_eq!(built, bytes(expected));
    }
}

/// 14 バイト目は 0.1 ℃ 単位の符号付きの値。+2.0 のほかは記録した信号の値
#[test]
fn auto_offsets() {
    for (half_celsius, expected) in [(-4, 0xEC), (-1, 0xFB), (0, 0x00), (1, 0x05), (4, 0x14)] {
        let run = Run { operation: Operation::Auto(offset(half_celsius), Fan::Speed4), clock: clock(23, 31) };
        assert_eq!(Command::Run(run).frame().as_bytes()[14], expected);
    }
}

#[test]
fn ranges() {
    assert_eq!((Temperature::MIN_HALF_CELSIUS, Temperature::MAX_HALF_CELSIUS), (32, 60));
    assert_eq!((Temperature::from_half_celsius(31), Temperature::from_half_celsius(61)), (None, None));
    assert_eq!((DryTemperature::MIN_HALF_CELSIUS, DryTemperature::MAX_HALF_CELSIUS), (36, 60));
    assert_eq!((DryTemperature::from_half_celsius(35), DryTemperature::from_half_celsius(61)), (None, None));
    assert_eq!((AutoOffset::from_half_celsius(-5), AutoOffset::from_half_celsius(5)), (None, None));
    assert_eq!((Clock::new(24, 0), Clock::new(0, 60)), (None, None));
}

#[test]
fn command_strings() {
    let run = |operation, clock| Command::Run(Run { operation, clock });
    let examples = [
        ("heat 21.5 4 23:17", run(Operation::Heat(temperature(43), Fan::Speed4), clock(23, 17))),
        ("cool 26.0 auto 05:06", run(Operation::Cool(temperature(52), Fan::Auto), clock(5, 6))),
        ("fan 1 00:00", run(Operation::Fan(Fan::Speed1), clock(0, 0))),
        ("auto +0.5 4 23:31", run(Operation::Auto(offset(1), Fan::Speed4), clock(23, 31))),
        ("auto 0.0 auto 23:31", run(Operation::Auto(offset(0), Fan::Auto), clock(23, 31))),
        ("auto -0.5 1 23:31", run(Operation::Auto(offset(-1), Fan::Speed1), clock(23, 31))),
        ("auto -2.0 1 23:31", run(Operation::Auto(offset(-4), Fan::Speed1), clock(23, 31))),
        ("dry 18.0 23:31", run(Operation::Dry(Dry::Normal, dry_temperature(36)), clock(23, 31))),
        ("dry-mild 26.5 23:31", run(Operation::Dry(Dry::Mild, dry_temperature(53)), clock(23, 31))),
        ("stop", Command::Stop),
    ];
    for (text, command) in examples {
        assert_eq!(text.parse(), Ok(command));
        assert_eq!(command.to_string(), text);
    }
    let invalid = [
        "", "stop ", "heat", "heat 21.5 4", "fan 1 23:17 x", "dry 26.0 auto 23:17",
        "heat 21.3 4 23:17", "heat 15.5 4 23:17", "heat 30.5 4 23:17", "heat +1.5 4 23:17",
        "auto 23:17", "auto 0.5 4 23:17", "auto +0.0 4 23:17", "auto +2.5 4 23:17", "auto +1 4 23:17", "dry 17.5 23:17", "dry 23:17", "dry",
        "heat 21.5 5 23:17", "heat 21.5 4 24:00", "heat 21.5 4 23:60", "heat 21.5 4 3:17",
    ];
    for text in invalid {
        assert_eq!(text.parse::<Command>(), Err(InvalidCommand), "{text}");
    }
}

proptest! {
    /// N5 命令の文字列を読むと、元の命令に戻る
    #[test]
    fn n5_round_trip(run in any_run()) {
        prop_assert_eq!(Command::Run(run).to_string().parse(), Ok(Command::Run(run)));
    }

    /// N6 読める文字列は、命令ごとに 1 つだけ
    #[test]
    fn n6_canonical(text in r"(heat|cool|fan|auto|dry|dry-mild|stop)( [+ 0-]?[0-9]{1,2}(\.[05]{1,2})?)?( (auto|[0-5]))?( [+ 0]?[0-9]{1,2}:[0-9]{1,2})?") {
        if let Ok(command) = text.parse::<Command>() {
            prop_assert_eq!(command.to_string(), text);
        }
    }

    /// N7 運転の文字列に空白と時計を付けると、命令の文字列になる
    #[test]
    fn n7_operation(run in any_run()) {
        let operation = run.operation.to_string();
        prop_assert_eq!(operation.parse(), Ok(run.operation));
        let command = Command::Run(run).to_string();
        prop_assert_eq!(command.rsplit_once(' ').unwrap().0, operation);
        prop_assert!(command.parse::<Operation>().is_err());
    }

    /// N2 運転の信号は 33 バイトで、7 バイト目からの和は 256 の倍数
    #[test]
    fn n2_checksum(run in any_run()) {
        let frame = Command::Run(run).frame();
        prop_assert_eq!(frame.as_bytes().len(), 33);
        prop_assert_eq!(frame.as_bytes()[7..].iter().map(|&b| u32::from(b)).sum::<u32>() % 256, 0);
    }

    /// N3 違う運転は、違う信号になる
    #[test]
    fn n3_injective(a in any_run(), b in any_run()) {
        prop_assert_eq!(a == b, Command::Run(a).frame() == Command::Run(b).frame());
    }

    /// N4 信号を読むと、元のバイト列に戻る
    #[test]
    fn n4_decodes_to_the_same_bytes(run in any_run()) {
        for command in [Command::Run(run), Command::Stop] {
            let frame = command.frame();
            let signal = frame.signal();
            let timing = ir::infer_timing(&signal).unwrap();
            let message = ir::decode(&signal, &timing).unwrap();
            prop_assert_eq!(message.frames().len(), 1);
            prop_assert_eq!(ir::to_bytes(&message.frames()[0], ir::BitOrder::LsbFirst).unwrap(), frame.as_bytes());
        }
    }
}
