use std::sync::{Mutex, PoisonError};

use flutter_rust_bridge::for_generated::SseCodec;
use garda_sdk::application::ports::{EventPublisher, SdkEvent};

use crate::api::sdk::AppEvent;
use crate::frb_generated::StreamSink;

/// Every isolate that listens gets every event. A closed one is dropped at the next event.
#[derive(Default)]
pub struct EventHub(Mutex<Vec<StreamSink<AppEvent, SseCodec>>>);

impl EventHub {
    pub fn subscribe(&self, sink: StreamSink<AppEvent, SseCodec>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(sink);
    }
}

impl EventPublisher for EventHub {
    fn publish(&self, event: SdkEvent) {
        let event = match event {
            SdkEvent::UpdateRequired => AppEvent::UpdateRequired,
            SdkEvent::SessionEnded => AppEvent::SessionEnded,
            SdkEvent::ActionRequired(action) => AppEvent::ActionRequired(action.into()),
            SdkEvent::LocalDataLost => AppEvent::LocalDataLost,
            SdkEvent::ConnectionChanged { is_online } => AppEvent::ConnectionChanged(is_online),
        };
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|sink| sink.add(event).is_ok());
    }
}
