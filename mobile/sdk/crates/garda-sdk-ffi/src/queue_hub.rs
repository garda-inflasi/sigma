use std::sync::Arc;
use std::time::Duration;

use garda_sdk::application::ports::QueueObserver;
use tokio::sync::watch;

/// Between two messages to the screens; a batch of 50 prices changes the queue many times.
const SHORTEST_INTERVAL: Duration = Duration::from_millis(250);

/// Wakes everyone who shows the queue. Changes that follow each other quickly arrive as one.
#[derive(Debug, Clone)]
pub struct QueueHub(Arc<watch::Sender<()>>);

impl Default for QueueHub {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(())))
    }
}

impl QueueObserver for QueueHub {
    fn queue_changed(&self) {
        self.0.send_replace(());
    }
}

impl QueueHub {
    pub fn subscribe(&self) -> QueueChanges {
        QueueChanges(self.0.subscribe())
    }
}

#[derive(Debug)]
pub struct QueueChanges(watch::Receiver<()>);

impl QueueChanges {
    /// Returns at the next change, but at most four times a second. False when there will be no more.
    pub async fn next(&mut self) -> bool {
        tokio::time::sleep(SHORTEST_INTERVAL).await;
        self.0.changed().await.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn many_changes_become_four_messages_a_second() {
        let hub = QueueHub::default();
        let mut changes = hub.subscribe();
        let sender = hub.clone();
        tokio::spawn(async move {
            loop {
                sender.queue_changed();
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });
        let started_at = tokio::time::Instant::now();
        for _ in 0..8 {
            assert!(changes.next().await);
        }
        assert!(started_at.elapsed() >= Duration::from_secs(2));
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_change_is_never_swallowed() {
        let hub = QueueHub::default();
        let mut changes = hub.subscribe();
        hub.queue_changed();
        assert!(changes.next().await);
        let sender = hub.clone();
        tokio::spawn(async move {
            // While the receiver is still in its pause.
            tokio::time::sleep(Duration::from_millis(10)).await;
            sender.queue_changed();
        });
        assert!(changes.next().await);
    }
}
