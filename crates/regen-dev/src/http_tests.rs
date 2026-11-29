// SPDX-License-Identifier: Apache-2.0
use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .unwrap()
}
async fn request(address: SocketAddr, bytes: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(bytes.as_bytes()).await.unwrap();
    let mut output = Vec::new();
    tokio::time::timeout(Duration::from_secs(6), stream.read_to_end(&mut output))
        .await
        .unwrap()
        .unwrap();
    String::from_utf8(output).unwrap()
}
#[test]
fn parser_host_method_body_header_head_and_cancellation_boundaries() {
    runtime().block_on(async {
        // Test-owned socket; actual selected nonzero address is fixed before serving.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let config = Config { address }; config.validate().unwrap();
        assert!(bind(config.clone()).await.is_err()); // occupied: no fallback
        let view = View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap();
        let cancel = Cancel::default();
        let server = tokio::spawn(serve_bound(Bound { config, listener }, view.clone(), cancel.clone()));
        let good = request(address, &format!("GET /__regen/status.json HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n")).await;
        assert!(good.starts_with("HTTP/1.1 200"));
        assert!(good.contains("regen.disposable-view-status/1"));
        assert!(good.to_ascii_lowercase().contains("x-content-type-options: nosniff"));
        assert!(good.to_ascii_lowercase().contains("cache-control: no-store"));
        let head = request(address, &format!("HEAD /__regen/status.json HTTP/1.1\r\nHost: {address}\r\n\r\n")).await;
        assert!(head.starts_with("HTTP/1.1 200")); assert!(head.split_once("\r\n\r\n").unwrap().1.is_empty());
        assert!(head.to_ascii_lowercase().contains(&format!("content-length: {}", view.status_json().unwrap().len())));
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let denied = request(address, &format!("{method} /__regen/rebuild HTTP/1.1\r\nHost: {address}\r\nContent-Length: 999999\r\n\r\n")).await;
            assert!(denied.starts_with("HTTP/1.1 405")); assert!(!denied.contains("launch_id"));
        }
        for target in ["/%2e%2e/source", "/__regen/status.json?mode=dash", "http://evil.invalid/__regen/status.json"] {
            let denied = request(address, &format!("GET {target} HTTP/1.1\r\nHost: {address}\r\n\r\n")).await;
            assert!(denied.starts_with("HTTP/1.1 400")); assert!(!denied.contains("launch_id"));
        }
        for extra in ["Host: evil.invalid", "Host: localhost", "Host: 127.0.0.1", "Host: invalid\r\nHost: invalid"] {
            let denied = request(address, &format!("GET /__regen/status.json HTTP/1.1\r\n{extra}\r\n\r\n")).await;
            assert!(denied.is_empty() || denied.starts_with("HTTP/1.1 400")); assert!(!denied.contains("launch_id"));
        }
        let body = request(address, &format!("GET /__regen/status.json HTTP/1.1\r\nHost: {address}\r\nContent-Length: 1\r\n\r\nx")).await;
        assert!(body.starts_with("HTTP/1.1 413"));
        let headers = (0..40).map(|n| format!("X-{n}: value\r\n")).collect::<String>();
        let excessive = request(address, &format!("GET /__regen/status.json HTTP/1.1\r\nHost: {address}\r\n{headers}\r\n")).await;
        assert!(!excessive.contains("launch_id")); assert!(!excessive.starts_with("HTTP/1.1 200"));
        assert_eq!(view.status().unwrap().attempt_sequence, 0); // no dispatch effects
        let mut slow = TcpStream::connect(address).await.unwrap(); slow.write_all(b"GET / HTTP/1.1\r\nHost:").await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.cancel();
        tokio::time::timeout(Duration::from_secs(1), server).await.unwrap().unwrap().unwrap();
        let mut byte = [0u8; 1]; assert_eq!(slow.read(&mut byte).await.unwrap(), 0);
    });
}
#[test]
fn nonloopback_configuration_is_rejected() {
    for address in ["0.0.0.0:8000", "192.0.2.1:8000", "[::]:8000"] {
        assert!(
            Config {
                address: address.parse().unwrap()
            }
            .validate()
            .is_err()
        );
    }
}
#[test]
fn ephemeral_loopback_binding_reports_the_actual_authority() {
    runtime().block_on(async {
        let bound = bind(Config {
            address: "127.0.0.1:0".parse().unwrap(),
        })
        .await
        .unwrap();
        let address = bound.address();
        assert!(address.ip().is_loopback());
        assert_ne!(address.port(), 0);
        let cancel = Cancel::default();
        let server = tokio::spawn(serve_bound(
            bound,
            View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap(),
            cancel.clone(),
        ));
        let response = request(
            address,
            &format!("GET /__regen/status.json HTTP/1.1\r\nHost: {address}\r\n\r\n"),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 200"));
        let wrong = request(
            address,
            "GET /__regen/status.json HTTP/1.1\r\nHost: 127.0.0.1:0\r\n\r\n",
        )
        .await;
        assert!(wrong.starts_with("HTTP/1.1 400"));
        cancel.cancel();
        server.await.unwrap().unwrap();
    });
}
#[test]
fn slow_client_has_a_total_deadline() {
    runtime().block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = Config {
            address: listener.local_addr().unwrap(),
        };
        let address = config.address;
        let cancel = Cancel::default();
        let server = tokio::spawn(serve_bound(
            Bound { config, listener },
            View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap(),
            cancel.clone(),
        ));
        let mut slow = TcpStream::connect(address).await.unwrap();
        slow.write_all(b"GET / HTTP/1.1\r\nHost:").await.unwrap();
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(6), slow.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        cancel.cancel();
        server.await.unwrap().unwrap();
    });
}

