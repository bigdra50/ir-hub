//! 性質 M1〜M4
use ir::nocria::Clock;
use ir_hub_server::*;
use proptest::prelude::*;

fn any_model() -> impl Strategy<Value = Model> {
    prop::sample::select(Model::ALL.to_vec())
}

fn clock() -> Clock {
    Clock::new(9, 5).unwrap()
}

/// 範囲の外と、刻みに合わない値も含む
fn any_run() -> impl Strategy<Value = Run> {
    let temperature = prop_oneof![Just(None), (-50i16..350).prop_map(|t| Some(Celsius::from_tenths(t))), (-10i16..70).prop_map(|t| Some(Celsius::from_tenths(t * 5)))];
    let fan = prop::option::of(prop_oneof![Just(Fan::Auto), (0u8..7).prop_map(Fan::Speed)]);
    (prop::sample::select(Mode::ALL.to_vec()), temperature, fan).prop_map(|(mode, temperature, fan)| Run { mode, temperature, fan })
}

/// その機種で送れる設定のすべて
fn all_runs(model: Model) -> Vec<Run> {
    let temperatures = |spec: &ModeSpec| match &spec.temperature {
        None => vec![None],
        Some(t) => (t.min.tenths()..=t.max.tenths()).step_by(t.step.tenths() as usize).map(|t| Some(Celsius::from_tenths(t))).collect(),
    };
    let fans = |spec: &ModeSpec| if spec.fans.is_empty() { vec![None] } else { spec.fans.iter().copied().map(Some).collect() };
    let mut runs = Vec::new();
    for spec in model.modes() {
        for temperature in temperatures(spec) {
            runs.extend(fans(spec).into_iter().map(|fan| Run { mode: spec.mode, temperature, fan }));
        }
    }
    runs
}

proptest! {
    #[test]
    fn m3_json(run in any_run()) {
        for setting in [Setting::On(run), Setting::Off {}] {
            let json = serde_json::to_string(&setting).unwrap();
            prop_assert_eq!(serde_json::from_str::<Setting>(&json).unwrap(), setting);
        }
    }

    #[test]
    fn m4_remembers_the_last_run_of_each_mode(model in any_model(), picks in prop::collection::vec(any::<Option<prop::sample::Index>>(), 0..20)) {
        let runs = all_runs(model);
        let mut sut = Aircon::new(model);
        let mut sent: Vec<Setting> = Vec::new();
        for pick in picks {
            let setting = pick.map_or(Setting::Off {}, |at| Setting::On(*at.get(&runs)));
            sent.push(setting);
            sut.record(sent.len() as u64, setting);
        }
        prop_assert_eq!(sut.last(), sent.last().map(|&setting| Sent { at: sent.len() as u64, setting }));
        let mut expected: Vec<Run> = Vec::new();
        for setting in sent.iter().rev() {
            if let Setting::On(run) = setting {
                if !expected.iter().any(|r| r.mode == run.mode) {
                    expected.push(*run);
                }
            }
        }
        prop_assert_eq!(sut.runs(), &expected[..]);
        let json = serde_json::to_string(&sut).unwrap();
        prop_assert_eq!(serde_json::from_str::<Aircon>(&json).unwrap(), sut);
    }
}

/// 範囲の端の外までの、すべての温度と風量。残りの値は src/aircon/proofs.rs で証明する
#[test]
fn m1_accepts_exactly_what_it_can_send() {
    let temperatures = || (-50..=350).map(|t| Some(Celsius::from_tenths(t))).chain([None]);
    let fans = || (0..=7).map(Fan::Speed).chain([Fan::Auto]).map(Some).chain([None]);
    for model in Model::ALL {
        let sendable = all_runs(model);
        for mode in Mode::ALL {
            for temperature in temperatures() {
                for fan in fans() {
                    let run = Run { mode, temperature, fan };
                    assert_eq!(model.accepts(&run), sendable.contains(&run), "{run:?}");
                    assert_eq!(model.signal(&Setting::On(run), clock()).is_some(), model.accepts(&run), "{run:?}");
                }
            }
        }
    }
}

#[test]
fn m1_initial_settings_can_be_sent() {
    for model in Model::ALL {
        for spec in model.modes() {
            assert!(model.accepts(&spec.initial()), "{spec:?}");
        }
    }
}

#[test]
fn m2_different_settings_have_different_signals() {
    for model in Model::ALL {
        let mut signals: Vec<Vec<u16>> = all_runs(model).into_iter().map(Setting::On).chain([Setting::Off {}]).map(|s| model.signal(&s, clock()).unwrap().into()).collect();
        let count = signals.len();
        signals.sort();
        signals.dedup();
        assert_eq!(signals.len(), count);
    }
}

#[test]
fn sends_the_signal_of_the_remote() {
    let model = Model::FujitsuArRld1j;
    for (setting, command) in [
        (r#"{"power":"on","mode":"heat","temperature":21.5,"fan":"auto"}"#, "heat 21.5 auto 09:05"),
        (r#"{"power":"on","mode":"cool","temperature":27,"fan":"4"}"#, "cool 27.0 4 09:05"),
        (r#"{"power":"on","mode":"dry","temperature":26}"#, "dry 26.0 09:05"),
        (r#"{"power":"on","mode":"dry-mild","temperature":18}"#, "dry-mild 18.0 09:05"),
        (r#"{"power":"on","mode":"auto","temperature":-0.5,"fan":"1"}"#, "auto -0.5 1 09:05"),
        (r#"{"power":"on","mode":"fan","fan":"2"}"#, "fan 2 09:05"),
        (r#"{"power":"off"}"#, "stop"),
    ] {
        let setting: Setting = serde_json::from_str(setting).unwrap();
        let expected = command.parse::<ir::nocria::Command>().unwrap().frame().signal();
        assert_eq!(model.signal(&setting, clock()), Some(SendableSignal::try_from(&expected).unwrap()), "{command}");
    }
}

#[test]
fn m3_m4_reject_invalid_json() {
    for invalid in [
        "{}",
        r#"{"power":"on"}"#,
        r#"{"power":"off","mode":"heat"}"#,
        r#"{"power":"on","mode":"heat","temperature":21.55,"fan":"auto"}"#,
        r#"{"power":"on","mode":"heat","temperature":1e9,"fan":"auto"}"#,
        r#"{"power":"on","mode":"heat","temperature":21.5,"fan":"01"}"#,
        r#"{"power":"on","mode":"heat","temperature":21.5,"fan":"auto","swing":true}"#,
    ] {
        assert!(serde_json::from_str::<Setting>(invalid).is_err(), "{invalid}");
    }
    let heat = r#"{"mode":"heat","temperature":21.5,"fan":"auto"}"#;
    let aircon = |runs: &str, last: &str| serde_json::from_str::<Aircon>(&format!(r#"{{"model":"fujitsu-ar-rld1j","runs":[{runs}],"last":{last}}}"#));
    let on = r#"{"at":1,"setting":{"power":"on","mode":"heat","temperature":21.5,"fan":"auto"}}"#;
    assert!(aircon(heat, on).is_ok());
    assert!(aircon("", on).is_err(), "runs は最後に送った設定で始まる");
    assert!(aircon(&format!("{heat},{heat}"), on).is_err());
    assert!(aircon(r#"{"mode":"heat","temperature":40,"fan":"auto"}"#, "null").is_err());
}
