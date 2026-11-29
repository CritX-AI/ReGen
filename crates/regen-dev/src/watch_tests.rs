// SPDX-License-Identifier: Apache-2.0
use super::*;
#[test]
fn overflow_is_explicit_without_publication_or_counter_reset() {
    let view = View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap();
    let host = Arc::new(HostRoot::authorize(&std::env::temp_dir()).unwrap());
    let watch = Watch {
        view: view.clone(),
        host,
        sources: Sources {
            paths: vec![],
            maximum_bytes: 1,
        },
        routes: vec![],
        output_prefix: "unused".into(),
        limits: Limits::bounded(),
        interval: Duration::from_millis(25),
        observed: None,
        pending: true,
    };
    struct Deny;
    impl Publisher for Deny {
        fn commit(&mut self, _: &Status, _: Option<&Generation>) -> Result<()> {
            panic!("overflow must not publish")
        }
    }
    view.state.lock().unwrap().status.event_sequence = u64::MAX;
    assert!(
        watch
            .transition(Outcome::Started, "building", true, &mut Deny)
            .is_err()
    );
    assert_eq!(view.status().unwrap().event_sequence, u64::MAX);
    {
        let mut state = view.state.lock().unwrap();
        state.status.event_sequence = 0;
        state.status.attempt_sequence = u64::MAX;
    }
    assert!(
        watch
            .transition(Outcome::Started, "building", true, &mut Deny)
            .is_err()
    );
    assert_eq!(view.status().unwrap().attempt_sequence, u64::MAX);
    assert_eq!(view.status().unwrap().event_sequence, 0);
}