#[test]
fn tracked_connections_are_bounded_and_excess_clients_are_closed() {
    runtime().block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = Config {
            address: listener.local_addr().unwrap(),
        };
        let address = config.address;
        let cancel = Cancel::default();
        let view = View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap();
        let server = tokio::spawn(serve_bound(
            Bound { config, listener },
            view.clone(),
            cancel.clone(),
        ));
        let mut held = Vec::new();
        for _ in 0..16 {
            let mut stream = TcpStream::connect(address).await.unwrap();
            stream.write_all(b"GET / HTTP/1.1\r\nHost:").await.unwrap();
            held.push(stream);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut excess = TcpStream::connect(address).await.unwrap();
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), excess.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        assert_eq!(view.status().unwrap().attempt_sequence, 0);
        cancel.cancel();
        server.await.unwrap().unwrap();
        drop(held);
    });
}

/// Explicit experiment, not a scheduler proof: two independent OS threads keep
/// connecting while a current-thread runtime serves its initially tracked sockets.
#[test]
#[ignore = "bounded real-socket saturation scenario; run explicitly"]
fn current_thread_saturation_preserves_tracked_requests_timers_and_cancellation() {
    use std::sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    };
    use std::time::Instant;

    for flood in [false, true] {
        runtime().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let cancel = Cancel::default();
            let server = tokio::spawn(serve_bound(
                Bound {
                    config: Config { address },
                    listener,
                },
                View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap(),
                cancel.clone(),
            ));
            let mut held = Vec::new();
            for _ in 0..16 {
                let mut stream = TcpStream::connect(address).await.unwrap();
                stream
                    .write_all(b"GET /__regen/status.json HTTP/1.1\r\nHost:")
                    .await
                    .unwrap();
                held.push(stream);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;

            let stop = Arc::new(AtomicBool::new(false));
            let accepted_connects = Arc::new(AtomicU64::new(0));
            let mut producers = Vec::new();
            if flood {
                for _ in 0..2 {
                    let stop = stop.clone();
                    let accepted_connects = accepted_connects.clone();
                    producers.push(std::thread::spawn(move || {
                        let deadline = Instant::now() + Duration::from_secs(7);
                        while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                            // At most one socket per producer; no thread, socket
                            // or response queue grows with the connection count.
                            if std::net::TcpStream::connect_timeout(
                                &address,
                                Duration::from_millis(20),
                            )
                            .is_ok()
                            {
                                accepted_connects.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }));
                }
            }
            // Independent cancellation also bounds a regression that prevents
            // Tokio's own timer from being polled while accepts remain ready.
            let (done, watchdog_done) = mpsc::channel();
            let watchdog_cancel = cancel.clone();
            let watchdog = std::thread::spawn(move || {
                let expired = matches!(
                    watchdog_done.recv_timeout(Duration::from_secs(8)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                );
                if expired {
                    watchdog_cancel.cancel();
                }
                expired
            });

            let started = Instant::now();
            tokio::time::sleep(Duration::from_millis(100)).await;
            let timer_elapsed = started.elapsed();
            let mut completing = held.pop().unwrap();
            let response = tokio::time::timeout(Duration::from_secs(2), async {
                completing
                    .write_all(format!(" {address}\r\nConnection: close\r\n\r\n").as_bytes())
                    .await?;
                let mut bytes = Vec::new();
                completing.read_to_end(&mut bytes).await?;
                Ok::<_, std::io::Error>(bytes)
            })
            .await;
            // The other initially tracked clients remain incomplete. Their
            // five-second I/O deadline must still run under the same flood.
            let slow_closed = tokio::time::timeout(Duration::from_secs(6), async {
                for stream in &mut held {
                    let mut byte = [0];
                    if stream.read(&mut byte).await? != 0 {
                        return Ok::<_, std::io::Error>(false);
                    }
                }
                Ok(true)
            })
            .await;
            cancel.cancel();
            let shutdown = tokio::time::timeout(Duration::from_secs(1), server).await;
            stop.store(true, Ordering::Relaxed);
            let producers_joined = producers
                .into_iter()
                .all(|producer| producer.join().is_ok());
            let _ = done.send(());
            let watchdog_expired = watchdog.join().unwrap();
            let connections = accepted_connects.load(Ordering::Relaxed);
            eprintln!(
                "flood={flood} successful_connects={connections} timer_elapsed={timer_elapsed:?}"
            );

            assert!(producers_joined);
            assert!(
                !watchdog_expired,
                "external watchdog had to cancel the server"
            );
            assert!(
                timer_elapsed < Duration::from_secs(1),
                "timer stalled under saturation"
            );
            let response = response
                .expect("tracked request stalled")
                .expect("tracked request failed");
            assert!(response.starts_with(b"HTTP/1.1 200"));
            assert!(
                String::from_utf8(response)
                    .unwrap()
                    .contains("regen.disposable-view-status/1")
            );
            assert!(
                slow_closed
                    .expect("tracked deadlines stalled")
                    .expect("tracked read failed")
            );
            shutdown
                .expect("server cancellation stalled")
                .unwrap()
                .unwrap();
            if flood {
                assert!(
                    connections >= 64,
                    "insufficient connection pressure for this scenario"
                );
            }
        });
    }
}
