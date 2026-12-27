/// Hears that the queue, or the progress of sending it, changed. Must return at once.
pub trait QueueObserver: Send + Sync {
    fn queue_changed(&self);
}
