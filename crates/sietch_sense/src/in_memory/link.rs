use futures::{
    StreamExt,
    channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
    future::{BoxFuture, FutureExt},
    lock::Mutex,
};

use crate::{
    traits::{LinkError, SenseLink},
    wire::WireMessage,
};

/// One end of an in-memory, ordered, lossless link.
#[derive(Debug)]
pub struct InMemoryLink {
    tx: UnboundedSender<WireMessage>,
    rx: Mutex<UnboundedReceiver<WireMessage>>,
}

/// Two connected ends: what one sends, the other receives. Dropping an end closes the link
/// for the other once its queue is drained.
#[must_use]
pub fn in_memory_link_pair() -> (InMemoryLink, InMemoryLink) {
    let (a_tx, b_rx) = unbounded();
    let (b_tx, a_rx) = unbounded();
    (
        InMemoryLink {
            tx: a_tx,
            rx: Mutex::new(a_rx),
        },
        InMemoryLink {
            tx: b_tx,
            rx: Mutex::new(b_rx),
        },
    )
}

impl SenseLink for InMemoryLink {
    fn send(&self, message: WireMessage) -> BoxFuture<'_, Result<(), LinkError>> {
        async move {
            self.tx
                .unbounded_send(message)
                .map_err(|_| LinkError::Closed)
        }
        .boxed()
    }

    fn recv(&self) -> BoxFuture<'_, Result<WireMessage, LinkError>> {
        async move { self.rx.lock().await.next().await.ok_or(LinkError::Closed) }.boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;
    use crate::wire::{Channel, Payload};

    fn beat(seq: u64) -> WireMessage {
        WireMessage {
            channel: Channel::Control,
            seq,
            payload: Payload::Heartbeat { token: seq },
        }
    }

    #[test]
    fn messages_cross_in_order_both_ways() {
        let (a, b) = in_memory_link_pair();
        block_on(a.send(beat(1))).unwrap();
        block_on(a.send(beat(2))).unwrap();
        block_on(b.send(beat(9))).unwrap();
        assert_eq!(block_on(b.recv()), Ok(beat(1)));
        assert_eq!(block_on(b.recv()), Ok(beat(2)));
        assert_eq!(block_on(a.recv()), Ok(beat(9)));
    }

    #[test]
    fn a_dropped_end_closes_the_link() {
        let (a, b) = in_memory_link_pair();
        block_on(a.send(beat(1))).unwrap();
        drop(a);
        assert_eq!(block_on(b.recv()), Ok(beat(1)));
        assert_eq!(block_on(b.recv()), Err(LinkError::Closed));
        assert_eq!(block_on(b.send(beat(2))), Err(LinkError::Closed));
    }
}
