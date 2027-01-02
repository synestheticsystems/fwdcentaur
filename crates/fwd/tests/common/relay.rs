//! What stands between a command and its daemon in a test of what becomes of the command when the daemon goes away.

// Not every suite holds the daemon back at each of the moments.
#![allow(dead_code)]

use ankurah::EntityId;
use anyhow::Result;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A stand-in for the daemon's port, between a command and the daemon, which lets a test catch a
/// command waiting on the daemon: it relays each connection to the daemon, and on a socket holds
/// back whatever the daemon says from the moment [`Hold`] names, so the command's node waits for
/// the answer to a query of its own.
pub(crate) struct Relay {
    pub(crate) port: u16,
    listener: tokio::task::JoinHandle<()>,
    /// Told once the relay holds back something the daemon said.
    pub(crate) holding: std::sync::Arc<tokio::sync::Notify>,
}

/// From when a [`Relay`] holds back what the daemon says on a socket.
#[derive(Clone, Copy)]
pub(crate) enum Hold {
    /// After the daemon's first message, its presence, with which the command's node has joined it:
    /// the node waits for the answers to its first queries, and is never ready.
    AfterPresence,
    /// From the `nth` request of the command's node that names this entity (the first is 1), which a
    /// command whose node is ready makes once it comes to the entity: a command finds the project
    /// of the record its id names first (`fwd_core::ops::locate`), and only then reads it as it
    /// runs.
    AfterNaming { entity: EntityId, nth: usize },
}

impl Relay {
    pub(crate) async fn start(daemon: u16, hold: Hold) -> Result<Relay> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let holding = std::sync::Arc::new(tokio::sync::Notify::new());
        let held = holding.clone();
        let listener = tokio::spawn(async move {
            while let Ok((inbound, _)) = listener.accept().await {
                tokio::spawn(relay(inbound, port, daemon, hold, held.clone()));
            }
        });
        Ok(Relay { port, listener, holding })
    }

    /// Stops listening, and returns the relay's port, which refuses connections from then on. The
    /// connections it relays last until the daemon closes them.
    pub(crate) async fn close(self) -> u16 {
        self.listener.abort();
        // Awaiting the aborted task waits until it has dropped the listener.
        let _ = self.listener.await;
        self.port
    }
}

/// Relays one connection to the daemon: the request's head with its `Host` naming the daemon's
/// port, the only one the daemon answers, then the rest both ways, except that on a socket, what
/// the daemon says from the moment `hold` names is read and held back. When the daemon closes the
/// connection, so does the relay.
async fn relay(
    inbound: tokio::net::TcpStream,
    port: u16,
    daemon: u16,
    hold: Hold,
    holding: std::sync::Arc<tokio::sync::Notify>,
) -> Result<()> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (mut from_command, mut to_command) = inbound.into_split();
    let (mut from_daemon, mut to_daemon) = tokio::net::TcpStream::connect(("127.0.0.1", daemon)).await?.into_split();
    let head = String::from_utf8(read_head(&mut from_command).await?)?;
    to_daemon.write_all(head.replace(&format!("127.0.0.1:{port}"), &format!("127.0.0.1:{daemon}")).as_bytes()).await?;
    // Set once the command's node has sent a request naming the entity `hold` names, before the
    // request goes on to the daemon, so that the daemon's answer to it is held back.
    let named = std::sync::Arc::new(AtomicBool::new(false));
    let naming = match hold {
        Hold::AfterNaming { entity, nth } if head.to_ascii_lowercase().contains("upgrade: websocket") => {
            Some((entity, nth))
        }
        _ => None,
    };
    let requests = tokio::spawn({
        let named = named.clone();
        async move {
            match naming {
                None => {
                    tokio::io::copy(&mut from_command, &mut to_daemon).await?;
                }
                // A request carries an entity's id as its 32 bytes.
                Some((entity, nth)) => {
                    let mut seen = 0;
                    loop {
                        let (frame, payload) = read_frame(&mut from_command).await?;
                        if payload.windows(EntityId::BYTE_LEN).any(|bytes| bytes == entity.to_bytes()) {
                            seen += 1;
                            if seen >= nth {
                                named.store(true, Ordering::SeqCst);
                            }
                        }
                        to_daemon.write_all(&frame).await?;
                    }
                }
            }
            anyhow::Ok(())
        }
    });
    let answer = read_head(&mut from_daemon).await?;
    to_command.write_all(&answer).await?;
    if !answer.starts_with(b"HTTP/1.1 101") {
        tokio::io::copy(&mut from_daemon, &mut to_command).await?;
    } else if let Hold::AfterPresence = hold {
        to_command.write_all(&read_frame(&mut from_daemon).await?.0).await?;
        let mut held = [0; 4096];
        while from_daemon.read(&mut held).await? > 0 {
            holding.notify_one();
        }
    } else {
        // Frame by frame, so that none is cut short when the relay starts holding back.
        while let Ok((frame, _)) = read_frame(&mut from_daemon).await {
            if named.load(Ordering::SeqCst) {
                holding.notify_one();
            } else {
                to_command.write_all(&frame).await?;
            }
        }
    }
    requests.abort();
    Ok(())
}

/// An HTTP head, up to and including the blank line that ends it, read a byte at a time so that
/// nothing after it is read.
async fn read_head(from: &mut tokio::net::tcp::OwnedReadHalf) -> Result<Vec<u8>> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(from.read_u8().await?);
    }
    Ok(head)
}

/// One WebSocket frame as its sender sent it, and its payload unmasked: two bytes, the extended
/// length when the second says there is one, the masking key when the frame is masked (a client
/// masks every frame, a server none), and the payload.
async fn read_frame(from: &mut tokio::net::tcp::OwnedReadHalf) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut frame = vec![from.read_u8().await?, from.read_u8().await?];
    let len = match frame[1] & 0x7f {
        126 => {
            let len = from.read_u16().await?;
            frame.extend(len.to_be_bytes());
            u64::from(len)
        }
        127 => {
            let len = from.read_u64().await?;
            frame.extend(len.to_be_bytes());
            len
        }
        len => u64::from(len),
    };
    let mut key = [0; 4];
    if frame[1] & 0x80 != 0 {
        from.read_exact(&mut key).await?;
        frame.extend(key);
    }
    let start = frame.len();
    frame.resize(start + usize::try_from(len)?, 0);
    from.read_exact(&mut frame[start..]).await?;
    let payload = frame[start..].iter().zip(key.iter().cycle()).map(|(byte, mask)| byte ^ mask).collect();
    Ok((frame, payload))
}
