//! Lucerna against the pretend equipment in `tools/test-devices`. Start that
//! first, then: `cargo test -p lucerna-control --test test_devices -- --ignored`

use lucerna_control::{
    Message, Method,
    screen::{Kind, Screen, State},
    send,
};

const NEVER: &dyn Fn() -> bool = &|| false;

fn screen(kind: Kind, address: &str, mac: &str, code: &str) -> Screen {
    Screen {
        kind,
        address: address.into(),
        mac: mac.into(),
        code: code.into(),
        input: 2,
    }
}

/// On with its input, another input, off, and what a wrong code says.
fn goes_through(tv: Screen, off: State) {
    tv.turn_off().unwrap();
    assert_eq!(tv.state(), Ok(off));
    tv.turn_on(NEVER).unwrap();
    assert_eq!(tv.state(), Ok(State::On(2)));
    tv.set_input(3).unwrap();
    assert_eq!(tv.state(), Ok(State::On(3)));
    if !tv.code.is_empty() {
        let wrong = Screen {
            code: "WRONG000".into(),
            ..tv.clone()
        };
        assert!(wrong.state().is_err());
    }
    tv.turn_off().unwrap();
    assert_eq!(tv.state(), Ok(off));
}

#[test]
#[ignore = "needs tools/test-devices"]
fn lg() {
    let mac = "AA:BB:CC:DD:EE:01";
    goes_through(
        screen(Kind::Lg, "127.0.0.1", mac, "LUCERNA1"),
        State::Silent,
    );
}

#[test]
#[ignore = "needs tools/test-devices"]
fn sony() {
    goes_through(
        screen(Kind::Sony, "127.0.0.1:7390", "", "lucerna"),
        State::Off,
    );
}

#[test]
#[ignore = "needs tools/test-devices"]
fn roku() {
    goes_through(screen(Kind::Roku, "127.0.0.1", "", ""), State::Off);
}

#[test]
#[ignore = "needs tools/test-devices"]
fn projector() {
    goes_through(screen(Kind::PjLink, "127.0.0.1", "", "lucerna"), State::Off);
}

#[test]
#[ignore = "needs tools/test-devices"]
fn commands() {
    let web = |address: &str, method, body: &str| Message::Web {
        method,
        address: address.into(),
        header: "Authorization: Bearer abc".into(),
        body: body.into(),
    };
    send(&web(
        "127.0.0.1:7390/lights/on",
        Method::Post,
        "{\"level\": 5}",
    ))
    .unwrap();
    send(&web("127.0.0.1:7390/lights/off", Method::Get, "")).unwrap();
    send(&Message::Osc {
        to: "127.0.0.1:7391".into(),
        path: "/cue/1/go".into(),
        values: "1 0.5 true \"two words\"".into(),
    })
    .unwrap();
    for udp in [false, true] {
        send(&Message::Text {
            to: "127.0.0.1:7392".into(),
            udp,
            text: r"POWER ON\x1B\r".into(),
        })
        .unwrap();
    }
}
